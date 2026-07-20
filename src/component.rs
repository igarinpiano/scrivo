//! Core shared contract for the whole app: `Msg`, `Cmd`, `Component`, `Ctx`, `RenderCtx`.
//!
//! This is the Phase 0 output described in `docs/DESIGN.md` §6.1 / §10 — the frozen contract
//! that every later module (§10 work items A-M) builds against. Changing the *shape* of these
//! types is a design change: update `docs/DESIGN.md` first, then record the diff in
//! `docs/DECISIONS.md`.
//!
//! `Msg` grows over time: modules not yet implemented (editor RPC events, git status, search
//! results, ...) get their variant added by the module that owns them, in the marker region
//! below, rather than being pre-declared against types that don't exist yet.
//!
//! Most of this file's surface (every `Msg`/`Cmd` variant beyond the Phase 0 input/lifecycle
//! ones, `Component`, `Ctx`, `RenderCtx`) is contract declared ahead of its consumers by
//! design — that's the point of freezing it in Phase 0. `#![allow(dead_code)]` reflects that;
//! it stops applying in spirit once Phase 1/2 wire real components through it.
#![allow(dead_code)]

use std::path::PathBuf;

use crossterm::event::{KeyEvent, MouseEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::commands::{CommandId, CommandRegistry};
use crate::config::Config;
use crate::focus::Focus;
use crate::keymap::Keymap;
use crate::theme::Theme;

/// Identifies a single pane (editor group or terminal) across the split tree.
pub type PaneId = u64;

/// Sink every async task uses to hand results back to the main loop as a `Msg`.
pub type MsgSender = tokio::sync::mpsc::UnboundedSender<Msg>;

/// A boxed, `Send` future resolving to an optional follow-up `Msg`. Kept as a local alias
/// instead of pulling in the `futures` crate for a single trait object type (see
/// `docs/DECISIONS.md`).
pub type BoxFuture = std::pin::Pin<Box<dyn std::future::Future<Output = Option<Msg>> + Send>>;

/// Everything that flows through the app via the single event loop (`docs/DESIGN.md` §3.1/§7).
///
/// Each work item (§10, A-M) may add its own variant. When adding one, append it in the
/// matching `// <<X:name>>` marker region below so concurrent additions don't collide on the
/// same lines.
pub enum Msg {
    // --- input (Phase 0) ---
    Key(KeyEvent),
    Mouse(MouseEvent),
    Resize(u16, u16),
    /// Periodic tick used to coalesce redraws (§3.2). Carries no data.
    Tick,

    // <<A:terminal>> PTY-backed terminal panes (terminal/{pty,mod,manager}.rs)
    PtyOutput {
        id: PaneId,
        bytes: Vec<u8>,
    },
    PtyExited {
        id: PaneId,
        status: i32,
    },

    // <<B:editor>> Neovim RPC notifications (editor/nvim.rs defines `NvimEvent` per §6.4).
    Nvim(crate::editor::nvim::NvimEvent),

    // --- filesystem (payload needs no other module's types, so this is live from Phase 0) ---
    FsChanged(Vec<PathBuf>),

    // <<E:scm>> git status snapshot (git/mod.rs defines the payload type).
    GitStatus(crate::git::StatusSnapshot),

    // <<F:search>> full-text search results (views/search.rs defines the payload type).
    SearchResults(crate::views::search::Results),
    /// Explorer/QuickOpen (and friends) request the editor open a file.
    OpenFile(PathBuf),
    /// Open a file and jump to a line/column (1-based). Search results emit this.
    OpenFileAt {
        path: PathBuf,
        line: u32,
        col: u32,
    },

    // --- command execution (Phase 0: dispatch plumbing only, `CommandRegistry` fills in Phase 1+) ---
    RunCommand(CommandId),

    /// Escape hatch for module-local events that still need to ride the shared loop.
    Custom(Box<dyn std::any::Any + Send>),
}

/// Side effect returned from `update`. The executor (main loop, §7.2) runs it; async results
/// loop back in as a `Msg`.
pub enum Cmd {
    None,
    Batch(Vec<Cmd>),
    Spawn(BoxFuture),
    Quit,
    Redraw,
}

impl Cmd {
    pub fn batch(cmds: impl IntoIterator<Item = Cmd>) -> Cmd {
        let cmds: Vec<Cmd> = cmds.into_iter().collect();
        match cmds.len() {
            0 => Cmd::None,
            1 => cmds.into_iter().next().unwrap(),
            _ => Cmd::Batch(cmds),
        }
    }
}

/// Common trait for every UI part (Elm-style: update on message, render as a pure function of
/// state). Implementors live under `workbench/`, `views/`, `palette/`, etc.
pub trait Component {
    /// Handle a message, mutate state, optionally return a side effect.
    fn update(&mut self, msg: &Msg, ctx: &mut Ctx) -> Cmd;
    /// Render into the given rect. Must not mutate state.
    fn view(&self, area: Rect, buf: &mut Buffer, rc: &RenderCtx);
    /// Whether this component can currently receive focus.
    fn focusable(&self) -> bool {
        true
    }
}

/// Shared services passed into `update`.
pub struct Ctx<'a> {
    pub commands: &'a CommandRegistry,
    pub keymap: &'a Keymap,
    pub config: &'a Config,
    pub tx: &'a MsgSender,
    pub workspace_root: &'a std::path::Path,
    pub focus: &'a mut Focus,
}

/// Read-only context passed into `view`.
pub struct RenderCtx<'a> {
    pub theme: &'a Theme,
    /// Whether the component being rendered currently holds focus.
    pub focused: bool,
}
