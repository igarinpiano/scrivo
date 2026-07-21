//! `scrivo` entry point: argument parsing, terminal setup with guaranteed restoration,
//! the async runtime, and the main loop (`docs/DESIGN.md` §7.1, §7.2).

mod app;
mod commands;
mod component;
mod config;
mod editor;
mod event;
mod focus;
mod fs;
mod git;
mod keymap;
mod layout;
mod palette;
mod terminal;
mod theme;
mod tools;
mod views;
// Presentation-only widgets (Tree/List/InputBox) with no consumer yet — modules C/D/F wire
// them into a real view starting Phase 1 (see `widgets/mod.rs`).
#[allow(dead_code)]
mod widgets;
mod workbench;

use std::io;
use std::path::PathBuf;

use anyhow::Context;
use crossterm::event::{
    DisableMouseCapture, EnableMouseCapture, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
    supports_keyboard_enhancement,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use crate::app::App;
use crate::component::{Cmd, Msg, MsgSender};
use crate::config::Config;

type Backend = CrosstermBackend<io::Stdout>;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let workspace_root = parse_workspace_root()?;
    let _log_guard = init_tracing().context("initializing logging")?;
    tracing::info!(root = %workspace_root.display(), "scrivo starting");

    let config = Config::load().context("loading settings.toml")?;

    // Resolve the theme now, while the real tty is still in cooked mode — `terminal-light`'s
    // OSC 11 query needs it, and it must not fight the raw mode `TerminalGuard` is about to
    // enable (§4.5, §7.1).
    let theme_mode = theme::detect_mode(config.theme.mode);

    install_panic_hook();
    let mut guard = TerminalGuard::new().context("setting up terminal")?;

    let result = run(&mut guard.terminal, config, workspace_root, theme_mode).await;
    // Restore the terminal *before* anything else touches stdout/stderr — including the error
    // report a few lines down, and the one `fn main`'s `Termination` impl prints after we
    // return (§7.1, §13: never leave the terminal broken).
    drop(guard);

    if let Err(err) = &result {
        tracing::error!(error = %format!("{err:#}"), "scrivo exited with an error");
    }
    result
}

/// `scrivo [path]` — the workspace root, or the current directory if omitted (§1.1).
fn parse_workspace_root() -> anyhow::Result<PathBuf> {
    match std::env::args_os().nth(1) {
        Some(path) => Ok(PathBuf::from(path)),
        None => std::env::current_dir().context("resolving current directory"),
    }
}

/// `${XDG_STATE_HOME:-~/.local/state}` (§1.3), resolved by hand for the same reason as
/// `Config::config_dir` — see that doc comment and `docs/DECISIONS.md`.
fn state_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(xdg);
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".local")
        .join("state")
}

/// File-only logging (§7.1 step 2, §12: "TUI 中は stdout を汚さない"). The returned guard must
/// stay alive for the process lifetime — dropping it early silently stops flushing log lines.
fn init_tracing() -> anyhow::Result<tracing_appender::non_blocking::WorkerGuard> {
    let log_dir = state_dir().join("scrivo");
    std::fs::create_dir_all(&log_dir)
        .with_context(|| format!("creating log directory {}", log_dir.display()))?;
    let file_appender = tracing_appender::rolling::never(&log_dir, "scrivo.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);
    tracing_subscriber::fmt()
        .with_writer(non_blocking)
        .with_ansi(false)
        .init();
    Ok(guard)
}

/// Restore the terminal before letting a panic's default report print (§7.1, §13). This is the
/// belt; `TerminalGuard`'s `Drop` is the suspenders for the non-panicking exit paths.
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Best-effort: pop the keyboard protocol before leaving raw mode. Harmless if it was
        // never pushed.
        let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, DisableMouseCapture);
        default_hook(info);
    }));
}

/// Owns the live `Terminal` and restores raw mode / the alternate screen / mouse capture on
/// drop — covering every non-panic exit path (`?` early-returns included), independent of the
/// panic hook above (§7.1, §13 "パニックで端末破壊").
struct TerminalGuard {
    terminal: Terminal<Backend>,
    /// Whether the Kitty keyboard enhancement protocol was pushed (so it's popped on drop).
    keyboard_enhanced: bool,
}

impl TerminalGuard {
    fn new() -> anyhow::Result<Self> {
        enable_raw_mode().context("enabling raw mode")?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen, EnableMouseCapture)
            .context("entering alternate screen")?;

