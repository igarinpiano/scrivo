//! Side Bar views (`docs/DESIGN.md` §6.3): the pluggable panels the Side Bar hosts
//! (Explorer/Search/SCM/Outline/Git Tools/Graph/Todo/Bookmarks/Insights).
//!
//! Each view implements [`View`] (which extends `Component`, §6.1) and coordinates with the
//! rest of the app *only* by emitting `Msg` via `ctx.tx` — it never calls another module
//! directly (§6.3, keeps the graph loosely coupled).
//!
//! Modules land here over Phase 1: C=explorer, F=search, E=scm, J=git_tools, K=graph,
//! L=bookmarks, M=todo/insights, plus outline. Until a module ships, the Side Bar falls back to
//! a titled placeholder for that `SideBarView` (see `workbench/side_bar.rs`).

use crate::component::Component;
use crate::focus::SideBarView;

pub mod bookmarks;
pub mod detail;
pub mod explorer;
pub mod git_tools;
pub mod graph;
pub mod insights;
pub mod placeholder;
pub mod scm;
pub mod search;
pub mod todo;

/// A panel that can be shown in the Side Bar.
pub trait View: Component {
    /// Uppercase heading shown at the top of the Side Bar (`"EXPLORER"`, VSCode-style, §14).
    fn title(&self) -> &str;
    /// One- or two-char Activity Bar glyph (§4.2). Part of the §6.3 contract; the Activity Bar
    /// currently sources its own glyphs, so this isn't consumed yet.
    #[allow(dead_code)]
    fn activity_icon(&self) -> &str;
    /// Which `SideBarView` slot this view fills — lets the Side Bar/Activity Bar match a view
    /// to its focus state and toggle.
    fn kind(&self) -> SideBarView;
}
