//! Git Tools panel (`docs/DESIGN.md` §16, §16.8, §10 module J): a sectioned view over
//! BRANCHES / REMOTES / STASHES / FILE HISTORY (of the current editor file) / PULL REQUESTS
//! (when `gh` is available). Distinct from the SCM working-set view (module E).
//!
//! The in-editor Git Tools features (gutter signs, inline blame, hunk ops) are handled by the
//! vendored gitsigns.nvim (§8.9); this panel is the out-of-editor half.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use crate::component::{Cmd, Component, Ctx, Msg, RenderCtx};
use crate::focus::SideBarView;
use crate::git::RefsSnapshot;
use crate::git::log::CommitInfo;
use crate::git::pr::PrInfo;
use crate::views::View;

/// Payload delivered via `Msg::Custom` when the Git Tools data loads.
pub struct GitToolsData {
    pub refs: RefsSnapshot,
    pub history: Vec<CommitInfo>,
    pub history_file: Option<String>,
    pub prs: Option<Vec<PrInfo>>,
}

/// A rendered row: either a section heading or an item.
enum Row {
    Heading(String),
    /// A selectable item; `sha` is set for commit rows (opens their detail on Enter).
    Item(String, Option<String>),
    Empty(String),
}

pub struct GitToolsView {
    data: Option<GitToolsData>,
    rows: Vec<Row>,
    /// Selectable items as `(row index, commit sha)` for cursor navigation + Enter.
    selectable: Vec<(usize, Option<String>)>,
    cursor: usize,
    scroll: std::cell::Cell<usize>,
    loaded: bool,
}

impl GitToolsView {
    pub fn new() -> Self {
        GitToolsView {
            data: None,
            rows: Vec::new(),
            selectable: Vec::new(),
            cursor: 0,
            scroll: std::cell::Cell::new(0),
            loaded: false,
        }
    }

    fn rebuild_rows(&mut self) {
        let mut rows = Vec::new();
        let Some(data) = &self.data else {
            self.rows = rows;
            self.selectable = Vec::new();
            return;
        };

        if data.refs.no_repo {
            rows.push(Row::Empty("Not a git repository".into()));
            self.rows = rows;
            self.selectable = Vec::new();
            return;
        }

        // Each item is (label, optional sha). Non-commit sections pass sha = None.
        let section = |title: &str, items: Vec<(String, Option<String>)>, rows: &mut Vec<Row>| {
            rows.push(Row::Heading(title.to_string()));
            if items.is_empty() {
                rows.push(Row::Empty("  (none)".into()));
            } else {
                for (label, sha) in items {
                    rows.push(Row::Item(label, sha));
                }
            }
            rows.push(Row::Empty(String::new()));
        };
        let plain = |labels: Vec<String>| -> Vec<(String, Option<String>)> {
            labels.into_iter().map(|l| (l, None)).collect()
        };

        let branches = data
            .refs
            .branches
            .iter()
            .map(|b| {
                let marker = if Some(b) == data.refs.current_branch.as_ref() {
                    "* "
                } else {
                    "  "
                };
                format!("{marker}{b}")
            })
            .collect();
        section("BRANCHES", plain(branches), &mut rows);
        section(
            "REMOTES",
            plain(data.refs.remotes.iter().map(|r| format!("  {r}")).collect()),
            &mut rows,
        );
        section(
            "STASHES",
            plain(data.refs.stashes.iter().map(|s| format!("  {s}")).collect()),
            &mut rows,
        );

        let fh_title = match &data.history_file {
            Some(f) => format!("FILE HISTORY — {f}"),
            None => "FILE HISTORY".to_string(),
        };
        // Commit rows carry their sha so Enter opens the commit detail (module J).
        let history: Vec<(String, Option<String>)> = data
            .history
            .iter()
            .map(|c| {
                (
                    format!("  {} {}  ({})", c.short_id, c.summary, c.time),
                    Some(c.short_id.clone()),
                )
            })
            .collect();
        section(&fh_title, history, &mut rows);

        if let Some(prs) = &data.prs {
            let items = plain(
                prs.iter()
                    .map(|p| format!("  #{} {}  ({} ← {})", p.number, p.title, p.author, p.head))
                    .collect(),
            );
            section("PULL REQUESTS", items, &mut rows);
        }

        self.selectable = rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| match r {
                Row::Item(_, sha) => Some((i, sha.clone())),
                _ => None,
            })
            .collect();
        self.rows = rows;
        if self.cursor >= self.selectable.len() {
            self.cursor = 0;
        }
    }

    /// The sha of the selected item, if it's a commit row.
    fn selected_sha(&self) -> Option<String> {
        self.selectable
            .get(self.cursor)
            .and_then(|(_, sha)| sha.clone())
    }

    fn move_cursor(&mut self, delta: isize) {
        if self.selectable.is_empty() {
            return;
        }
        let n = self.selectable.len() as isize;
        self.cursor = (self.cursor as isize + delta).clamp(0, n - 1) as usize;
    }
}

