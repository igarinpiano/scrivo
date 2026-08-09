//! Neovim control (`docs/DESIGN.md` §6.4, §8): spawn a single `nvim --embed`, attach the ext UI
//! (`ext_linegrid` + `ext_multigrid`), own the shared [`GridModel`], and expose the RPC surface
//! (`input`, `input_mouse`, `command`, resize, window ops) that module H drives.
//!
//! Redraw batches and `scrivo_event` autocmd notifications arrive on the nvim-rs io task via
//! [`NvimHandler`]; grid state is applied into the shared model and a `Msg::Nvim` is sent so the
//! main loop repaints / syncs tabs+status.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use async_trait::async_trait;
use include_dir::{Dir, include_dir};
use nvim_rs::compat::tokio::Compat;
use nvim_rs::create::tokio as create;
use nvim_rs::{Handler, Neovim, UiAttachOptions, Value};
use tokio::process::{ChildStdin, Command};

use crate::component::{Msg, MsgSender};
use crate::editor::grid::{GridModel, WinId};

/// The embedded nvim assets (init.lua, and later the vendored gitsigns.nvim pack), compiled in
/// and extracted to the config dir on first run (§8.2, §12).
static NVIM_ASSETS: Dir = include_dir!("$CARGO_MANIFEST_DIR/assets/nvim");

pub type NvimWriter = Compat<ChildStdin>;
pub type NvimClient = Neovim<NvimWriter>;

#[derive(Debug, Clone)]
pub struct NvimAttachOpts {
    pub total_cols: u16,
    pub total_rows: u16,
    pub cwd: PathBuf,
    /// nvim `background` value ("dark"/"light") from theme detection (§4.5, §8.2 step 4).
    pub background: &'static str,
}

/// Direction for a new split relative to a window (§6.4). Consumed by module H's split ops.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub enum SplitDir {
    Left,
    Right,
    Up,
    Down,
}

/// Editor-side events scrivo subscribes to (`docs/DESIGN.md` §6.4). `Redraw` is a bare repaint
/// signal (the grid state is read from the shared model); the rest carry sync data. Some
/// payload fields (win/buf ids) are consumed by module H's tab tracking, not yet.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum NvimEvent {
    Redraw,
    BufEnter {
        win: WinId,
        path: Option<PathBuf>,
        buf: i64,
    },
    Modified {
        buf: i64,
        dirty: bool,
    },
    /// A buffer was deleted/wiped (`BufDelete`) — remove its tab (module H).
    BufClosed {
        buf: i64,
    },
    ModeChanged {
        mode: String,
    },
    CursorMoved {
        win: WinId,
        line: u32,
        col: u32,
    },
    DirChanged {
        cwd: PathBuf,
    },
    /// Window layout changed (WinNew/WinClosed); scrivo re-queries as needed.
    WinLayout,
    /// init.lua finished loading.
    Ready,
    /// The nvim-rs I/O loop ended (nvim crashed, was killed, or the connection otherwise dropped)
    /// while the app was still running. Previously this went unnoticed: the loop's `JoinHandle`
    /// was stored but never awaited, so a dead editor produced no diagnostic anywhere.
    Disconnected {
        reason: String,
    },
}

#[derive(Clone)]
struct NvimHandler {
    grids: Arc<Mutex<GridModel>>,
    tx: MsgSender,
}

#[async_trait]
impl Handler for NvimHandler {
    type Writer = NvimWriter;

    async fn handle_notify(&self, name: String, args: Vec<Value>, _nvim: NvimClient) {
        match name.as_str() {
            "redraw" => {
                if let Ok(mut model) = self.grids.lock() {
                    model.apply_redraw(&args);
                }
                let _ = self.tx.send(Msg::Nvim(NvimEvent::Redraw));
            }
            "scrivo_event" => {
                if let Some(ev) = parse_scrivo_event(&args) {
                    let _ = self.tx.send(Msg::Nvim(ev));
                }
            }
            _ => {}
        }
    }
}

