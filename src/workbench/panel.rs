//! Bottom Panel container: the tabbed TERMINAL / OUTPUT / PROBLEMS strip (`docs/DESIGN.md`
//! §4.1, §4.2). The TERMINAL tab hosts the integrated terminals (module A); OUTPUT/PROBLEMS are
//! placeholders until their producers exist.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, Borders, Widget};
use unicode_width::UnicodeWidthStr;

use crate::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelTab {
    Terminal,
    Output,
    Problems,
    /// Commit Graph shown in the panel (right of PROBLEMS).
    CommitGraph,
}

impl PanelTab {
    const ALL: [PanelTab; 4] = [
        PanelTab::Terminal,
        PanelTab::Output,
        PanelTab::Problems,
        PanelTab::CommitGraph,
    ];
    fn label(self) -> &'static str {
        match self {
            PanelTab::Terminal => "TERMINAL",
            PanelTab::Output => "OUTPUT",
            PanelTab::Problems => "PROBLEMS",
            PanelTab::CommitGraph => "COMMIT GRAPH",
        }
    }
}

pub struct Panel {
    active: PanelTab,
}

impl Default for Panel {
    fn default() -> Self {
        Panel {
            active: PanelTab::Terminal,
        }
    }
}

impl Panel {
    #[allow(dead_code)] // read by module A when it hosts terminals under the TERMINAL tab
    pub fn active(&self) -> PanelTab {
        self.active
    }

    pub fn set_active(&mut self, tab: PanelTab) {
        self.active = tab;
    }

    /// The rect the active tab's content frame occupies (below the tab strip). Returns `None`
    /// if the panel is too short for content.
    pub fn content_area(area: Rect) -> Option<Rect> {
        if area.height <= 1 {
            return None;
        }
        Some(Rect {
            x: area.x,
            y: area.y + 1,
            width: area.width,
            height: area.height - 1,
        })
    }

    /// The rect *inside* the content frame's border, where the terminal (module A) draws.
    pub fn content_inner(area: Rect) -> Option<Rect> {
        let content = Self::content_area(area)?;
        let inner = Block::default().borders(Borders::ALL).inner(content);
        if inner.width == 0 || inner.height == 0 {
            None
        } else {
            Some(inner)
        }
    }

    /// Hit-test a click on the tab strip (row `area.y`) to a tab.
    pub fn tab_at(area: Rect, x: u16, y: u16) -> Option<PanelTab> {
        if y != area.y {
            return None;
        }
        let mut cursor = area.x + 1;
        for tab in PanelTab::ALL {
            let w = tab.label().width() as u16 + 2;
            if x >= cursor && x < cursor + w {
                return Some(tab);
            }
            cursor += w;
        }
        None
    }

    /// Draw the tab strip and the (placeholder) content frame. Module A replaces the content
    /// body for the TERMINAL tab with a live `TerminalWidget`.
    pub fn render(&self, area: Rect, buf: &mut Buffer, theme: &Theme, focused: bool) {
        buf.set_style(area, Style::default().bg(theme.bg));
        // Tab strip.
        let mut x = area.x + 1;
        for tab in PanelTab::ALL {
            let label = format!(" {} ", tab.label());
            let style = if tab == self.active {
                Style::default()
                    .fg(theme.fg)
                    .bg(theme.bg)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
            } else {
                Style::default().fg(theme.dim_fg).bg(theme.bg)
            };
            buf.set_string(x, area.y, &label, style);
            x += label.width() as u16;
        }

        if let Some(content) = Self::content_area(area) {
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(theme.border_style(focused));
            block.render(content, buf);
        }
    }
}
