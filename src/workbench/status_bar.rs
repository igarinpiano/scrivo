//! Status Bar: the bottom info line (`docs/DESIGN.md` §4.1, §4.2). Renders branch, diagnostic
//! counts, cursor position, indentation, encoding, language, and editor mode.
//!
//! Fields are updated by `App` from the relevant `Msg` (git status, nvim `ModeChanged`/
//! `CursorMoved`/`BufEnter`, §8.6); this type only holds and draws them.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;

use crate::theme::Theme;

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
    pub fn render(&self, area: Rect, buf: &mut Buffer, theme: &Theme) {
        let base = Style::default()
            .fg(theme.status_bar_fg)
            .bg(theme.status_bar_bg);
        buf.set_style(area, base);

        let branch = self.branch.as_deref().unwrap_or("—");
        let left = format!(" ⎇ {branch}   ✖ {} ⚠ {}", self.errors, self.warnings);
        let right = format!(
            "Ln {}, Col {}   {}   {}   {}   {} ",
            self.line, self.col, self.indent, self.encoding, self.language, self.mode
        );

        buf.set_stringn(area.x, area.y, &left, area.width as usize, base);

        // Right-align the second cluster, but never overwrite the left cluster.
        let right_w = right.chars().count() as u16;
        if right_w < area.width {
            let x = area.x + area.width - right_w;
            let left_end = area.x + left.chars().count() as u16;
            if x >= left_end {
                buf.set_stringn(x, area.y, &right, right_w as usize, base);
            }
        }
    }
}
