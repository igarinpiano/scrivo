//! Editor group tab bar (`docs/DESIGN.md` §4.1, §8.6, §10 module H): the tabs above the editor,
//! one per open Neovim buffer. scrivo owns the tab strip and drives buffer switching over RPC
//! (`:buffer N`/`:bnext`/`:bprev`/`:bd`); the buffer set is learned from `BufEnter`/`Modified`
//! autocmd events (§8.6).
//!
//! Splits (left/right/up/down) are the other half of module H and are tracked separately by
//! `App` via nvim's own window splitting (see `docs/DECISIONS.md`).

use std::path::{Path, PathBuf};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use crate::theme::Theme;

#[derive(Debug, Clone)]
pub struct EditorTab {
    pub buf: i64,
    pub name: String,
    pub path: Option<PathBuf>,
    pub dirty: bool,
}

#[derive(Debug, Default)]
pub struct EditorGroup {
    tabs: Vec<EditorTab>,
    active_buf: i64,
}

impl EditorGroup {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    /// A buffer became active (`BufEnter`): add it if new, and mark it the active tab. Buffers
    /// with no name (e.g. the startup scratch) are skipped so the tab bar isn't cluttered.
    pub fn on_buf_enter(&mut self, buf: i64, path: Option<PathBuf>) {
        self.active_buf = buf;
        if let Some(existing) = self.tabs.iter_mut().find(|t| t.buf == buf) {
            if path.is_some() {
                existing.path = path.clone();
                existing.name = tab_name(path.as_deref());
            }
            return;
        }
        if path.is_none() {
            return; // don't create a tab for an unnamed buffer
        }
        self.tabs.push(EditorTab {
            buf,
            name: tab_name(path.as_deref()),
            path,
            dirty: false,
        });
    }

    /// A buffer's modified flag changed (`BufModifiedSet`).
    pub fn on_modified(&mut self, buf: i64, dirty: bool) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.buf == buf) {
            tab.dirty = dirty;
        }
    }

    /// Remove a closed buffer's tab (after `:bd`).
    pub fn on_buf_closed(&mut self, buf: i64) {
        self.tabs.retain(|t| t.buf != buf);
    }

    /// Hit-test a click on the tab strip (row `area.y`) to the buffer id of the tab clicked.
    pub fn tab_at(&self, area: Rect, x: u16, y: u16) -> Option<i64> {
        if y != area.y {
            return None;
        }
        let mut cursor = area.x;
        for tab in &self.tabs {
            let w = tab_label(tab).chars().count() as u16;
            if x >= cursor && x < cursor + w {
                return Some(tab.buf);
            }
            cursor += w;
        }
        None
    }

    /// Draw the tab strip into a single-row `area`.
    pub fn render(&self, area: Rect, buf: &mut Buffer, theme: &Theme) {
        buf.set_style(area, Style::default().bg(theme.bg));
        let mut x = area.x;
        for tab in &self.tabs {
            let label = tab_label(tab);
            let active = tab.buf == self.active_buf;
            let style = if active {
                Style::default()
                    .fg(theme.fg)
                    .bg(theme.selection_bg)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.dim_fg).bg(theme.bg)
            };
            let width = area.width.saturating_sub(x - area.x);
            buf.set_stringn(x, area.y, &label, width as usize, style);
            x += label.chars().count() as u16;
            if x >= area.x + area.width {
                break;
            }
        }
    }
}

fn tab_name(path: Option<&Path>) -> String {
    path.and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "[No Name]".to_string())
}

fn tab_label(tab: &EditorTab) -> String {
    let dirty = if tab.dirty { "●" } else { "✕" };
    format!(" {} {} ", tab.name, dirty)
}
