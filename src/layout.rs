//! Workbench rect math and the editor/terminal split tree (`docs/DESIGN.md` §4.3).

use ratatui::layout::{Constraint, Direction, Layout, Rect};

/// Left edge of the workbench (`docs/DESIGN.md` §4.2 table).
pub const ACTIVITY_BAR_WIDTH: u16 = 4;
pub const MIN_SIDE_BAR_WIDTH: u16 = 15;
pub const MIN_EDITOR_WIDTH: u16 = 20;
pub const MIN_PANEL_HEIGHT: u16 = 3;
pub const MIN_EDITOR_HEIGHT: u16 = 5;

/// The variable boundaries the workbench owns (§4.3): Side Bar width, Panel height, and
/// whether each optional region is currently shown. `App` holds one of these and mutates it in
/// response to mouse drags / `Ctrl+B` / `Ctrl+J` (wired in Phase 1/2).
#[derive(Debug, Clone, Copy)]
pub struct WorkbenchLayoutOpts {
    pub side_bar_width: u16,
    pub side_bar_visible: bool,
    pub panel_height: u16,
    pub panel_visible: bool,
    pub menu_bar_visible: bool,
}

impl Default for WorkbenchLayoutOpts {
    fn default() -> Self {
        WorkbenchLayoutOpts {
            side_bar_width: 30,
            side_bar_visible: true,
            panel_height: 12,
            panel_visible: true,
            menu_bar_visible: true,
        }
    }
}

impl WorkbenchLayoutOpts {
    /// Clamp `side_bar_width` so the editor area never gets crushed below
    /// `MIN_EDITOR_WIDTH` (§4.3 "最小/最大をクランプ").
    pub fn clamp_side_bar_width(&mut self, total_width: u16) {
        let max = total_width
            .saturating_sub(ACTIVITY_BAR_WIDTH + MIN_EDITOR_WIDTH)
            .max(MIN_SIDE_BAR_WIDTH);
        self.side_bar_width = self.side_bar_width.clamp(MIN_SIDE_BAR_WIDTH, max);
    }

    /// Clamp `panel_height` so the editor area above it keeps at least
    /// `MIN_EDITOR_HEIGHT` rows.
    pub fn clamp_panel_height(&mut self, total_height: u16) {
        let reserved = 2 /* menu bar + status bar */ + MIN_EDITOR_HEIGHT;
        let max = total_height.saturating_sub(reserved).max(MIN_PANEL_HEIGHT);
        self.panel_height = self.panel_height.clamp(MIN_PANEL_HEIGHT, max);
    }
}

/// Computed rects for every top-level workbench region (§4.1/§4.2). `side_bar`/`panel` are
/// `None` when toggled off — callers must not draw them in that case.
#[derive(Debug, Clone, Copy)]
pub struct WorkbenchRects {
    pub menu_bar: Option<Rect>,
    pub activity_bar: Rect,
    pub side_bar: Option<Rect>,
    pub editor_area: Rect,
    pub panel: Option<Rect>,
    pub status_bar: Rect,
}

/// Lay out the whole workbench inside `area` (typically the full terminal), nesting
/// `ratatui::layout::Layout` splits as described in §4.3: top = Menu/middle/Status (vertical),
/// middle = Activity/SideBar/EditorArea (horizontal), EditorArea = groups/Panel (vertical).
pub fn compute_workbench_rects(area: Rect, opts: &WorkbenchLayoutOpts) -> WorkbenchRects {
    let mut top_constraints = Vec::new();
    if opts.menu_bar_visible {
        top_constraints.push(Constraint::Length(1)); // menu bar
    }
    top_constraints.push(Constraint::Min(0)); // middle
    top_constraints.push(Constraint::Length(1)); // status bar

    let top = Layout::default()
        .direction(Direction::Vertical)
        .constraints(top_constraints)
        .split(area);

    let (menu_bar, middle, status_bar) = if opts.menu_bar_visible {
        (Some(top[0]), top[1], top[2])
    } else {
        (None, top[0], top[1])
    };

    let mut mid_constraints = vec![Constraint::Length(ACTIVITY_BAR_WIDTH)];
    if opts.side_bar_visible {
        mid_constraints.push(Constraint::Length(opts.side_bar_width));
    }
    mid_constraints.push(Constraint::Min(0));

    let mid = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(mid_constraints)
        .split(middle);

    let (activity_bar, side_bar, editor_and_panel) = if opts.side_bar_visible {
        (mid[0], Some(mid[1]), mid[2])
    } else {
        (mid[0], None, mid[1])
    };

    let (editor_area, panel) = if opts.panel_visible {
        let ep = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(0), Constraint::Length(opts.panel_height)])
            .split(editor_and_panel);
        (ep[0], Some(ep[1]))
    } else {
        (editor_and_panel, None)
    };

    WorkbenchRects {
        menu_bar,
        activity_bar,
        side_bar,
        editor_area,
        panel,
        status_bar,
    }
}

/// A binary tree of editor/terminal panes (§4.3): each `Leaf` is one pane (an `EditorGroup` or
/// a `TerminalPane`, defined by modules H/A respectively); splits carry the fraction of their
/// rect the *first* child receives.
///
/// Naming: `HSplit` arranges children side by side (left | right, divided by a vertical line —
/// matches `ratatui::layout::Direction::Horizontal`); `VSplit` stacks children top / bottom
/// (matches `Direction::Vertical`). `docs/DESIGN.md` §4.3 names these without pinning the axis
/// down explicitly; this is the resolution (recorded in `docs/DECISIONS.md`).
///
/// Unused until module H (`workbench/editor_group.rs`) builds a real tree out of it — Phase 0's
/// placeholder view draws the editor area as a single block, not a populated split tree.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum SplitNode<T> {
    Leaf(T),
    HSplit(Box<SplitNode<T>>, Box<SplitNode<T>>, f32),
    VSplit(Box<SplitNode<T>>, Box<SplitNode<T>>, f32),
}

#[allow(dead_code)]
impl<T> SplitNode<T> {
    pub fn leaf(value: T) -> Self {
        SplitNode::Leaf(value)
    }

    /// Flatten the tree into concrete rects for each leaf, given the overall area available to
    /// the tree (typically `WorkbenchRects::editor_area`).
    pub fn layout(&self, area: Rect) -> Vec<(Rect, &T)> {
        let mut out = Vec::new();
        self.layout_into(area, &mut out);
        out
    }

    fn layout_into<'a>(&'a self, area: Rect, out: &mut Vec<(Rect, &'a T)>) {
        match self {
            SplitNode::Leaf(value) => out.push((area, value)),
            SplitNode::HSplit(a, b, ratio) => {
                let ratio = ratio.clamp(0.0, 1.0);
                let left_w = ((area.width as f32) * ratio).round() as u16;
                let left = Rect {
                    width: left_w,
                    ..area
                };
                let right = Rect {
                    x: area.x + left_w,
                    width: area.width.saturating_sub(left_w),
                    ..area
                };
                a.layout_into(left, out);
                b.layout_into(right, out);
            }
            SplitNode::VSplit(a, b, ratio) => {
                let ratio = ratio.clamp(0.0, 1.0);
                let top_h = ((area.height as f32) * ratio).round() as u16;
                let top = Rect {
                    height: top_h,
                    ..area
                };
                let bottom = Rect {
                    y: area.y + top_h,
                    height: area.height.saturating_sub(top_h),
                    ..area
                };
                a.layout_into(top, out);
                b.layout_into(bottom, out);
            }
        }
    }
}
