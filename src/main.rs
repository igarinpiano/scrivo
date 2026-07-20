//! `scrivo` entry point: argument parsing, terminal setup with guaranteed restoration,
//! the async runtime, and the main loop (`docs/DESIGN.md` §7.1, §7.2).

mod app;
mod commands;
mod component;
mod config;
mod event;
mod focus;
mod keymap;
mod layout;
mod theme;
// Presentation-only widgets (Tree/List/InputBox) with no consumer yet — modules C/D/F wire
// them into a real view starting Phase 1 (see `widgets/mod.rs`).
#[allow(dead_code)]
mod widgets;

use std::io;
use std::path::PathBuf;

use anyhow::Context;
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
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

    install_panic_hook();
    let mut guard = TerminalGuard::new().context("setting up terminal")?;

    let result = run(&mut guard.terminal, config, workspace_root).await;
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
}

impl TerminalGuard {
    fn new() -> anyhow::Result<Self> {
        enable_raw_mode().context("enabling raw mode")?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen, EnableMouseCapture)
            .context("entering alternate screen")?;
        let terminal =
            Terminal::new(CrosstermBackend::new(stdout)).context("creating ratatui terminal")?;
        Ok(TerminalGuard { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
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
) -> anyhow::Result<()> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Msg>();
    let mut app = App::new(config, workspace_root, tx.clone());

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