/// An ordered request to nvim. Everything the user's actions produce (keys, commands, file
/// opens, saves, resizes) goes through one FIFO queue so it reaches nvim *in order* — spawning
/// a task per key instead would let concurrent `nvim_input` calls race and scramble typing.
enum NvimReq {
    Input(String),
    InputMouse {
        button: String,
        action: String,
        modifier: String,
        grid: i64,
        row: i64,
        col: i64,
    },
    #[allow(dead_code)] // constructed by `command()` (gitsigns/error-lens toggles, modules J/L)
    Command(String),
    Edit(PathBuf),
    WriteAll,
    Resize {
        cols: u16,
        rows: u16,
    },
}

pub struct NvimHandle {
    grids: Arc<Mutex<GridModel>>,
    req_tx: tokio::sync::mpsc::UnboundedSender<NvimReq>,
    child: tokio::process::Child,
}

impl NvimHandle {
    /// Spawn `nvim --embed`, attach the ext UI, and propagate the detected background (§8.2).
    pub async fn spawn(opts: NvimAttachOpts, tx: MsgSender) -> anyhow::Result<Self> {
        let init_path = tokio::task::spawn_blocking(ensure_assets_extracted)
            .await
            .context("joining asset-extraction task")?
            .context("extracting nvim assets")?;
        let pack_root = init_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default();

        let grids = Arc::new(Mutex::new(GridModel::default()));
        let disconnect_tx = tx.clone();
        let handler = NvimHandler {
            grids: grids.clone(),
            tx,
        };

        let mut cmd = Command::new("nvim");
        cmd.arg("--embed")
            // Set the background *before* init runs so a background-aware colorscheme loaded by
            // the user's config picks the right variant from the start (§4.5); init.lua stage 2
            // re-asserts it via SCRIVO_BACKGROUND to win any conflict.
            .arg("--cmd")
            .arg(format!("set background={}", opts.background))
            .arg("-u")
            .arg(&init_path)
            // Make the vendored pack discoverable (§8.9) and avoid swap noise.
            .arg("--cmd")
            .arg(format!("set packpath^={}", pack_root.display()))
            .arg("--cmd")
            .arg("set noswapfile")
            .env("SCRIVO_BACKGROUND", opts.background)
            .current_dir(&opts.cwd);

        let (client, io, child) = create::new_child_cmd(&mut cmd, handler)
            .await
            .context("spawning nvim --embed")?;

        let mut ui_opts = UiAttachOptions::new();
        ui_opts.set_linegrid_external(true);
        ui_opts.set_multigrid_external(true);
        client
            .ui_attach(
                opts.total_cols.max(1) as i64,
                opts.total_rows.max(1) as i64,
                &ui_opts,
            )
            .await
            .context("nvim_ui_attach")?;

        // Sync dark/light so the editor matches scrivo's chrome (§4.5, §8.2 step 4).
        let _ = client
            .set_option_value("background", Value::from(opts.background), vec![])
            .await;

        // The single ordered request pump (see `NvimReq`). Owns the client so every user action
        // reaches nvim serially, in the order the user performed it.
        let (req_tx, mut req_rx) = tokio::sync::mpsc::unbounded_channel::<NvimReq>();
        tokio::spawn(async move {
            while let Some(req) = req_rx.recv().await {
                let result = match req {
                    NvimReq::Input(keys) => client.input(&keys).await.map(|_| ()),
                    NvimReq::InputMouse {
                        button,
                        action,
                        modifier,
                        grid,
                        row,
                        col,
                    } => {
                        client
                            .input_mouse(&button, &action, &modifier, grid, row, col)
                            .await
                    }
                    NvimReq::Command(cmd) => client.command(&cmd).await,
                    NvimReq::Edit(path) => client.command(&edit_command(&path)).await,
                    NvimReq::WriteAll => client.command("wa").await,
                    NvimReq::Resize { cols, rows } => {
                        client.ui_try_resize(cols as i64, rows as i64).await
                    }
                };
                if let Err(e) = result {
                    tracing::warn!(error = %e, "nvim request failed");
                }
            }
        });

        // Supervise the I/O loop: it normally runs for the app's whole lifetime, so its ending
        // means nvim crashed, was killed, or the connection otherwise dropped. Dropping a
        // `JoinHandle` doesn't cancel the task it refers to, so owning it here (rather than
        // storing it unused on `NvimHandle`) doesn't change when the loop stops — it just makes
        // sure something notices when it does.
        tokio::spawn(async move {
            let reason = match io.await {
                Ok(Ok(())) => "nvim I/O loop exited".to_string(),
                Ok(Err(e)) => format!("nvim I/O loop error: {e}"),
                Err(e) => format!("nvim I/O loop task panicked: {e}"),
            };
            let _ = disconnect_tx.send(Msg::Nvim(NvimEvent::Disconnected { reason }));
        });

        Ok(NvimHandle {
            grids,
            req_tx,
            child,
        })
    }

