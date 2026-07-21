//! Generic tree widget shared by Explorer/Search-results/Outline (modules C, F, and the
//! not-yet-assigned `views/outline.rs` — see `docs/DECISIONS.md` on that gap).

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::{Block, Borders, StatefulWidget, Widget};

use crate::theme::Theme;

/// One node in a tree. Generic over the payload (`T`) each view attaches: a filesystem path
/// for Explorer, a search hit for Search, a symbol for Outline, etc.
#[derive(Debug, Clone)]
pub struct TreeNode<T> {
    pub label: String,
    pub data: T,
    pub children: Vec<TreeNode<T>>,
    pub expanded: bool,
}

impl<T> TreeNode<T> {
    pub fn leaf(label: impl Into<String>, data: T) -> Self {
        TreeNode {
            label: label.into(),
            data,
            children: Vec::new(),
            expanded: false,
        }
    }

    fn count(&self) -> usize {
        1 + self.children.iter().map(TreeNode::count).sum::<usize>()
    }
}

/// Cursor/scroll position, kept separate from node data so a view can rebuild its tree (e.g.
/// after an FS event) without losing where the user was.
#[derive(Debug, Clone, Copy, Default)]
pub struct TreeState {
    pub selected: usize,
    pub scroll_offset: usize,
}

/// Renders a flattened (depth-first, respecting `expanded`) view of a `TreeNode` forest inside
/// a bordered block. The owning view handles key/mouse input that changes `TreeState`/
/// `expanded`; this type only draws.
pub struct Tree<'a, T> {
    pub title: &'a str,
    pub roots: &'a [TreeNode<T>],
    pub theme: &'a Theme,
    pub focused: bool,
}

impl<T> StatefulWidget for Tree<'_, T> {
    type State = TreeState;

    fn render(self, area: Rect, buf: &mut Buffer, _state: &mut Self::State) {
        let count: usize = self.roots.iter().map(TreeNode::count).sum();
        let title = format!("{} ({count})", self.title);
        let block = Block::default()
            .title(title)
            .borders(Borders::ALL)
            .border_style(self.theme.border_style(self.focused));
        // Row flattening/selection highlight/scrolling lands with the first real consumer
        // (module C's `views/explorer.rs`); Phase 0 only proves the block renders.
        block.render(area, buf);
    }
}
