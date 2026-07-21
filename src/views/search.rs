//! Search view (`docs/DESIGN.md` §10 module F): full-text search via `rg --json`, results
//! grouped by file, Enter jumps to the hit.
//!
//! Type a query and press Enter to run `rg`; Up/Down navigate results; Enter on a result (when
//! the query is unchanged) opens the file at the line via `Msg::OpenFileAt`.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use crate::component::{Cmd, Component, Ctx, Msg, RenderCtx};
use crate::focus::SideBarView;
use crate::views::View;
use crate::widgets::input_box::InputBoxState;

#[derive(Debug, Clone)]
pub struct SearchMatch {
    pub path: PathBuf,
    pub line: u32,
    pub col: u32,
    pub text: String,
}

/// Payload of `Msg::SearchResults` (§6.1). Carries the query it was for so stale results from a
/// superseded search can be dropped.
#[derive(Debug, Clone)]
pub struct Results {
    pub query: String,
    pub matches: Vec<SearchMatch>,
    /// True when `rg` couldn't be run (not installed); the view shows guidance.
    pub rg_missing: bool,
}

/// Cap results so a broad query can't flood the panel / the channel.
const MAX_MATCHES: usize = 2000;

pub struct Search {
    input: InputBoxState,
    results: Vec<SearchMatch>,
    /// The query the current `results` are for.
    searched_query: String,
    /// The query of the most recently *dispatched* search. `Msg::SearchResults` for any other
    /// query is a late/superseded response and is dropped, so a slow broad search can't overwrite
    /// a narrower one the user has since asked for.
    pending_query: String,
    selected: usize,
    rg_missing: bool,
}

impl Search {
    pub fn new() -> Self {
        Search {
            input: InputBoxState::default(),
            results: Vec::new(),
            searched_query: String::new(),
            pending_query: String::new(),
            selected: 0,
            rg_missing: false,
        }
    }

    fn run_search(&mut self, query: String, ctx: &Ctx) -> Cmd {
        self.pending_query = query.clone();
        let root = ctx.workspace_root.to_path_buf();
        Cmd::Spawn(Box::pin(async move {
            let results = run_ripgrep(&root, &query).await;
            Some(Msg::SearchResults(results))
        }))
    }

    fn move_cursor(&mut self, delta: isize) {
        if self.results.is_empty() {
            return;
        }
        let n = self.results.len() as isize;
        self.selected = (self.selected as isize + delta).clamp(0, n - 1) as usize;
    }

    fn handle_key(&mut self, key: &KeyEvent, ctx: &Ctx) -> Cmd {
        match key.code {
            KeyCode::Enter => {
                let query = self.input.value.trim().to_string();
                if query.is_empty() {
                    return Cmd::None;
                }
                if query != self.searched_query {
                    // Query changed: run the search.
                    return self.run_search(query, ctx);
                }
                // Same query: open the selected hit.
                if let Some(m) = self.results.get(self.selected) {
                    let _ = ctx.tx.send(Msg::OpenFileAt {
                        path: m.path.clone(),
                        line: m.line,
                        col: m.col,
                    });
                }
                Cmd::None
            }
            KeyCode::Down => {
                self.move_cursor(1);
                Cmd::None
            }
            KeyCode::Up => {
                self.move_cursor(-1);
                Cmd::None
            }
            KeyCode::Backspace => {
                self.input.backspace();
                Cmd::None
            }
            KeyCode::Char(c) => {
                self.input.insert_char(c);
                Cmd::None
            }
            _ => Cmd::None,
        }
    }
}

impl Component for Search {
    fn update(&mut self, msg: &Msg, ctx: &mut Ctx) -> Cmd {
        match msg {
            Msg::SearchResults(results) => {
                if results.query != self.pending_query {
                    // A late result from a search the user has since superseded.
                    return Cmd::None;
                }
                self.results = results.matches.clone();
                self.searched_query = results.query.clone();
                self.rg_missing = results.rg_missing;
                self.selected = 0;
                Cmd::None
            }
            Msg::Key(key) if key.modifiers.is_empty() => self.handle_key(key, ctx),
            _ => Cmd::None,
        }
    }