        // Opt into the Kitty keyboard protocol where supported, so `Ctrl+Shift+<letter>`
        // arrives distinctly from `Ctrl+<letter>` (§9 has several such bindings). Legacy
        // terminals can't disambiguate them at the byte level; there the Command Palette
        // (`F1`), Activity Bar clicks, and the menu bar are the fallback access paths.
        let keyboard_enhanced = supports_keyboard_enhancement().unwrap_or(false);
        if keyboard_enhanced {
            let _ = execute!(
                stdout,
                PushKeyboardEnhancementFlags(
                    KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                        | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS
                )
            );
        }

        let terminal =
            Terminal::new(CrosstermBackend::new(stdout)).context("creating ratatui terminal")?;
        Ok(TerminalGuard {
            terminal,
            keyboard_enhanced,
        })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        if self.keyboard_enhanced {
            let _ = execute!(self.terminal.backend_mut(), PopKeyboardEnhancementFlags);
        }
        let _ = disable_raw_mode();
        let _ = execute!(
            self.terminal.backend_mut(),
            LeaveAlternateScreen,
            DisableMouseCapture
        );
        let _ = self.terminal.show_cursor();
    }
}

/// The main loop (§7.2): merge every event source into one `Msg`, update, execute side
/// effects, redraw only if dirty, repeat until told to quit.
async fn run(
    terminal: &mut Terminal<Backend>,
    config: Config,
    workspace_root: PathBuf,
    theme_mode: crate::theme::ThemeMode,
) -> anyhow::Result<()> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Msg>();
    let mut app = App::new(config, workspace_root, theme_mode, tx.clone());

    // Seed the layout with the real terminal size so mouse hit-testing works before the first
    // Resize event arrives.
    let size = terminal.size().unwrap_or_default();
    if size.width > 0 {
        app.update(Msg::Resize(size.width, size.height));
    }

    // Spawn the embedded Neovim (module B). A failure (nvim not installed, etc.) is non-fatal:
    // the rest of the workbench still runs and the editor area shows guidance (§8.8, §12).
    match editor::nvim::NvimHandle::spawn(
        editor::nvim::NvimAttachOpts {
            total_cols: size.width.max(1),
            total_rows: size.height.max(1),
            cwd: app.workspace_root.clone(),
            background: app.theme.nvim_background(),
        },
        tx.clone(),
    )
    .await
    {
        Ok(handle) => app.attach_nvim(handle),
        Err(e) => tracing::error!(error = %format!("{e:#}"), "could not start embedded nvim"),
    }

    // Kick off startup side effects (initial git status, module E).
    execute_cmd(app.startup_cmd(), &tx);

    // Crossterm's blocking read loop lives on its own OS thread (event.rs); it forwards into
    // the same channel every future async producer (PTY/nvim/FS/git — Phase 1+) will use.
    let _input_reader = event::spawn_input_reader(tx.clone());
    let mut tick = event::tick_interval();

    loop {
        let Some(msg) = event::next(&mut rx, &mut tick).await else {
            break; // every Msg sender dropped — nothing left to drive the loop
        };
        let cmd = app.update(msg);
        execute_cmd(cmd, &tx);

        if app.needs_redraw() {
            terminal.draw(|f| app.view(f))?;
            app.clear_redraw();
        }
        if app.should_quit() {
            break;
        }
    }
    Ok(())
}

/// Run a `Cmd`'s side effect (§7.2 step 3). `Spawn` futures run as detached tokio tasks; their
/// result (if any) loops back through the same channel every other event source uses.
fn execute_cmd(cmd: Cmd, tx: &MsgSender) {
    match cmd {
        Cmd::None => {}
        // `App` already flips its own `needs_redraw` flag for the cases Phase 0 produces this
        // from; once nested `Component`s return it too (Phase 1+), `App::update` is where it
        // gets translated into that flag, not here.
        Cmd::Redraw => {}
        // `should_quit` is already set by whoever produced this `Cmd::Quit`; the main loop
        // checks that flag directly after this returns.
        Cmd::Quit => {}
        Cmd::Batch(cmds) => {
            for c in cmds {
                execute_cmd(c, tx);
            }
        }
        Cmd::Spawn(fut) => {
            let tx = tx.clone();
            tokio::spawn(async move {
                if let Some(msg) = fut.await {
                    let _ = tx.send(msg);
                }
            });
        }
    }
}
