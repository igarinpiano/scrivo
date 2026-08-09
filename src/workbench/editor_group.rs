//! Editor group tab bar (`docs/DESIGN.md` §4.1, §8.6, §10 module H). Tabs are either an open
//! Neovim buffer or a scrivo-rendered document (Commit Graph, commit/file details) — so Git Tools
//! views open as real tabs in the main area rather than covering the editor. The buffer set is
//! learned from BufEnter/BufModifiedSet/BufDelete autocmds; doc tabs are opened by `App`.

use std::path::{Path, PathBuf};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::UnicodeWidthStr;

use crate::theme::Theme;

/// What a tab shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabKind {
    /// An open Neovim buffer (id).
    Buffer(i64),
    /// The scrivo-rendered Commit Graph.
    CommitGraph,
    /// A scrivo-rendered detail document (commit diff / file history entry).
    Detail,
}

#[derive(Debug, Clone)]
struct EditorTab {
    kind: TabKind,
    name: String,
    dirty: bool,
}

/// What a close operation resolved to, so `App` can drive nvim appropriately.
pub enum CloseOutcome {
    /// Nothing to close.
    Nothing,
    /// Close a buffer in nvim (its id); the BufClosed event then removes the tab.
    CloseBuffer(i64),
    /// A scrivo doc tab was removed directly.
    ClosedDoc,
}

#[derive(Debug, Default)]
pub struct EditorGroup {
    tabs: Vec<EditorTab>,
    active: Option<TabKind>,
}

impl EditorGroup {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn active(&self) -> Option<&TabKind> {
        self.active.as_ref()
    }

    /// A buffer became active (`BufEnter`): add it if new (skipping unnamed scratch buffers) and
    /// make it the active tab.
    pub fn on_buf_enter(&mut self, buf: i64, path: Option<PathBuf>) {
        if let Some(existing) = self
            .tabs
            .iter_mut()
            .find(|t| t.kind == TabKind::Buffer(buf))
        {
            if path.is_some() {
                existing.name = tab_name(path.as_deref());
            }
            self.active = Some(TabKind::Buffer(buf));
            return;
        }
        if path.is_none() {
            // An unnamed buffer (e.g. the startup scratch): no tab, and don't steal `active` from
            // a doc tab — this is what keeps the welcome screen showing when there are no tabs.
            if self.tabs.is_empty() {
                self.active = None;
            }
            return;
        }
        self.tabs.push(EditorTab {
            kind: TabKind::Buffer(buf),
            name: tab_name(path.as_deref()),
            dirty: false,
        });
        self.active = Some(TabKind::Buffer(buf));
    }

    pub fn on_modified(&mut self, buf: i64, dirty: bool) {
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|t| t.kind == TabKind::Buffer(buf))
        {
            tab.dirty = dirty;
        }
    }

    /// Remove a closed buffer's tab (after `:bd`); pick a sensible new active tab.
    pub fn on_buf_closed(&mut self, buf: i64) {
        let was_active = self.active == Some(TabKind::Buffer(buf));
        self.tabs.retain(|t| t.kind != TabKind::Buffer(buf));
        if was_active {
            self.active = self.tabs.last().map(|t| t.kind.clone());
        }
    }

    /// Open (or re-focus) a scrivo document tab (Commit Graph / Detail).
    pub fn open_doc(&mut self, kind: TabKind, name: &str) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.kind == kind) {
            tab.name = name.to_string();
        } else {
            self.tabs.push(EditorTab {
                kind: kind.clone(),
                name: name.to_string(),
                dirty: false,
            });
        }
        self.active = Some(kind);
    }

    /// Make an existing tab active (e.g. on a tab click).
    pub fn set_active(&mut self, kind: TabKind) {
        if self.tabs.iter().any(|t| t.kind == kind) {
            self.active = Some(kind);
        }
    }

    /// Close the active tab. For a buffer, App must tell nvim to `:bd` it (the BufClosed event
    /// then removes the tab); for a doc, it's removed here directly.
    pub fn close_active(&mut self) -> CloseOutcome {
        match self.active.clone() {
            Some(TabKind::Buffer(id)) => CloseOutcome::CloseBuffer(id),
            Some(kind) => {
                self.tabs.retain(|t| t.kind != kind);
                self.active = self.tabs.last().map(|t| t.kind.clone());
                CloseOutcome::ClosedDoc
            }
            None => CloseOutcome::Nothing,
        }
    }

    /// Hit-test a click on the tab strip to the tab's kind.
    pub fn tab_at(&self, area: Rect, x: u16, y: u16) -> Option<TabKind> {
        if y != area.y {
            return None;
        }
        let mut cursor = area.x;
        for tab in &self.tabs {
            let w = tab_label(tab).width() as u16;
            if x >= cursor && x < cursor + w {
                return Some(tab.kind.clone());
            }
            cursor += w;
        }
        None
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer, theme: &Theme) {
        buf.set_style(area, Style::default().bg(theme.bg));
        let mut x = area.x;
        for tab in &self.tabs {
            let label = tab_label(tab);
            let active = self.active.as_ref() == Some(&tab.kind);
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
            x += label.width() as u16;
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
    let marker = if tab.dirty { "●" } else { "✕" };
    format!(" {} {} ", tab.name, marker)
}
