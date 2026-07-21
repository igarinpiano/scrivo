//! Neovim editor (`docs/DESIGN.md` §6.4, §8, §10 module B): a single embedded `nvim --embed`
//! rendered via the ext UI (`ext_linegrid` + `ext_multigrid`), whose windows scrivo places into
//! its own pane rects.
//!
//! - [`nvim`]: spawn/attach/RPC and the shared grid model owner ([`nvim::NvimHandle`]).
//! - [`grid`]: the redraw-event grid state model.
//! - [`render`]: grid → ratatui blitting.
//! - [`input`]: crossterm → nvim key/mouse encoding.
//!
//! An [`EditorPane`] is scrivo's handle to *one* nvim window shown in a pane; it references the
//! window/grid by id and does not own nvim (§6.4). Module H builds tabs/splits out of these.

pub mod grid;
pub mod input;
pub mod nvim;
pub mod render;

use std::path::PathBuf;

use crate::editor::grid::WinId;

/// One editor pane = one nvim window placed in a scrivo rect (§6.4). Grid id is resolved from
/// the window via the shared model at render time, so it isn't stored here. Consumed by module
/// H (editor group / tabs / splits).
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct EditorPane {
    pub win: WinId,
    /// Path of the buffer currently shown, for the tab label (updated from `BufEnter`).
    pub path: Option<PathBuf>,
    /// Whether the buffer has unsaved changes (the tab's `●` marker).
    pub dirty: bool,
}

#[allow(dead_code)]
impl EditorPane {
    pub fn new(win: WinId) -> Self {
        EditorPane {
            win,
            path: None,
            dirty: false,
        }
    }
}
