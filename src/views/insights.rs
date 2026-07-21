//! Project Insights view (`docs/DESIGN.md` §17.4, §10 module M): dirlens-backed Overview /
//! Impact / Entry Points. Hidden/disabled when `dirlens` isn't installed. Data arrives as
//! `Msg::Custom(InsightsData)` from the scan `App` triggers on activation / file change.

use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};

use crate::component::{Cmd, Component, Ctx, Msg, RenderCtx};
use crate::focus::SideBarView;
use crate::tools::dirlens::{Impact, Overview};
use crate::views::View;

/// Payload delivered via `Msg::Custom` when an insights scan completes.
pub struct InsightsData {
    pub overview: Option<Overview>,
    pub impact: Option<Impact>,
}

pub struct InsightsView {
    available: bool,
    overview: Option<Overview>,
    impact: Option<Impact>,
    scanned: bool,
}

impl InsightsView {
    pub fn new(dirlens_available: bool) -> Self {
        InsightsView {
            available: dirlens_available,
            overview: None,
            impact: None,
            scanned: false,
        }
    }
}

impl Component for InsightsView {
    fn update(&mut self, msg: &Msg, _ctx: &mut Ctx) -> Cmd {
        if let Msg::Custom(any) = msg
            && let Some(data) = any.downcast_ref::<InsightsData>()
        {
            self.overview = data.overview.clone();
            self.impact = data.impact.clone();
            self.scanned = true;
        }
        Cmd::None
    }

    fn view(&self, area: Rect, buf: &mut Buffer, rc: &RenderCtx) {
        let theme = rc.theme;
        if !self.available {
            Paragraph::new("dirlens is not installed.\n\nInstall it (cargo install dirlens) to see\nProject Insights.")
                .alignment(Alignment::Center)
                .style(Style::default().fg(theme.dim_fg))
                .render(area, buf);
            return;
        }

        let mut lines: Vec<Line> = Vec::new();
        let heading = |s: &str| {
            Line::from(Span::styled(
                s.to_string(),
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ))
        };
        let kv = |k: &str, v: String| {
            Line::from(vec![
                Span::styled(format!("{k}: "), Style::default().fg(theme.dim_fg)),
                Span::styled(v, Style::default().fg(theme.fg)),
            ])
        };

        if let Some(o) = &self.overview {
            lines.push(heading("OVERVIEW"));
            lines.push(kv("Est. tokens", o.estimated_tokens.to_string()));
            lines.push(kv("TODO items", o.todo_count.to_string()));
            lines.push(kv("Missing tests", o.missing_tests.to_string()));
            lines.push(kv("Entry points", o.entry_points.to_string()));
            if !o.most_depended_on.is_empty() {
                lines.push(Line::from(""));
                lines.push(heading("MOST DEPENDED-ON"));
                for (path, count) in o.most_depended_on.iter().take(6) {
                    lines.push(kv(path, format!("{count} users")));
                }
            }
        } else if self.scanned {
            lines.push(Line::from(Span::styled(
                "Overview unavailable",
                Style::default().fg(theme.dim_fg),
            )));
        } else {
            lines.push(Line::from(Span::styled(
                "Scanning…",
                Style::default().fg(theme.dim_fg),
            )));
        }

        if let Some(im) = &self.impact {
            lines.push(Line::from(""));
            lines.push(heading("IMPACT"));
            lines.push(kv("File", im.focus.clone()));
            lines.push(kv(
                "Depends on",
                format!(
                    "{} direct / {} transitive",
                    im.depends_on_direct, im.depends_on_transitive
                ),
            ));
            lines.push(kv(
                "Depended on by",
                format!(
                    "{} direct / {} transitive",
                    im.depended_by_direct, im.depended_by_transitive
                ),
            ));
            for dep in &im.dependents_sample {
                lines.push(Line::from(Span::styled(
                    format!("  ← {dep}"),
                    Style::default().fg(theme.dim_fg),
                )));
            }
        }

        Paragraph::new(lines).render(area, buf);
    }
}

impl View for InsightsView {
    fn title(&self) -> &str {
        "PROJECT INSIGHTS"
    }
    fn activity_icon(&self) -> &str {
        "◆"
    }
    fn kind(&self) -> SideBarView {
        SideBarView::Insights
    }
}
