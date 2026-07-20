//! Reusable, presentation-only widgets shared across Side Bar views and overlays.
//!
//! Phase 0 ships the type/trait signatures with just enough rendering to prove the plumbing
//! works (a bordered block). Modules C (Explorer), D (palette/quick open) and F (search) are
//! the first real consumers and flesh out interaction (expand/collapse, selection, scrolling)
//! as they need it — see `docs/DESIGN.md` §5, §10.

pub mod input_box;
pub mod list;
pub mod tree;
