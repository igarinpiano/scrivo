//! Commit Graph view (`docs/DESIGN.md` §16.2, §16.3, §10 module K): a box-drawing commit graph
//! (with branch/merge connectors, `git/graph.rs`) plus an integrated search filter (§16.3).
//! Shown in the Side Bar, or driven by `App` in a main-area/panel tab. Data arrives as
//! `Msg::Custom(GraphData)`.
//!
//! Compare (§16.3): Space marks up to two commits; the header shows the selected range. Enter
//! opens the selected commit's detail (handled by the container).

use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Paragraph, Widget};

use crate::component::{Cmd, Component, Ctx, Msg, RenderCtx};
use crate::focus::SideBarView;
use crate::git::graph::GraphLine;
use crate::views::View;
use crate::widgets::input_box::InputBoxState;

/// Payload delivered via `Msg::Custom` when the graph loads.
pub struct GraphData(pub Vec<GraphLine>);

pub struct GraphView {
    lines: Vec<GraphLine>,
    /// Indices into `lines` currently displayed (all lines, or just matching commits when
    /// filtering — connectors are dropped while a filter is active).
    display: Vec<usize>,
    /// Indices into `display` that are commit lines (cursor lands only on these).
    selectable: Vec<usize>,
    /// Index into `selectable`.
    selected: usize,
    filter: InputBoxState,
    /// Marked commit short ids for Compare (max two, §16.3).
    marked: Vec<String>,
    loaded: bool,
}

impl GraphView {
    pub fn new() -> Self {
        GraphView {
            lines: Vec::new(),
            display: Vec::new(),
            selectable: Vec::new(),
            selected: 0,
            filter: InputBoxState::default(),
            marked: Vec::new(),
            loaded: false,
        }
    }

    pub fn set_rows(&mut self, lines: Vec<GraphLine>) {
        self.lines = lines;
        self.loaded = true;
        self.refilter();
    }

    fn commit_at(&self, line_idx: usize) -> Option<&crate::git::log::CommitInfo> {
        match self.lines.get(line_idx) {
            Some(GraphLine::Commit { commit, .. }) => Some(commit),
            _ => None,
        }
    }

    fn refilter(&mut self) {
        let q = self.filter.value.to_lowercase();
        self.display.clear();
        for (i, line) in self.lines.iter().enumerate() {
            match line {
                GraphLine::Commit { commit, .. } => {
                    let matches = q.is_empty()
                        || commit.summary.to_lowercase().contains(&q)
                        || commit.author.to_lowercase().contains(&q)
                        || commit.short_id.contains(&q);
                    if matches {
                        self.display.push(i);
                    }
                }
                // Connector lines only make sense in the full, unfiltered graph.
                GraphLine::Connector { .. } => {
                    if q.is_empty() {
                        self.display.push(i);
                    }
                }
            }
        }
        self.selectable = self
            .display
            .iter()
            .enumerate()
            .filter(|(_, line_idx)| matches!(&self.lines[**line_idx], GraphLine::Commit { .. }))
            .map(|(pos, _)| pos)
            .collect();
        self.selected = 0;
    }

    fn move_cursor(&mut self, delta: isize) {
        if self.selectable.is_empty() {
            return;
        }
        let n = self.selectable.len() as isize;
        self.selected = (self.selected as isize + delta).clamp(0, n - 1) as usize;
    }

    /// Scroll by `delta` commits (mouse wheel), moving the cursor so the view follows.
    pub fn scroll(&mut self, delta: isize) {
        self.move_cursor(delta);
    }

    /// The short sha of the commit at the cursor (for opening its detail).
    pub fn selected_sha(&self) -> Option<String> {
        let disp = *self.selectable.get(self.selected)?;
        let line_idx = *self.display.get(disp)?;
        self.commit_at(line_idx).map(|c| c.short_id.clone())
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
        if let Some(id) = self.selected_sha() {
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
    fn update(&mut self, msg: &Msg, ctx: &mut Ctx) -> Cmd {
        match msg {
            Msg::Custom(any) => {
                if let Some(data) = any.downcast_ref::<GraphData>() {
                    self.set_rows(clone_lines(&data.0));
                }
                Cmd::None
            }
            Msg::Key(key)
                if key.modifiers.is_empty() && key.code == crossterm::event::KeyCode::Enter =>
            {
                if let Some(sha) = self.selected_sha() {
                    let _ = ctx
                        .tx
                        .send(Msg::Custom(Box::new(crate::app::ShowCommitDetail(sha))));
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
            "/ filter  (Space: mark for compare, Enter: details)".to_string()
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

        if self.display.is_empty() {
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

        // Scroll so the selected commit's line stays visible.
        let selected_disp = self.selectable.get(self.selected).copied().unwrap_or(0);
        let height = body.height as usize;
        let scroll = selected_disp.saturating_sub(height.saturating_sub(1));

        for (vis, &line_idx) in self.display.iter().enumerate().skip(scroll).take(height) {
            let y = body.y + (vis - scroll) as u16;
            match &self.lines[line_idx] {
                GraphLine::Commit { commit, prefix } => {
                    let marked = self.marked.contains(&commit.short_id);
                    let mark = if marked { "◆ " } else { "" };
                    let text = format!(
                        "{prefix}{mark}{} {}  ({}, {})",
                        commit.short_id, commit.summary, commit.author, commit.time
                    );
                    let base = Style::default().fg(theme.fg);
                    let style = if vis == selected_disp {
                        base.bg(theme.selection_bg).add_modifier(Modifier::BOLD)
                    } else if marked {
                        base.fg(theme.accent)
                    } else {
                        base
                    };
                    buf.set_stringn(body.x, y, &text, body.width as usize, style);
                }
                GraphLine::Connector { prefix } => {
                    buf.set_stringn(
                        body.x,
                        y,
                        prefix,
                        body.width as usize,
                        Style::default().fg(theme.dim_fg),
                    );
                }
            }
        }
    }
}

/// Clone a slice of graph lines (they're cheap-ish; used when fanning data out to multiple
/// graph instances).
fn clone_lines(lines: &[GraphLine]) -> Vec<GraphLine> {
    lines.to_vec()
}

impl View for GraphView {
    fn title(&self) -> &str {
        "COMMIT GRAPH"
    }
    fn activity_icon(&self) -> &str {
        "GL"
    }
    fn kind(&self) -> SideBarView {
        SideBarView::Graph
    }
}
