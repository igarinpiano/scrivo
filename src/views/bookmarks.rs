//! Bookmarks (`docs/DESIGN.md` §17.3, §10 module L): line bookmarks persisted to
//! `<workspace>/.scrivo/bookmarks.json`. Self-implemented (no vendored plugin) — the list +
//! persistence live here; nvim only draws the gutter sign.
//!
//! The [`BookmarkStore`] is shared between `App` (which toggles/persists and places nvim signs)
//! and [`BookmarksView`] (which lists + jumps) via `Rc<RefCell<..>>`, since both live on the
//! main task.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crossterm::event::KeyCode;
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Paragraph, Widget};
use serde::{Deserialize, Serialize};

use crate::component::{Cmd, Component, Ctx, Msg, RenderCtx};
use crate::focus::SideBarView;
use crate::views::View;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Bookmark {
    /// Path relative to the workspace root.
    pub path: PathBuf,
    /// 1-based line number.
    pub line: u32,
    #[serde(default)]
    pub note: String,
}

pub type SharedBookmarks = Rc<RefCell<BookmarkStore>>;

pub struct BookmarkStore {
    root: PathBuf,
    items: Vec<Bookmark>,
}

impl BookmarkStore {
    /// Load bookmarks from `<root>/.scrivo/bookmarks.json`, falling back to empty on any parse
    /// error (§13 — a corrupt file must not crash the app).
    pub fn load(root: &Path) -> Self {
        let items = std::fs::read_to_string(Self::path_for(root))
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<Bookmark>>(&text).ok())
            .unwrap_or_default();
        BookmarkStore {
            root: root.to_path_buf(),
            items,
        }
    }

    pub fn into_shared(self) -> SharedBookmarks {
        Rc::new(RefCell::new(self))
    }

    fn path_for(root: &Path) -> PathBuf {
        root.join(".scrivo").join("bookmarks.json")
    }

    pub fn items(&self) -> &[Bookmark] {
        &self.items
    }

    fn save(&self) {
        let path = Self::path_for(&self.root);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match serde_json::to_string_pretty(&self.items) {
            Ok(text) => {
                if let Err(e) = std::fs::write(&path, text) {
                    tracing::warn!(error = %e, "could not save bookmarks");
                }
            }
            Err(e) => tracing::warn!(error = %e, "could not serialize bookmarks"),
        }
    }

    /// Make `abs` relative to the workspace root (bookmarks store relative paths).
    fn relativize(&self, abs: &Path) -> PathBuf {
        abs.strip_prefix(&self.root).unwrap_or(abs).to_path_buf()
    }

    /// The bookmarked line numbers for a given absolute path (used to restore gutter signs when
    /// a file is (re)opened).
    pub fn lines_for(&self, abs: &Path) -> Vec<u32> {
        let rel = self.relativize(abs);
        self.items
            .iter()
            .filter(|b| b.path == rel)
            .map(|b| b.line)
            .collect()
    }

    /// Toggle a bookmark at `abs:line`. Returns `true` if it was *added*, `false` if removed.
    pub fn toggle(&mut self, abs: &Path, line: u32) -> bool {
        let rel = self.relativize(abs);
        if let Some(pos) = self
            .items
            .iter()
            .position(|b| b.path == rel && b.line == line)
        {
            self.items.remove(pos);
            self.save();
            false
        } else {
            self.items.push(Bookmark {
                path: rel,
                line,
                note: String::new(),
            });
            self.items
                .sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
            self.save();
            true
        }
    }

    fn absolute(&self, b: &Bookmark) -> PathBuf {
        self.root.join(&b.path)
    }
}

pub struct BookmarksView {
    store: SharedBookmarks,
    selected: usize,
}

impl BookmarksView {
    pub fn new(store: SharedBookmarks) -> Self {
        BookmarksView { store, selected: 0 }
    }
}

impl Component for BookmarksView {
    fn update(&mut self, msg: &Msg, ctx: &mut Ctx) -> Cmd {
        if let Msg::Key(key) = msg
            && key.modifiers.is_empty()
        {
            let count = self.store.borrow().items().len();
            match key.code {
                KeyCode::Down | KeyCode::Char('j') if count > 0 => {
                    self.selected = (self.selected + 1).min(count - 1);
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.selected = self.selected.saturating_sub(1);
                }
                KeyCode::Enter => {
                    let store = self.store.borrow();
                    if let Some(b) = store.items().get(self.selected) {
                        let _ = ctx.tx.send(Msg::OpenFileAt {
                            path: store.absolute(b),
                            line: b.line,
                            col: 1,
                        });
                    }
                }
                _ => {}
            }
        }
        Cmd::None
    }

    fn view(&self, area: Rect, buf: &mut Buffer, rc: &RenderCtx) {
        let theme = rc.theme;
        let store = self.store.borrow();
        let items = store.items();
        if items.is_empty() {
            Paragraph::new("No bookmarks\n(toggle with the command palette)")
                .alignment(Alignment::Center)
                .style(Style::default().fg(theme.dim_fg))
                .render(area, buf);
            return;
        }
        let height = area.height as usize;
        let scroll = self.selected.saturating_sub(height.saturating_sub(1));
        for (row, b) in items.iter().enumerate().skip(scroll).take(height) {
            let y = area.y + (row - scroll) as u16;
            let text = format!("🔖 {}:{}", b.path.display(), b.line);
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

impl View for BookmarksView {
    fn title(&self) -> &str {
        "BOOKMARKS"
    }
    fn activity_icon(&self) -> &str {
        "🔖"
    }
    fn kind(&self) -> SideBarView {
        SideBarView::Bookmarks
    }
}
