//! Explorer view (`docs/DESIGN.md` §5, §10 module C): a `.gitignore`-aware file tree with lazy
//! directory expansion. Enter opens a file (emits `Msg::OpenFile`) or toggles a directory;
//! arrows/`j`/`k` navigate. Refreshes on `Msg::FsChanged`.

use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ignore::WalkBuilder;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use crate::component::{Cmd, Component, Ctx, Msg, RenderCtx};
use crate::focus::SideBarView;
use crate::views::View;

struct FileNode {
    name: String,
    path: PathBuf,
    is_dir: bool,
    expanded: bool,
    /// `None` = children not loaded yet (lazy).
    children: Option<Vec<FileNode>>,
}

impl FileNode {
    fn dir(path: PathBuf, name: String) -> Self {
        FileNode {
            name,
            path,
            is_dir: true,
            expanded: false,
            children: None,
        }
    }
    fn file(path: PathBuf, name: String) -> Self {
        FileNode {
            name,
            path,
            is_dir: false,
            expanded: false,
            children: None,
        }
    }
}

pub struct Explorer {
    root: PathBuf,
    nodes: Vec<FileNode>,
    /// Cursor index into the flattened visible rows.
    selected: usize,
    scroll: std::cell::Cell<usize>,
}

impl Explorer {
    pub fn new(root: &Path) -> Self {
        let mut explorer = Explorer {
            root: root.to_path_buf(),
            nodes: Vec::new(),
            selected: 0,
            scroll: std::cell::Cell::new(0),
        };
        explorer.nodes = read_children(&explorer.root);
        explorer
    }

    /// Flatten the expanded tree into `(depth, &FileNode)` rows, depth-first.
    fn visible_rows(&self) -> Vec<(usize, &FileNode)> {
        let mut out = Vec::new();
        fn walk<'a>(nodes: &'a [FileNode], depth: usize, out: &mut Vec<(usize, &'a FileNode)>) {
            for node in nodes {
                out.push((depth, node));
                if node.is_dir
                    && node.expanded
                    && let Some(children) = &node.children
                {
                    walk(children, depth + 1, out);
                }
            }
        }
        walk(&self.nodes, 0, &mut out);
        out
    }

    fn visible_count(&self) -> usize {
        self.visible_rows().len()
    }

    /// The path at the selected row, plus whether it's a directory.
    fn selected_entry(&self) -> Option<(PathBuf, bool)> {
        self.visible_rows()
            .get(self.selected)
            .map(|(_, n)| (n.path.clone(), n.is_dir))
    }

    /// Toggle expansion of the directory at `path`, loading children on first expand.
    fn toggle_dir(&mut self, path: &Path) {
        Self::toggle_in(&mut self.nodes, path);
    }

    fn toggle_in(nodes: &mut [FileNode], path: &Path) -> bool {
        for node in nodes.iter_mut() {
            if node.path == path {
                if node.is_dir {
                    if node.children.is_none() {
                        node.children = Some(read_children(&node.path));
                    }
                    node.expanded = !node.expanded;
                }
                return true;
            }
            if node.is_dir
                && node.expanded
                && let Some(children) = node.children.as_mut()
                && Self::toggle_in(children, path)
            {
                return true;
            }
        }
        false
    }

    /// Rebuild the tree from disk (on `Msg::FsChanged`), preserving which directories were
    /// expanded and roughly where the cursor was.
    fn refresh(&mut self) {
        let expanded = self.collect_expanded();
        self.nodes = read_children(&self.root);
        for path in &expanded {
            Self::reexpand(&mut self.nodes, path);
        }
        let count = self.visible_count();
        if count == 0 {
            self.selected = 0;
        } else if self.selected >= count {
            self.selected = count - 1;
        }
    }

    fn collect_expanded(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        fn walk(nodes: &[FileNode], out: &mut Vec<PathBuf>) {
            for node in nodes {
                if node.is_dir && node.expanded {
                    out.push(node.path.clone());
                    if let Some(children) = &node.children {
                        walk(children, out);
                    }
                }
            }
        }
        walk(&self.nodes, &mut out);
        out
    }

    fn reexpand(nodes: &mut [FileNode], path: &Path) {
        for node in nodes.iter_mut() {
            if node.path == path && node.is_dir {
                if node.children.is_none() {
                    node.children = Some(read_children(&node.path));
                }
                node.expanded = true;
                return;
            }
            if node.is_dir
                && let Some(children) = node.children.as_mut()
            {
                reexpand_helper(children, path);
            }
        }
        fn reexpand_helper(nodes: &mut [FileNode], path: &Path) {
            Explorer::reexpand(nodes, path);
        }
    }

