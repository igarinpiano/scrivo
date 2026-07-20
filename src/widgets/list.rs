//! Simple single-level selectable list, shared by the command palette / quick open (module D)
//! and any Side Bar view that doesn't need a tree's nesting.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::{Block, Borders, StatefulWidget, Widget};

use crate::theme::Theme;

#[derive(Debug, Clone, Copy, Default)]
pub struct ListState {
    pub selected: usize,
    pub scroll_offset: usize,
}

pub struct SelectList<'a> {
    pub title: &'a str,
    pub items: &'a [String],
    pub theme: &'a Theme,
    pub focused: bool,
}

impl StatefulWidget for SelectList<'_> {
    type State = ListState;

    fn render(self, area: Rect, buf: &mut Buffer, _state: &mut Self::State) {
        let title = format!("{} ({})", self.title, self.items.len());
        let block = Block::default()
            .title(title)
            .borders(Borders::ALL)
            .border_style(self.theme.border_style(self.focused));
        // Row rendering/highlight/scrolling lands with the first real consumer (module D).
        block.render(area, buf);
    }
}
