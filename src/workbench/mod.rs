//! Workbench chrome (`docs/DESIGN.md` §5, §10 module G): the frame around the editor —
//! Menu Bar, Activity Bar, Side Bar container, Panel, Status Bar. Owned directly by `App` (the
//! integrator, §6.2) rather than being pluggable `View`s; the pluggable panels live in
//! `views/` and are hosted by [`side_bar::SideBar`].
//!
//! `editor_group` (module H) is the sixth workbench piece but depends on the editor (module B),
//! so it lands separately.

pub mod activity_bar;
pub mod editor_group;
pub mod menu_bar;
pub mod panel;
pub mod side_bar;
pub mod status_bar;