    /// The shared grid model, locked briefly at draw time by `editor/render.rs`.
    pub fn grids(&self) -> Arc<Mutex<GridModel>> {
        self.grids.clone()
    }

    fn send(&self, req: NvimReq) {
        // Unbounded, non-blocking: fits the synchronous `App::update`. A send only fails if the
        // pump task is gone (nvim shutting down), which is fine to drop.
        let _ = self.req_tx.send(req);
    }

    /// Forward keys to nvim (`nvim_input` notation, `editor/input.rs`). Ordered (see `NvimReq`).
    pub fn input(&self, keys: &str) {
        self.send(NvimReq::Input(keys.to_string()));
    }

    /// Forward a mouse event to nvim (`nvim_input_mouse`, §8.5). `row`/`col` are relative to the
    /// grid; the target grid is the one holding the cursor (the focused window).
    pub fn input_mouse(&self, button: &str, action: &str, modifier: &str, row: i64, col: i64) {
        let grid = self
            .grids
            .lock()
            .ok()
            .map(|m| m.cursor_grid)
            .filter(|g| *g != 0)
            .unwrap_or(1);
        self.send(NvimReq::InputMouse {
            button: button.to_string(),
            action: action.to_string(),
            modifier: modifier.to_string(),
            grid,
            row,
            col,
        });
    }

    /// Run an Ex command (`:w`, `:vsplit`, gitsigns Lua calls, …). Used by modules J/L/H.
    #[allow(dead_code)]
    pub fn command(&self, cmd: &str) {
        self.send(NvimReq::Command(cmd.to_string()));
    }

    /// Open a file in the current window (§8.6 tab click → `:edit`).
    pub fn edit(&self, path: PathBuf) {
        self.send(NvimReq::Edit(path));
    }

    /// `:wa` — save all buffers (§9 `Ctrl+S`).
    pub fn write_all(&self) {
        self.send(NvimReq::WriteAll);
    }

    /// Resize the ext UI to the editor area (§8.4). Idempotent no-ops are filtered by the
    /// caller (App tracks the last size).
    pub fn resize(&self, cols: u16, rows: u16) {
        self.send(NvimReq::Resize { cols, rows });
    }
}

/// Build an `:edit` command with the path escaped for Ex command parsing.
fn edit_command(path: &std::path::Path) -> String {
    let escaped = path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace(' ', "\\ ")
        .replace('%', "\\%")
        .replace('#', "\\#");
    format!("edit {escaped}")
}

impl Drop for NvimHandle {
    fn drop(&mut self) {
        // Kill the embedded nvim so it doesn't linger (§7.1 step 8, §13). start_kill is sync.
        let _ = self.child.start_kill();
    }
}

