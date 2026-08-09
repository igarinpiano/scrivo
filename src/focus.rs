//! Focus model (`docs/DESIGN.md` §4.4): exactly one part of the workbench is focused at a
//! time, and input routing (§7.3) decides where unconsumed keys/mouse go based on it.
//!
//! Phase 0 only ever sets `Focus::Editor` (§10's placeholder workbench has nothing else to
//! focus yet); the rest of this enum's shape is frozen ahead of the modules that produce those
//! other states (`#![allow(dead_code)]` reflects that, same reasoning as `component.rs`).
#![allow(dead_code)]

use crate::component::PaneId;

/// Which Side Bar view is currently shown/focused. One variant per `views/*.rs` module
/// (`docs/DESIGN.md` §5, §16.8, §17.5). Extending this list is cheap (plain data, no
/// behavior) so it lives here rather than being split across each view's own file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideBarView {
    Explorer,
    Search,
    Scm,
    Outline,
    GitTools,
    Graph,
    Todo,
    Bookmarks,
    Insights,
}

/// Overlay UI stacked above the workbench (§4.4's `Overlay(palette)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKind {
    CommandPalette,
    QuickOpen,
}

/// The single focus target, per `docs/DESIGN.md` §4.4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    ActivityBar,
    SideBar(SideBarView),
    Editor(PaneId),
    Panel(PaneId),
    Menu,
    Overlay(OverlayKind),
}

impl Focus {
    pub fn is_editor(&self) -> bool {
        matches!(self, Focus::Editor(_))
    }

    pub fn is_panel(&self) -> bool {
        matches!(self, Focus::Panel(_))
    }

    pub fn is_overlay(&self) -> bool {
        matches!(self, Focus::Overlay(_))
    }
}
