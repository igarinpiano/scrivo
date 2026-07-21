//! A scrollable read-only text document shown as a main-area tab (`docs/DESIGN.md` §16.2 Commit
//! Details). App fills it with `git::commit_details` output; lines are colored by their diff
//! prefix. Scrolls with arrows/PageUp/Down and the mouse wheel.

use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Paragraph, Widget};

use crate::theme::Theme;

#[derive(Default)]
pub struct DetailView {
    lines: Vec<String>,
    scroll: usize,
}

impl DetailView {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_lines(&mut self, lines: Vec<String>) {
        self.lines = lines;
        self.scroll = 0;
    }

    /// Scroll by `delta` lines (positive = down), clamped to content.
    pub fn scroll(&mut self, delta: isize) {
        let max = self.lines.len().saturating_sub(1);
        let next = (self.scroll as isize + delta).clamp(0, max as isize);
        self.scroll = next as usize;
    }

    pub fn on_key(&mut self, key: &crossterm::event::KeyEvent) {
        use crossterm::event::KeyCode::*;
        match key.code {
            Down | Char('j') => self.scroll(1),
            Up | Char('k') => self.scroll(-1),
            PageDown | Char(' ') => self.scroll(20),
            PageUp => self.scroll(-20),
            Home | Char('g') => self.scroll = 0,
            End | Char('G') => self.scroll = self.lines.len().saturating_sub(1),
            _ => {}
        }
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer, theme: &Theme) {
        if self.lines.is_empty() {
            Paragraph::new("(nothing to show)")
                .alignment(Alignment::Center)
                .style(Style::default().fg(theme.dim_fg))
                .render(area, buf);
            return;
        }
        let height = area.height as usize;
        for (row, line) in self.lines.iter().enumerate().skip(self.scroll).take(height) {
            let y = area.y + (row - self.scroll) as u16;
            buf.set_stringn(
                area.x,
                y,
                line,
                area.width as usize,
                line_style(line, theme),
            );
        }
    }
}

/// Color a diff/detail line by its leading character.
fn line_style(line: &str, theme: &Theme) -> Style {
    let first = line.chars().next().unwrap_or(' ');
    match first {
        '+' => Style::default().fg(ratatui::style::Color::Green),
        '-' => Style::default().fg(ratatui::style::Color::Red),
        '@' => Style::default().fg(theme.accent),
        _ if line.starts_with("commit ")
            || line.starts_with("Author:")
            || line.starts_with("Date:") =>
        {
            Style::default().fg(theme.fg).add_modifier(Modifier::BOLD)
        }
        _ => Style::default().fg(theme.fg),
    }
}
