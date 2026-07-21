//! Single-line text input: command palette filter, quick open, search box, rename (modules D/F).

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::{Block, Borders, Widget};

use crate::theme::Theme;

/// Owns the edited text and byte-offset cursor position. The owning view decides what the text
/// means (a command filter, a file path, ...).
#[derive(Debug, Clone, Default)]
pub struct InputBoxState {
    pub value: String,
    pub cursor: usize,
}

impl InputBoxState {
    pub fn insert_char(&mut self, c: char) {
        self.value.insert(self.cursor, c);
        self.cursor += c.len_utf8();
    }

    /// Delete the grapheme-adjacent-ish (char) before the cursor. Full grapheme-cluster
    /// correctness (`util::unicode`) can be layered on when a consumer needs it.
    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        if let Some((prev, _)) = self.value[..self.cursor].char_indices().next_back() {
            self.value.replace_range(prev..self.cursor, "");
            self.cursor = prev;
        }
    }
}

pub struct InputBox<'a> {
    pub state: &'a InputBoxState,
    pub placeholder: &'a str,
    pub theme: &'a Theme,
    pub focused: bool,
}

impl Widget for InputBox<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(self.theme.border_style(self.focused));
        let inner = block.inner(area);
        block.render(area, buf);

        let (text, style) = if self.state.value.is_empty() {
            (self.placeholder, Style::default().fg(self.theme.dim_fg))
        } else {
            (
                self.state.value.as_str(),
                Style::default().fg(self.theme.fg),
            )
        };
        buf.set_string(inner.x, inner.y, text, style);
    }
}
