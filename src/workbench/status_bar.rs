//! Status Bar: the bottom info line (`docs/DESIGN.md` §4.1, §4.2). Renders branch, diagnostic
//! counts, cursor position, indentation, encoding, language, and editor mode, plus two clickable
//! buttons: the branch (opens a branch/tag picker) and a Commit Graph button (shows the graph in
//! the main area) — VSCode-style.
//!
//! Fields are updated by `App` from the relevant `Msg` (git status, nvim `ModeChanged`/
//! `CursorMoved`/`BufEnter`, §8.6); this type holds them, draws them, and hit-tests clicks.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use crate::theme::Theme;

/// A clickable region of the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusClick {
    /// The branch segment — opens the branch/tag picker.
    Branch,
    /// The Commit Graph button — shows the graph in the main editor area.
    CommitGraph,
}

#[derive(Debug, Clone)]
pub struct StatusBar {
    pub branch: Option<String>,
    pub errors: u32,
    pub warnings: u32,
    pub line: u32,
    pub col: u32,
    pub indent: String,
    pub encoding: String,
    pub language: String,
    pub mode: String,
}

impl Default for StatusBar {
    fn default() -> Self {
        StatusBar {
            branch: None,
            errors: 0,
            warnings: 0,
            line: 1,
            col: 1,
            indent: "Spaces: 4".to_string(),
            encoding: "UTF-8".to_string(),
            language: "Plain Text".to_string(),
            mode: "NORMAL".to_string(),
        }
    }
}

impl StatusBar {
    fn branch_text(&self) -> String {
        let branch = self.branch.as_deref().unwrap_or("—");
        format!(" ⎇ {branch} ")
    }

    const GRAPH_TEXT: &'static str = " ◆ Commit Graph ";

    fn diag_text(&self) -> String {
        format!("  ✖ {} ⚠ {} ", self.errors, self.warnings)
    }

    /// Hit-test a click at `(x, y)` to a clickable button, if any.
    pub fn hit(&self, area: Rect, x: u16, y: u16) -> Option<StatusClick> {
        if y != area.y {
            return None;
        }
        let branch_w = self.branch_text().chars().count() as u16;
        let graph_w = Self::GRAPH_TEXT.chars().count() as u16;
        let branch_start = area.x;
        let graph_start = branch_start + branch_w;
        if x >= branch_start && x < graph_start {
            Some(StatusClick::Branch)
        } else if x >= graph_start && x < graph_start + graph_w {
            Some(StatusClick::CommitGraph)
        } else {
            None
        }
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer, theme: &Theme) {
        let base = Style::default()
            .fg(theme.status_bar_fg)
            .bg(theme.status_bar_bg);
        buf.set_style(area, base);

        // Left: [branch button][graph button][diagnostics].
        let branch = self.branch_text();
        let mut x = area.x;
        x = self.put(buf, x, area, &branch, base.add_modifier(Modifier::BOLD));
        x = self.put(buf, x, area, Self::GRAPH_TEXT, base);
        let _ = self.put(buf, x, area, &self.diag_text(), base);

        // Right: cursor position + file info, right-aligned, without clobbering the left cluster.
        let left_end = area.x + (branch.chars().count() + Self::GRAPH_TEXT.chars().count()) as u16;
        let right = format!(
            "Ln {}, Col {}   {}   {}   {}   {} ",
            self.line, self.col, self.indent, self.encoding, self.language, self.mode
        );
        let right_w = right.chars().count() as u16;
        if right_w < area.width {
            let rx = area.x + area.width - right_w;
            if rx >= left_end {
                buf.set_stringn(rx, area.y, &right, right_w as usize, base);
            }
        }
    }

    /// Write `text` at `x` (clamped to `area`), returning the next x.
    fn put(&self, buf: &mut Buffer, x: u16, area: Rect, text: &str, style: Style) -> u16 {
        let remaining = (area.x + area.width).saturating_sub(x);
        buf.set_stringn(x, area.y, text, remaining as usize, style);
        (x + text.chars().count() as u16).min(area.x + area.width)
    }
}