    fn view(&self, area: Rect, buf: &mut Buffer, rc: &RenderCtx) {
        let theme = rc.theme;
        if area.height == 0 {
            return;
        }

        // Query line.
        let query = if self.input.value.is_empty() {
            "> (type a query, Enter to search)".to_string()
        } else {
            format!("> {}", self.input.value)
        };
        let qstyle = if self.input.value.is_empty() {
            Style::default().fg(theme.dim_fg)
        } else {
            Style::default().fg(theme.fg)
        };
        buf.set_stringn(area.x, area.y, &query, area.width as usize, qstyle);

        if area.height < 2 {
            return;
        }
        let body = Rect {
            y: area.y + 1,
            height: area.height - 1,
            ..area
        };

        if self.rg_missing {
            buf.set_stringn(
                body.x,
                body.y,
                "ripgrep (rg) not found",
                body.width as usize,
                Style::default().fg(theme.dim_fg),
            );
            return;
        }
        if self.results.is_empty() {
            let msg = if self.searched_query.is_empty() {
                ""
            } else {
                "No results"
            };
            buf.set_stringn(
                body.x,
                body.y,
                msg,
                body.width as usize,
                Style::default().fg(theme.dim_fg),
            );
            return;
        }

        let height = body.height as usize;
        let scroll = self.selected.saturating_sub(height.saturating_sub(1));
        for (row, m) in self.results.iter().enumerate().skip(scroll).take(height) {
            let y = body.y + (row - scroll) as u16;
            let file = m
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let text = format!("{}:{}  {}", file, m.line, m.text.trim());
            let style = if row == self.selected {
                Style::default()
                    .fg(theme.fg)
                    .bg(theme.selection_bg)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.fg)
            };
            buf.set_stringn(body.x, y, &text, body.width as usize, style);
        }
    }
}

impl View for Search {
    fn title(&self) -> &str {
        "SEARCH"
    }
    fn activity_icon(&self) -> &str {
        "🔍"
    }
    fn kind(&self) -> SideBarView {
        SideBarView::Search
    }
}

/// Run `rg --json <query>` in `root` and parse the match stream. Returns `rg_missing` if rg
/// isn't installed (§12: rg is an optional dependency).
async fn run_ripgrep(root: &std::path::Path, query: &str) -> Results {
    use tokio::process::Command;
    let output = Command::new("rg")
        .arg("--json")
        .arg("--")
        .arg(query)
        .current_dir(root)
        .output()
        .await;

    let output = match output {
        Ok(o) => o,
        Err(_) => {
            return Results {
                query: query.to_string(),
                matches: Vec::new(),
                rg_missing: true,
            };
        }
    };

    let mut matches = Vec::new();
    for line in output.stdout.split(|&b| b == b'\n') {
        if line.is_empty() || matches.len() >= MAX_MATCHES {
            continue;
        }
        if let Some(m) = parse_rg_match(line, root) {
            matches.push(m);
        }
    }

    Results {
        query: query.to_string(),
        matches,
        rg_missing: false,
    }
}

/// Parse one `rg --json` line, returning a match if it's a `"type":"match"` record.
fn parse_rg_match(line: &[u8], root: &std::path::Path) -> Option<SearchMatch> {
    let v: serde_json::Value = serde_json::from_slice(line).ok()?;
    if v.get("type")?.as_str()? != "match" {
        return None;
    }
    let data = v.get("data")?;
    let rel = data.get("path")?.get("text")?.as_str()?;
    let line_number = data.get("line_number")?.as_u64()? as u32;
    let text = data
        .get("lines")
        .and_then(|l| l.get("text"))
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .trim_end_matches('\n')
        .to_string();
    let col = data
        .get("submatches")
        .and_then(|s| s.as_array())
        .and_then(|a| a.first())
        .and_then(|m| m.get("start"))
        .and_then(|s| s.as_u64())
        .map(|c| c as u32 + 1)
        .unwrap_or(1);
    Some(SearchMatch {
        path: root.join(rel),
        line: line_number,
        col,
        text,
    })
}
