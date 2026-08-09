//! Activity Bar: the far-left icon column that switches Side Bar views (`docs/DESIGN.md` §4.2,
//! §16.8, §17.5).
//!
//! Which icons appear is derived from `Config`'s `[extensions]` table every render, so the
//! toggle state is the single source of truth (§6.8): Git Tools hides when `git_tools = false`,
//! and the grouped EXTENSIONS icon hides when todo/bookmarks/project_insights are all off.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use crate::config::Config;
use crate::focus::SideBarView;
use crate::theme::Theme;

/// One Activity Bar entry: an icon glyph, the Side Bar view it activates, and (for grouped
/// entries) a label used in tooltips/tests.
#[derive(Debug, Clone, Copy)]
pub struct ActivityItem {
    pub icon: &'static str,
    pub view: SideBarView,
    /// Tooltip/label text; not surfaced in the TUI yet (hover tooltips are future work).
    #[allow(dead_code)]
    pub label: &'static str,
}

pub struct ActivityBar {
    /// The currently highlighted item's view. Kept even when its icon is hidden by a toggle so
    /// re-enabling the extension restores the selection.
    active: SideBarView,
}

impl Default for ActivityBar {
    fn default() -> Self {
        ActivityBar {
            active: SideBarView::Explorer,
        }
    }
}

impl ActivityBar {
    #[allow(dead_code)] // App tracks the active view via SideBar; kept for symmetry/tests
    pub fn active(&self) -> SideBarView {
        self.active
    }

    pub fn set_active(&mut self, view: SideBarView) {
        self.active = view;
    }

    /// The visible items given the current extension toggles (§6.8). Core views
    /// (Explorer/Search/SCM/Outline) are always present; Git Tools and the grouped EXTENSIONS
    /// entry are gated.
    pub fn items(config: &Config) -> Vec<ActivityItem> {
        // Two-letter labels drawn as uniform "buttons" — consistent 1-cell-wide glyphs with no
        // font dependency, unlike the earlier mix of emoji (2-wide) and box glyphs (1-wide).
        let mut items = vec![
            ActivityItem {
                icon: "Ex",
                view: SideBarView::Explorer,
                label: "Explorer",
            },
            ActivityItem {
                icon: "Se",
                view: SideBarView::Search,
                label: "Search",
            },
            ActivityItem {
                icon: "SC",
                view: SideBarView::Scm,
                label: "Source Control",
            },
            ActivityItem {
                icon: "Ol",
                view: SideBarView::Outline,
                label: "Outline",
            },
        ];
        if config.extensions.git_tools {
            items.push(ActivityItem {
                icon: "GT",
                view: SideBarView::GitTools,
                label: "Git Tools",
            });
        }
        // §17.5: one EXTENSIONS icon fronts Todo/Bookmarks/Project Insights. It lands on
        // whichever of those is enabled first; the combined panel's sections are handled by the
        // views themselves.
        if let Some(view) = extensions_landing(config) {
            items.push(ActivityItem {
                icon: "Xt",
                view,
                label: "Extensions",
            });
        }
        items
    }

    /// Hit-test a click at row `y` within `area` to the item it lands on (mouse support, §7.4).
    pub fn item_at(&self, config: &Config, area: Rect, y: u16) -> Option<SideBarView> {
        let items = Self::items(config);
        let idx = y.checked_sub(area.y)? as usize;
        items.get(idx).map(|it| it.view)
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer, theme: &Theme, config: &Config) {
        buf.set_style(area, Style::default().bg(theme.bg));
        for (i, item) in Self::items(config).into_iter().enumerate() {
            let y = area.y + i as u16;
            if y >= area.y + area.height {
                break;
            }
            let selected = item.view == self.active;
            // VSCode-style: a left accent bar marks the active button; the label brightens.
            let (bar, label_style) = if selected {
                (
                    Style::default().fg(theme.accent),
                    Style::default().fg(theme.fg).add_modifier(Modifier::BOLD),
                )
            } else {
                (
                    Style::default().fg(theme.bg),
                    Style::default().fg(theme.dim_fg),
                )
            };
            // Left indicator bar in column 0, the two-letter label after it.
            buf.set_string(area.x, y, "▎", bar);
            let x = area.x + 1 + area.width.saturating_sub(3) / 2;
            buf.set_string(x, y, item.icon, label_style);
        }
    }
}

/// The Side Bar view the grouped EXTENSIONS icon should open, or `None` when every grouped
/// extension is disabled (so the icon disappears entirely).
fn extensions_landing(config: &Config) -> Option<SideBarView> {
    if config.extensions.todos {
        Some(SideBarView::Todo)
    } else if config.extensions.bookmarks {
        Some(SideBarView::Bookmarks)
    } else if config.extensions.project_insights {
        Some(SideBarView::Insights)
    } else {
        None
    }
}
