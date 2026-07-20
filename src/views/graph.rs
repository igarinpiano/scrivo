//! Commit Graph view (`docs/DESIGN.md` §16.2, §16.3, §10 module K): a box-drawing commit graph
//! with an integrated search filter (§16.3). Rows come from `git/log.rs` + `git/graph.rs`; data
//! arrives as `Msg::Custom(GraphData)` from the load `App` triggers on activation.
//!
//! Compare (§16.3): Space marks up to two commits; the header shows the selected range. (Diff
//! *display* is a follow-up — see `docs/DECISIONS.md`.)

use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Paragraph, Widget};

use crate::component::{Cmd, Component, Ctx, Msg, RenderCtx};
use crate::focus::SideBarView;
use crate::git::graph::GraphRow;
use crate::views::View;
use crate::widgets::input_box::InputBoxState;

/// Payload delivered via `Msg::Custom` when the graph history loads.
pub struct GraphData(pub Vec<GraphRow>);

pub struct GraphView {
    rows: Vec<GraphRow>,
    /// Indices into `rows` currently shown (after the search filter).
    filtered: Vec<usize>,
    selected: usize,
    filter: InputBoxState,
    /// Commits marked for Compare (short ids), max two (§16.3).
    marked: Vec<String>,
    loaded: bool,
}

impl GraphView {
    pub fn new() -> Self {
        GraphView {
            rows: Vec::new(),
            filtered: Vec::new(),
            selected: 0,
            filter: InputBoxState::default(),
            marked: Vec::new(),
            loaded: false,
        }
    }

    fn refilter(&mut self) {
        let q = self.filter.value.to_lowercase();
        self.filtered = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                q.is_empty()
                    || r.commit.summary.to_lowercase().contains(&q)
                    || r.commit.author.to_lowercase().contains(&q)
                    || r.commit.short_id.contains(&q)
            })
            .map(|(i, _)| i)
            .collect();
        self.selected = 0;
    }

    fn move_cursor(&mut self, delta: isize) {
        if self.filtered.is_empty() {
            return;
        }
        let n = self.filtered.len() as isize;
        self.selected = (self.selected as isize + delta).clamp(0, n - 1) as usize;
    }

    /// Load graph rows (used when App drives a graph shown in the main area / panel directly,
    /// not through the Side Bar). Mirrors the `Msg::Custom(GraphData)` path.
    pub fn set_rows(&mut self, rows: Vec<GraphRow>) {
        self.rows = rows;
        self.loaded = true;
        self.refilter();
    }

    /// Handle a key when App drives this graph directly (main area / panel).
    pub fn on_key(&mut self, key: &crossterm::event::KeyEvent) {
        use crossterm::event::KeyCode::*;
        match key.code {
            Down => self.move_cursor(1),
            Up => self.move_cursor(-1),
            Char(' ') => self.mark_selected(),
            Backspace => {
                self.filter.backspace();
                self.refilter();
            }
            Char(c) => {
                self.filter.insert_char(c);
                self.refilter();
            }
            _ => {}
        }
    }

    fn mark_selected(&mut self) {
        if let Some(&idx) = self.filtered.get(self.selected) {
            let id = self.rows[idx].commit.short_id.clone();
            if let Some(pos) = self.marked.iter().position(|m| *m == id) {
                self.marked.remove(pos);
            } else {
                if self.marked.len() == 2 {
                    self.marked.remove(0);
                }
                self.marked.push(id);
            }
        }
    }
}

impl Component for GraphView {
    fn update(&mut self, msg: &Msg, _ctx: &mut Ctx) -> Cmd {
        match msg {
            Msg::Custom(any) => {
                if let Some(data) = any.downcast_ref::<GraphData>() {
                    self.set_rows(data.0.clone());
                }
                Cmd::None
            }
            Msg::Key(key) if key.modifiers.is_empty() => {
                self.on_key(key);
                Cmd::None
            }
            _ => Cmd::None,
        }
    }

    fn view(&self, area: Rect, buf: &mut Buffer, rc: &RenderCtx) {
        let theme = rc.theme;
        if area.height == 0 {
            return;
        }

        // Header: search filter + compare range.
        let header = if self.marked.len() == 2 {
            format!("Compare {}..{}", self.marked[0], self.marked[1])
        } else if self.filter.value.is_empty() {
            "/ filter  (Space: mark for compare)".to_string()
        } else {
            format!("/ {}", self.filter.value)
        };
        buf.set_stringn(
            area.x,
            area.y,
            &header,
            area.width as usize,
            Style::default().fg(theme.dim_fg),
        );

        if area.height < 2 {
            return;
        }
        let body = Rect {
            y: area.y + 1,
            height: area.height - 1,
            ..area
        };

        if self.filtered.is_empty() {
            let msg = if self.loaded {
                "No commits"
            } else {
                "Loading…"
            };
            Paragraph::new(msg)
                .alignment(Alignment::Center)
                .style(Style::default().fg(theme.dim_fg))
                .render(body, buf);
            return;
        }

        let height = body.height as usize;
        let scroll = self.selected.saturating_sub(height.saturating_sub(1));
        for (vis, &idx) in self.filtered.iter().enumerate().skip(scroll).take(height) {
            let row = &self.rows[idx];
            let y = body.y + (vis - scroll) as u16;

            // Lane glyphs.
            let mut graph = String::new();
            for (i, active) in row.lanes.iter().enumerate() {
                if i == row.lane {
                    graph.push('●');
                } else if *active {
                    graph.push('│');
                } else {
                    graph.push(' ');
                }
                graph.push(' ');
            }

            let marked = self.marked.contains(&row.commit.short_id);
            let mark = if marked { "◆ " } else { "" };
            let text = format!(
                "{graph}{mark}{} {}  ({}, {})",
                row.commit.short_id, row.commit.summary, row.commit.author, row.commit.time
            );
            let base = Style::default().fg(theme.fg);
            let style = if vis == self.selected {
                base.bg(theme.selection_bg).add_modifier(Modifier::BOLD)
            } else if marked {
                base.fg(theme.accent)
            } else {
                base
            };
            buf.set_stringn(body.x, y, &text, body.width as usize, style);
        }
    }
}

impl View for GraphView {
    fn title(&self) -> &str {
        "COMMIT GRAPH"
    }
    fn activity_icon(&self) -> &str {
        "⎇"
    }
    fn kind(&self) -> SideBarView {
        SideBarView::Graph
    }
}
