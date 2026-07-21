//! `TerminalManager`: the set of integrated terminals shown under the Panel's TERMINAL tab
//! (`docs/DESIGN.md` §4.1 "複数タブ", §10 module A). Owns creation/destruction/switching and
//! routes PTY output/exit to the right widget by `PaneId`.

use std::path::{Path, PathBuf};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::UnicodeWidthStr;

use crate::component::{MsgSender, PaneId};
use crate::terminal::TerminalWidget;
use crate::theme::Theme;

/// Base for terminal pane ids, kept clear of editor pane ids (which start at 0) so a stray
/// `PaneId` is unambiguous about which subsystem owns it.
const TERMINAL_ID_BASE: PaneId = 1_000;

pub struct TerminalManager {
    terminals: Vec<TerminalWidget>,
    active: usize,
    next_id: PaneId,
    cwd: PathBuf,
    tx: MsgSender,
}

impl TerminalManager {
    pub fn new(cwd: PathBuf, tx: MsgSender) -> Self {
        TerminalManager {
            terminals: Vec::new(),
            active: 0,
            next_id: TERMINAL_ID_BASE,
            cwd,
            tx,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.terminals.is_empty()
    }

    /// Spawn the first terminal if none exist yet (lazy start when the panel is first shown).
    pub fn ensure_started(&mut self, cols: u16, rows: u16) {
        if self.terminals.is_empty() {
            self.spawn(cols, rows);
        }
    }

    /// Create a new terminal and make it active. Errors are logged and surfaced as no terminal
    /// being added (the panel just stays as-is) rather than crashing the app.
    pub fn spawn(&mut self, cols: u16, rows: u16) {
        let id = self.next_id;
        self.next_id += 1;
        match TerminalWidget::new(id, cols, rows, &self.cwd, &self.tx) {
            Ok(term) => {
                self.terminals.push(term);
                self.active = self.terminals.len() - 1;
            }
            Err(e) => tracing::error!(error = %format!("{e:#}"), "failed to spawn terminal"),
        }
    }

    pub fn active_mut(&mut self) -> Option<&mut TerminalWidget> {
        self.terminals.get_mut(self.active)
    }

    /// Switch focus to the next terminal, wrapping around. No-op with 0 or 1 terminals.
    pub fn focus_next(&mut self) {
        if self.terminals.len() > 1 {
            self.active = (self.active + 1) % self.terminals.len();
        }
    }

    /// Switch focus to the previous terminal, wrapping around. No-op with 0 or 1 terminals.
    pub fn focus_previous(&mut self) {
        if self.terminals.len() > 1 {
            self.active = (self.active + self.terminals.len() - 1) % self.terminals.len();
        }
    }

    fn find_mut(&mut self, id: PaneId) -> Option<&mut TerminalWidget> {
        self.terminals.iter_mut().find(|t| t.id() == id)
    }

    /// Route PTY output to its terminal.
    pub fn feed(&mut self, id: PaneId, bytes: &[u8]) {
        if let Some(term) = self.find_mut(id) {
            term.feed(bytes);
        }
    }

    /// Handle a child exit: mark it dead and drop it, keeping `active` in range.
    pub fn handle_exit(&mut self, id: PaneId) {
        if let Some(pos) = self.terminals.iter().position(|t| t.id() == id) {
            self.terminals.remove(pos);
            if pos < self.active {
                self.active = self.active.saturating_sub(1);
            } else if self.active >= self.terminals.len() {
                self.active = self.terminals.len().saturating_sub(1);
            }
        }
    }

    /// Forward encoded key bytes to the active terminal.
    pub fn write_input(&mut self, bytes: &[u8]) {
        if let Some(term) = self.active_mut() {
            term.write_input(bytes);
        }
    }

    /// Resize the active terminal to the visible content size.
    pub fn resize_active(&mut self, cols: u16, rows: u16) {
        if let Some(term) = self.active_mut() {
            term.resize(cols, rows);
        }
    }

    /// Scroll the active terminal's scrollback (mouse wheel over the panel).
    pub fn scroll_active(&mut self, lines: isize) {
        if let Some(term) = self.active_mut() {
            term.scroll(lines);
        }
    }

    /// Draw the active terminal into `area`. When more than one terminal exists, the top row is
    /// a compact tab strip; otherwise the whole `area` is the terminal.
    pub fn render(&self, area: Rect, buf: &mut Buffer, theme: &Theme, focused: bool) {
        if self.terminals.is_empty() || area.height == 0 {
            return;
        }
        let term_area = if self.terminals.len() > 1 {
            self.render_tab_strip(area, buf, theme);
            Rect {
                y: area.y + 1,
                height: area.height - 1,
                ..area
            }
        } else {
            area
        };
        if let Some(term) = self.terminals.get(self.active) {
            term.render(term_area, buf, theme, focused);
        }
    }

    fn render_tab_strip(&self, area: Rect, buf: &mut Buffer, theme: &Theme) {
        let mut x = area.x;
        for (i, term) in self.terminals.iter().enumerate() {
            let label = format!(" {}: {} ", i + 1, term.title());
            let style = if i == self.active {
                Style::default()
                    .fg(theme.fg)
                    .bg(theme.selection_bg)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.dim_fg).bg(theme.bg)
            };
            buf.set_stringn(
                x,
                area.y,
                &label,
                area.width.saturating_sub(x - area.x) as usize,
                style,
            );
            x += label.width() as u16;
            if x >= area.x + area.width {
                break;
            }
        }
    }
}

/// Helper so callers can build a manager rooted at a workspace path.
impl TerminalManager {
    pub fn rooted_at(cwd: &Path, tx: MsgSender) -> Self {
        Self::new(cwd.to_path_buf(), tx)
    }
}
