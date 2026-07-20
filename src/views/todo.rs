//! Todo Tree view (`docs/DESIGN.md` §17.2, §10 module M): TODO/FIXME/… across the workspace,
//! sourced from `dirlens -K --json -G` when available, else an `rg` fallback. Enter jumps to the
//! hit. Results arrive as `Msg::Custom(TodoResults)` from the scan `App` triggers on activation.

use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Paragraph, Widget};

use crate::component::{Cmd, Component, Ctx, Msg, RenderCtx};
use crate::focus::SideBarView;
use crate::tools::dirlens::TodoItem;
use crate::views::View;

/// Payload delivered via `Msg::Custom` when a todo scan completes.
pub struct TodoResults(pub Vec<TodoItem>);

pub struct TodoView {
    items: Vec<TodoItem>,
    selected: usize,
    scanned: bool,
}

impl TodoView {
    pub fn new() -> Self {
        TodoView {
            items: Vec::new(),
            selected: 0,
            scanned: false,
        }
    }
}

impl Component for TodoView {
    fn update(&mut self, msg: &Msg, ctx: &mut Ctx) -> Cmd {
        match msg {
            Msg::Custom(any) => {
                if let Some(results) = any.downcast_ref::<TodoResults>() {
                    self.items = results.0.clone();
                    self.scanned = true;
                    self.selected = 0;
                }
                Cmd::None
            }
            Msg::Key(key) if key.modifiers.is_empty() => {
                use crossterm::event::KeyCode::*;
                match key.code {
                    Down | Char('j') if !self.items.is_empty() => {
                        self.selected = (self.selected + 1).min(self.items.len() - 1);
                    }
                    Up | Char('k') => self.selected = self.selected.saturating_sub(1),
                    Enter => {
                        if let Some(item) = self.items.get(self.selected) {
                            let _ = ctx.tx.send(Msg::OpenFileAt {
                                path: item.path.clone(),
                                line: item.line,
                                col: 1,
                            });
                        }
                    }
                    _ => {}
                }
                Cmd::None
            }
            _ => Cmd::None,
        }
    }

    fn view(&self, area: Rect, buf: &mut Buffer, rc: &RenderCtx) {
        let theme = rc.theme;
        if self.items.is_empty() {
            let msg = if self.scanned {
                "No TODO/FIXME found"
            } else {
                "Scanning…"
            };
            Paragraph::new(msg)
                .alignment(Alignment::Center)
                .style(Style::default().fg(theme.dim_fg))
                .render(area, buf);
            return;
        }
        let height = area.height as usize;
        let scroll = self.selected.saturating_sub(height.saturating_sub(1));
        for (row, item) in self.items.iter().enumerate().skip(scroll).take(height) {
            let y = area.y + (row - scroll) as u16;
            let file = item
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let text = format!("{} {}:{} {}", item.kind, file, item.line, item.text);
            let style = if row == self.selected {
                Style::default()
                    .fg(theme.fg)
                    .bg(theme.selection_bg)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.fg)
            };
            buf.set_stringn(area.x, y, &text, area.width as usize, style);
        }
    }
}

impl View for TodoView {
    fn title(&self) -> &str {
        "TODO"
    }
    fn activity_icon(&self) -> &str {
        "☑"
    }
    fn kind(&self) -> SideBarView {
        SideBarView::Todo
    }
}