/// Extract the embedded nvim assets to `~/.config/scrivo/nvim/` on first run and return the
/// init.lua path (§8.2, §12). Re-extracts if the file is missing.
fn ensure_assets_extracted() -> anyhow::Result<PathBuf> {
    let dest = crate::config::Config::config_dir().join("nvim");
    std::fs::create_dir_all(&dest)?;
    extract_dir(&NVIM_ASSETS, &dest)?;
    Ok(dest.join("init.lua"))
}

fn extract_dir(dir: &Dir, dest: &std::path::Path) -> anyhow::Result<()> {
    for entry in dir.entries() {
        match entry {
            include_dir::DirEntry::Dir(d) => {
                let sub = dest.join(d.path().file_name().unwrap_or_default());
                std::fs::create_dir_all(&sub)?;
                extract_dir(d, &sub)?;
            }
            include_dir::DirEntry::File(f) => {
                let path = dest.join(f.path().file_name().unwrap_or_default());
                std::fs::write(&path, f.contents())?;
            }
        }
    }
    Ok(())
}

/// Parse a `scrivo_event` notification payload (a single map arg) into a `NvimEvent`.
fn parse_scrivo_event(args: &[Value]) -> Option<NvimEvent> {
    let map = args.first()?.as_map()?;
    let get = |key: &str| {
        map.iter()
            .find(|(k, _)| k.as_str() == Some(key))
            .map(|(_, v)| v)
    };
    let kind = get("kind")?.as_str()?;
    match kind {
        "BufEnter" => Some(NvimEvent::BufEnter {
            win: get("win").and_then(Value::as_i64).unwrap_or(0),
            buf: get("buf").and_then(Value::as_i64).unwrap_or(0),
            path: get("path")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from),
        }),
        "Modified" => Some(NvimEvent::Modified {
            buf: get("buf").and_then(Value::as_i64).unwrap_or(0),
            dirty: get("dirty").and_then(Value::as_bool).unwrap_or(false),
        }),
        "BufClosed" => Some(NvimEvent::BufClosed {
            buf: get("buf").and_then(Value::as_i64).unwrap_or(0),
        }),
        "ModeChanged" => Some(NvimEvent::ModeChanged {
            mode: get("mode")
                .and_then(Value::as_str)
                .unwrap_or("n")
                .to_string(),
        }),
        "CursorMoved" => Some(NvimEvent::CursorMoved {
            win: get("win").and_then(Value::as_i64).unwrap_or(0),
            line: get("line").and_then(Value::as_i64).unwrap_or(1) as u32,
            col: get("col").and_then(Value::as_i64).unwrap_or(1) as u32,
        }),
        "DirChanged" => Some(NvimEvent::DirChanged {
            cwd: get("cwd")
                .and_then(Value::as_str)
                .map(PathBuf::from)
                .unwrap_or_default(),
        }),
        "WinLayout" => Some(NvimEvent::WinLayout),
        "Ready" => Some(NvimEvent::Ready),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// §11's nvim ext-UI roundtrip: attach a real `nvim --embed`, type text, and confirm it
    /// lands on the ext_multigrid grid model. Skips if nvim can't be spawned.
    #[tokio::test]
    async fn attach_and_input_roundtrip() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Msg>();
        let opts = NvimAttachOpts {
            total_cols: 80,
            total_rows: 24,
            cwd: std::env::temp_dir(),
            background: "dark",
        };
        let handle = match NvimHandle::spawn(opts, tx).await {
            Ok(h) => h,
            Err(e) => {
                eprintln!("skipping: could not spawn nvim: {e:#}");
                return;
            }
        };

        // Enter insert mode, type a unique marker, leave insert.
        handle.input("iscrivo_nvim_marker<Esc>");

        let grids = handle.grids();
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut found = false;
        while Instant::now() < deadline {
            let _ = tokio::time::timeout(Duration::from_millis(300), rx.recv()).await;
            if let Ok(model) = grids.lock()
                && model.contains_text("scrivo_nvim_marker")
            {
                found = true;
                break;
            }
        }
        assert!(
            found,
            "typed text should reach the ext_multigrid grid model"
        );
    }
}
