//! A stand-in `View` used for Side Bar slots whose real module hasn't shipped yet, so the
//! workbench chrome (module G) can be built and run before every view exists. Each real view
//! module replaces its placeholder as it lands.

use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::Style;
use ratatui::widgets::{Paragraph, Widget};

use crate::component::{Cmd, Component, Ctx, Msg, RenderCtx};
use crate::focus::SideBarView;

pub struct PlaceholderView {
    kind: SideBarView,
    title: String,
    // Returned by `activity_icon()` (part of the View contract), not read while the Activity
    // Bar sources its own glyphs.
    #[allow(dead_code)]
    icon: String,
}

impl PlaceholderView {
    pub fn new(kind: SideBarView, title: &str, icon: &str) -> Self {
        PlaceholderView {
            kind,
            title: title.to_string(),
            icon: icon.to_string(),
        }
    }
}

impl Component for PlaceholderView {
    fn update(&mut self, _msg: &Msg, _ctx: &mut Ctx) -> Cmd {
        Cmd::None
    }

    /// Content only — the Side Bar container draws the titled frame (`side_bar.rs`).
    fn view(&self, area: Rect, buf: &mut Buffer, rc: &RenderCtx) {
        let msg = Paragraph::new("(not yet implemented)")
            .alignment(Alignment::Center)
            .style(Style::default().fg(rc.theme.dim_fg));
        msg.render(area, buf);
    }
}

impl super::View for PlaceholderView {
    fn title(&self) -> &str {
        &self.title
    }
    fn activity_icon(&self) -> &str {
        &self.icon
    }
    fn kind(&self) -> SideBarView {
        self.kind
    }
}
