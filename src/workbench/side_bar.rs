//! Side Bar container: holds one `View` per `SideBarView` slot and renders/updates the active
//! one (`docs/DESIGN.md` §4.2, §6.3). Real view modules register themselves; unregistered slots
//! fall back to a `PlaceholderView` so the workbench runs before every view exists.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::{Block, Borders, Widget};

use crate::component::{Cmd, Ctx, Msg, RenderCtx};
use crate::focus::SideBarView;
use crate::views::View;
use crate::views::placeholder::PlaceholderView;

pub struct SideBar {
    views: Vec<Box<dyn View>>,
    active: SideBarView,
}

impl SideBar {
    /// Build a Side Bar whose every slot is a placeholder. Real modules swap theirs in via
    /// [`SideBar::register`] during app construction (Phase 2 wiring).
    pub fn with_placeholders() -> Self {
        let views: Vec<Box<dyn View>> = vec![
            Box::new(PlaceholderView::new(SideBarView::Explorer, "EXPLORER", "🗀")),
            Box::new(PlaceholderView::new(SideBarView::Search, "SEARCH", "🔍")),
            Box::new(PlaceholderView::new(
                SideBarView::Scm,
                "SOURCE CONTROL",
                "⑂",
            )),
            Box::new(PlaceholderView::new(SideBarView::Outline, "OUTLINE", "≡")),
            Box::new(PlaceholderView::new(
                SideBarView::GitTools,
                "GIT TOOLS",
                "⎇",
            )),
            Box::new(PlaceholderView::new(
                SideBarView::Graph,
                "COMMIT GRAPH",
                "⎇",
            )),
            Box::new(PlaceholderView::new(SideBarView::Todo, "TODO", "☑")),
            Box::new(PlaceholderView::new(
                SideBarView::Bookmarks,
                "BOOKMARKS",
                "🔖",
            )),
            Box::new(PlaceholderView::new(
                SideBarView::Insights,
                "PROJECT INSIGHTS",
                "◆",
            )),
        ];
        SideBar {
            views,
            active: SideBarView::Explorer,
        }
    }

    /// Replace the view occupying `view.kind()`'s slot with a real implementation. Adds it if
    /// the slot somehow wasn't pre-populated.
    pub fn register(&mut self, view: Box<dyn View>) {
        let kind = view.kind();
        if let Some(slot) = self.views.iter_mut().find(|v| v.kind() == kind) {
            *slot = view;
        } else {
            self.views.push(view);
        }
    }

    pub fn active(&self) -> SideBarView {
        self.active
    }

    pub fn set_active(&mut self, view: SideBarView) {
        self.active = view;
    }

    fn active_view(&self) -> Option<&dyn View> {
        self.views
            .iter()
            .find(|v| v.kind() == self.active)
            .map(|b| b.as_ref())
    }

    fn active_view_mut(&mut self) -> Option<&mut Box<dyn View>> {
        self.views.iter_mut().find(|v| v.kind() == self.active)
    }

    /// Heading of the active view, for the Side Bar frame title.
    fn active_title(&self) -> String {
        self.active_view()
            .map(|v| v.title().to_string())
            .unwrap_or_default()
    }

    /// Forward a message to the active view only. Background views don't process input (they're
    /// not visible); their data refreshes when re-activated or via their own async jobs.
    pub fn update_active(&mut self, msg: &Msg, ctx: &mut Ctx) -> Cmd {
        match self.active_view_mut() {
            Some(view) => view.update(msg, ctx),
            None => Cmd::None,
        }
    }

    /// Forward a message to a specific view's slot regardless of which view is currently active,
    /// so an async result (e.g. search results) still lands in its owning view's state even when
    /// that view isn't on screen right now — otherwise it would be silently dropped by whichever
    /// unrelated view *is* active, and lost for good once its results arrive.
    pub fn update_view(&mut self, kind: SideBarView, msg: &Msg, ctx: &mut Ctx) -> Cmd {
        match self.views.iter_mut().find(|v| v.kind() == kind) {
            Some(view) => view.update(msg, ctx),
            None => Cmd::None,
        }
    }

    /// Draw the titled Side Bar frame (its border reflects focus) and render the active view
    /// inside it — so views draw *content only*, never their own outer frame.
    pub fn render(&self, area: Rect, buf: &mut Buffer, rc: &RenderCtx) {
        let block = Block::default()
            .title(self.active_title())
            .borders(Borders::ALL)
            .border_style(rc.theme.border_style(rc.focused));
        let inner = block.inner(area);
        block.render(area, buf);
        if let Some(view) = self.active_view() {
            view.view(inner, buf, rc);
        }
    }
}