    fn move_cursor(&mut self, delta: isize) {
        let count = self.visible_count();
        if count == 0 {
            return;
        }
        let new = (self.selected as isize + delta).clamp(0, count as isize - 1);
        self.selected = new as usize;
    }

    /// Enter/open on the selected row: toggle a dir, or emit `OpenFile` for a file.
    fn activate(&mut self, ctx: &Ctx) {
        if let Some((path, is_dir)) = self.selected_entry() {
            if is_dir {
                self.toggle_dir(&path);
            } else {
                let _ = ctx.tx.send(Msg::OpenFile(path));
            }
        }
    }

    fn handle_key(&mut self, key: &KeyEvent, ctx: &Ctx) {
        match key.code {
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(-1),
            KeyCode::Enter | KeyCode::Char('l') => self.activate(ctx),
            KeyCode::Char('o') => self.activate(ctx),
            KeyCode::Right => {
                if let Some((path, true)) = self.selected_entry() {
                    // Expand (only) on Right.
                    if !self.is_expanded(&path) {
                        self.toggle_dir(&path);
                    }
                }
            }
            KeyCode::Left | KeyCode::Char('h') => {
                if let Some((path, true)) = self.selected_entry()
                    && self.is_expanded(&path)
                {
                    self.toggle_dir(&path);
                }
            }
            KeyCode::Home if key.modifiers.is_empty() => self.selected = 0,
            KeyCode::End if key.modifiers.is_empty() => {
                self.selected = self.visible_count().saturating_sub(1)
            }
            _ => {}
        }
    }

    fn is_expanded(&self, path: &Path) -> bool {
        self.visible_rows()
            .iter()
            .any(|(_, n)| n.path == path && n.expanded)
    }
}

impl Component for Explorer {
    fn update(&mut self, msg: &Msg, ctx: &mut Ctx) -> Cmd {
        match msg {
            Msg::Key(key) if key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT => {
                self.handle_key(key, ctx);
            }
            Msg::FsChanged(_) => self.refresh(),
            _ => {}
        }
        Cmd::None
    }

    fn view(&self, area: Rect, buf: &mut Buffer, rc: &RenderCtx) {
        let theme = rc.theme;
        let rows = self.visible_rows();
        let height = area.height as usize;

        // Keep the selection in view.
        let scroll = if self.selected < self.scroll.get() {
            self.selected
        } else if self.selected >= self.scroll.get() + height {
            self.selected + 1 - height
        } else {
            self.scroll.get()
        };
        self.scroll.set(scroll);

        for (i, (depth, node)) in rows.iter().enumerate().skip(scroll).take(height) {
            let y = area.y + (i - scroll) as u16;
            let indent = "  ".repeat(*depth);
            let glyph = if node.is_dir {
                if node.expanded { "▾ " } else { "▸ " }
            } else {
                "  "
            };
            let text = format!("{indent}{glyph}{}", node.name);
            let selected = i == self.selected;
            let mut style = Style::default().fg(if node.is_dir { theme.accent } else { theme.fg });
            if selected {
                style = style.bg(theme.selection_bg).add_modifier(Modifier::BOLD);
            }
            buf.set_stringn(area.x, y, &text, area.width as usize, style);
        }
    }
}

impl View for Explorer {
    fn title(&self) -> &str {
        "EXPLORER"
    }
    fn activity_icon(&self) -> &str {
        "🗀"
    }
    fn kind(&self) -> SideBarView {
        SideBarView::Explorer
    }
}

/// List a directory's immediate children, `.gitignore`-aware (via `ignore`), directories first
/// then files, case-insensitive by name.
fn read_children(dir: &Path) -> Vec<FileNode> {
    let mut nodes = Vec::new();
    let walker = WalkBuilder::new(dir)
        .max_depth(Some(1))
        .hidden(false) // show dotfiles (VSCode does); .git is still filtered by git_ignore/below
        .git_ignore(true)
        .git_global(false)
        .parents(false)
        .build();
    for entry in walker.flatten() {
        let path = entry.path();
        if path == dir {
            continue; // the walk yields the root itself first
        }
        let name = match path.file_name() {
            Some(n) => n.to_string_lossy().into_owned(),
            None => continue,
        };
        if name == ".git" {
            continue;
        }
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        nodes.push(if is_dir {
            FileNode::dir(path.to_path_buf(), name)
        } else {
            FileNode::file(path.to_path_buf(), name)
        });
    }
    nodes.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    nodes
}
