//! Command palette & quick open overlay (`docs/DESIGN.md` §4.4, §7.3, §10 module D). A single
//! `Palette` powers both: a fuzzy-filtered list over an input line, floated centered above the
//! workbench. `Ctrl+Shift+P`/`F1` open it in command mode, `Ctrl+P` in quick-open mode.

pub mod command_palette;
pub mod fuzzy;
pub mod quick_open;

use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, Borders, Clear, Widget};

use crate::commands::{CommandId, CommandRegistry};
use crate::focus::OverlayKind;
use crate::palette::fuzzy::Fuzzy;
use crate::theme::Theme;
use crate::widgets::input_box::InputBoxState;

/// What activating a palette entry does.
#[derive(Debug, Clone)]
pub enum PaletteAction {
    RunCommand(CommandId),
    OpenFile(PathBuf),
    /// Check out a git branch/tag by name (status-bar branch picker, module J).
    Checkout(String),
}

pub struct PaletteItem {
    pub label: String,
    pub action: PaletteAction,
}

/// Result of feeding a key to the palette.
pub enum PaletteOutcome {
    /// Key consumed, palette stays open.
    Consumed,
    /// Close the palette without acting.
    Close,
    /// Activate this action and close.
    Activate(PaletteAction),
}

pub struct Palette {
    kind: OverlayKind,
    title: &'static str,
    input: InputBoxState,
    items: Vec<PaletteItem>,
    labels: Vec<String>,
    /// Indices into `items`, in current (filtered, ranked) display order.
    filtered: Vec<usize>,
    selected: usize,
    fuzzy: Fuzzy,
}

impl Palette {
    pub fn command(registry: &CommandRegistry) -> Self {
        Self::build(
            OverlayKind::CommandPalette,
            "Command Palette",
            command_palette::command_items(registry),
        )
    }

    pub fn quick_open(root: &Path) -> Self {
        Self::build(
            OverlayKind::QuickOpen,
            "Go to File",
            quick_open::file_items(root),
        )
    }

    /// A generic picker over caller-supplied items (e.g. the branch/tag checkout picker,
    /// module J). Uses the `QuickOpen` overlay kind for focus purposes.
    pub fn picker(title: &'static str, items: Vec<PaletteItem>) -> Self {
        Self::build(OverlayKind::QuickOpen, title, items)
    }

    fn build(kind: OverlayKind, title: &'static str, items: Vec<PaletteItem>) -> Self {
        let labels = items.iter().map(|i| i.label.clone()).collect();
        let filtered = (0..items.len()).collect();
        Palette {
            kind,
            title,
            input: InputBoxState::default(),
            items,
            labels,
            filtered,
            selected: 0,
            fuzzy: Fuzzy::new(),
        }
    }

    pub fn kind(&self) -> OverlayKind {
        self.kind
    }

    fn refilter(&mut self) {
        self.filtered = self.fuzzy.filter(&self.input.value, &self.labels);
        self.selected = 0;
    }

    fn move_selection(&mut self, delta: isize) {
        if self.filtered.is_empty() {
            return;
        }
        let n = self.filtered.len() as isize;
        self.selected = (self.selected as isize + delta).rem_euclid(n) as usize;
    }

    pub fn on_key(&mut self, key: &KeyEvent) -> PaletteOutcome {
        match key.code {
            KeyCode::Esc => PaletteOutcome::Close,
            KeyCode::Enter => match self.filtered.get(self.selected) {
                Some(&idx) => PaletteOutcome::Activate(self.items[idx].action.clone()),
                None => PaletteOutcome::Close,
            },
            KeyCode::Up => {
                self.move_selection(-1);
                PaletteOutcome::Consumed
            }
            KeyCode::Down => {
                self.move_selection(1);
                PaletteOutcome::Consumed
            }
            KeyCode::Backspace => {
                self.input.backspace();
                self.refilter();
                PaletteOutcome::Consumed
            }
            KeyCode::Char(c) => {
                self.input.insert_char(c);
                self.refilter();
                PaletteOutcome::Consumed
            }
            _ => PaletteOutcome::Consumed,
        }
    }

    /// Draw the palette centered over `screen`.
    pub fn render(&self, screen: Rect, buf: &mut Buffer, theme: &Theme) {
        let width = (screen.width * 3 / 5).clamp(30, 100).min(screen.width);
        let max_rows = 12u16;
        let height = (self.filtered.len() as u16 + 3).min(max_rows + 3);
        let x = screen.x + (screen.width.saturating_sub(width)) / 2;
        let y = screen.y + screen.height / 6;
        let area = Rect::new(x, y, width, height.min(screen.height));

        Clear.render(area, buf);
        let block = Block::default()
            .title(self.title)
            .borders(Borders::ALL)
            .border_style(Style::default().fg(theme.border_focused))
            .style(Style::default().bg(theme.bg).fg(theme.fg));
        let inner = block.inner(area);
        block.render(area, buf);
        if inner.height == 0 {
            return;
        }

        // Input line.
        let query = if self.input.value.is_empty() {
            format!("> (type to filter {} items)", self.items.len())
        } else {
            format!("> {}", self.input.value)
        };
        let query_style = if self.input.value.is_empty() {
            Style::default().fg(theme.dim_fg)
        } else {
            Style::default().fg(theme.fg)
        };
        buf.set_stringn(inner.x, inner.y, &query, inner.width as usize, query_style);

        // Result rows.
        let list_top = inner.y + 1;
        let list_h = inner.height.saturating_sub(1);
        let scroll = self
            .selected
            .saturating_sub(list_h.saturating_sub(1) as usize);
        for (row, &idx) in self
            .filtered
            .iter()
            .enumerate()
            .skip(scroll)
            .take(list_h as usize)
        {
            let y = list_top + (row - scroll) as u16;
            let selected = row == self.selected;
            let style = if selected {
                Style::default()
                    .fg(theme.fg)
                    .bg(theme.selection_bg)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.fg)
            };
            buf.set_stringn(
                inner.x,
                y,
                &self.items[idx].label,
                inner.width as usize,
                style,
            );
        }
    }
}