impl Component for GitToolsView {
    fn update(&mut self, msg: &Msg, ctx: &mut Ctx) -> Cmd {
        match msg {
            Msg::Custom(any) => {
                if let Some(data) = any.downcast_ref::<GitToolsData>() {
                    self.data = Some(GitToolsData {
                        refs: data.refs.clone(),
                        history: data.history.clone(),
                        history_file: data.history_file.clone(),
                        prs: data.prs.clone(),
                    });
                    self.loaded = true;
                    self.cursor = 0;
                    self.rebuild_rows();
                }
                Cmd::None
            }
            Msg::Key(key) if key.modifiers.is_empty() => {
                use crossterm::event::KeyCode::*;
                match key.code {
                    Down | Char('j') => self.move_cursor(1),
                    Up | Char('k') => self.move_cursor(-1),
                    Enter => {
                        // On a commit row, open its detail in a main-area tab (module J).
                        if let Some(sha) = self.selected_sha() {
                            let _ = ctx
                                .tx
                                .send(Msg::Custom(Box::new(crate::app::ShowCommitDetail(sha))));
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
        if !self.loaded {
            buf.set_stringn(
                area.x,
                area.y,
                "Loading…",
                area.width as usize,
                Style::default().fg(theme.dim_fg),
            );
            return;
        }

        // Keep the selected item's row on screen.
        let cursor_row = self
            .selectable
            .get(self.cursor)
            .map(|(i, _)| *i)
            .unwrap_or(0);
        let height = area.height as usize;
        let scroll = if cursor_row < self.scroll.get() {
            cursor_row
        } else if cursor_row >= self.scroll.get() + height {
            cursor_row + 1 - height
        } else {
            self.scroll.get()
        };
        self.scroll.set(scroll);

        let selected_row = self.selectable.get(self.cursor).map(|(i, _)| *i);
        for (i, row) in self.rows.iter().enumerate().skip(scroll).take(height) {
            let y = area.y + (i - scroll) as u16;
            let selected = selected_row == Some(i);
            let (text, mut style) = match row {
                Row::Heading(h) => (
                    h.clone(),
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Row::Item(it, _) => (it.clone(), Style::default().fg(theme.fg)),
                Row::Empty(e) => (e.clone(), Style::default().fg(theme.dim_fg)),
            };
            if selected {
                style = style.bg(theme.selection_bg).add_modifier(Modifier::BOLD);
            }
            buf.set_stringn(area.x, y, &text, area.width as usize, style);
        }
    }
}

impl View for GitToolsView {
    fn title(&self) -> &str {
        "GIT TOOLS"
    }
    fn activity_icon(&self) -> &str {
        "⎇"
    }
    fn kind(&self) -> SideBarView {
        SideBarView::GitTools
    }
}
