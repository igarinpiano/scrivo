//! Source Control view (`docs/DESIGN.md` §10 module E): the working-tree change list with
//! stage/unstage, backed by `git/mod.rs`. Distinct from Git Tools (§16) — this is just the SCM
//! working set.
//!
//! Keys: `j`/`k`/arrows navigate, `s` stage, `u` unstage, `Enter` opens the file. Stage/unstage
//! run git2 off-thread (`Cmd::Spawn`) and refresh the snapshot afterward.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Paragraph, Widget};

use crate::component::{Cmd, Component, Ctx, Msg, RenderCtx};
use crate::focus::SideBarView;
use crate::git::{self, StatusSnapshot};
use crate::views::View;

pub struct Scm {
    snapshot: StatusSnapshot,
    selected: usize,
}

impl Scm {
    pub fn new() -> Self {
        Scm {
            snapshot: StatusSnapshot::default(),
            selected: 0,
        }
    }

    fn entry_count(&self) -> usize {
        self.snapshot.entries.len()
    }

    fn selected_path(&self) -> Option<PathBuf> {
        self.snapshot
            .entries
            .get(self.selected)
            .map(|e| e.path.clone())
    }

    fn selected_staged(&self) -> bool {
        self.snapshot
            .entries
            .get(self.selected)
            .map(|e| e.staged)
            .unwrap_or(false)
    }

    fn move_cursor(&mut self, delta: isize) {
        let n = self.entry_count();
        if n == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).clamp(0, n as isize - 1) as usize;
    }

    /// Build a `Cmd` that runs `op` (stage/unstage) off-thread, then re-reads status.
    fn git_op(root: PathBuf, path: PathBuf, stage: bool) -> Cmd {
        Cmd::Spawn(Box::pin(async move {
            let root2 = root.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let r = if stage {
                    git::stage(&root2, &path)
                } else {
                    git::unstage(&root2, &path)
                };
                if let Err(e) = r {
                    tracing::warn!(error = %format!("{e:#}"), "git stage/unstage failed");
                }
            })
            .await;
            let snap = tokio::task::spawn_blocking(move || git::status(&root))
                .await
                .ok()?;
            Some(Msg::GitStatus(snap))
        }))
    }

    fn handle_key(&mut self, key: &KeyEvent, ctx: &Ctx) -> Cmd {
        match key.code {
            KeyCode::Down | KeyCode::Char('j') => {
                self.move_cursor(1);
                Cmd::None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.move_cursor(-1);
                Cmd::None
            }
            KeyCode::Char('s') => {
                if let Some(path) = self.selected_path() {
                    return Self::git_op(ctx.workspace_root.to_path_buf(), path, true);
                }
                Cmd::None
            }
            KeyCode::Char('u') => {
                if let Some(path) = self.selected_path() {
                    return Self::git_op(ctx.workspace_root.to_path_buf(), path, false);
                }
                Cmd::None
            }
            KeyCode::Enter => {
                if let Some(rel) = self.selected_path() {
                    // Open the absolute path in the editor.
                    let abs = ctx.workspace_root.join(&rel);
                    let _ = ctx.tx.send(Msg::OpenFile(abs));
                }
                Cmd::None
            }
            KeyCode::Char(' ') => {
                // Space toggles stage/unstage.
                if let Some(path) = self.selected_path() {
                    return Self::git_op(
                        ctx.workspace_root.to_path_buf(),
                        path,
                        !self.selected_staged(),
                    );
                }
                Cmd::None
            }
            _ => Cmd::None,
        }
    }
}

impl Component for Scm {
    fn update(&mut self, msg: &Msg, ctx: &mut Ctx) -> Cmd {
        match msg {
            Msg::GitStatus(snap) => {
                self.snapshot = snap.clone();
                if self.selected >= self.entry_count() {
                    self.selected = self.entry_count().saturating_sub(1);
                }
                Cmd::None
            }
            Msg::Key(key) if key.modifiers.is_empty() => self.handle_key(key, ctx),
            _ => Cmd::None,
        }
    }

    fn view(&self, area: Rect, buf: &mut Buffer, rc: &RenderCtx) {
        let theme = rc.theme;
        if self.snapshot.no_repo {
            Paragraph::new("Not a git repository")
                .alignment(Alignment::Center)
                .style(Style::default().fg(theme.dim_fg))
                .render(area, buf);
            return;
        }
        if self.snapshot.entries.is_empty() {
            Paragraph::new("No changes")
                .alignment(Alignment::Center)
                .style(Style::default().fg(theme.dim_fg))
                .render(area, buf);
            return;
        }

        let staged = self.snapshot.staged_count();
        let changed = self.snapshot.changed_count();
        let header = format!("Staged: {staged}   Changes: {changed}");
        buf.set_stringn(
            area.x,
            area.y,
            &header,
            area.width as usize,
            Style::default().fg(theme.dim_fg),
        );

        let list_top = area.y + 1;
        let height = area.height.saturating_sub(1) as usize;
        let scroll = self.selected.saturating_sub(height.saturating_sub(1));
        for (row, entry) in self
            .snapshot
            .entries
            .iter()
            .enumerate()
            .skip(scroll)
            .take(height)
        {
            let y = list_top + (row - scroll) as u16;
            let marker = if entry.staged { "●" } else { " " };
            let text = format!("{marker} {} {}", entry.code, entry.path.display());
            let base = if entry.staged {
                Style::default().fg(theme.accent)
            } else if entry.code == '?' {
                Style::default().fg(theme.dim_fg)
            } else {
                Style::default().fg(theme.fg)
            };
            let style = if row == self.selected {
                base.bg(theme.selection_bg).add_modifier(Modifier::BOLD)
            } else {
                base
            };
            buf.set_stringn(area.x, y, &text, area.width as usize, style);
        }
    }
}

impl View for Scm {
    fn title(&self) -> &str {
        "SOURCE CONTROL"
    }
    fn activity_icon(&self) -> &str {
        "⑂"
    }
    fn kind(&self) -> SideBarView {
        SideBarView::Scm
    }
}
