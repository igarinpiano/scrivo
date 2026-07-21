//! Integrated terminal (`docs/DESIGN.md` §2, §8 "統合ターミナルのみ PTY + vt100", §10 module A).
//!
//! A `TerminalWidget` pairs one [`pty::PtySession`] with a `vt100::Parser`: raw PTY output
//! (arriving as `Msg::PtyOutput`) is fed into the parser on the main task (§3.4), and the parser
//! screen is blitted to a ratatui buffer using `theme::vt100_cell_style`. We render the vt100
//! screen ourselves rather than depend on `tui-term`, whose ratatui-version support lags (see
//! `docs/DECISIONS.md`).

pub mod input;
pub mod manager;
pub mod pty;

use std::path::Path;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

use crate::component::{MsgSender, PaneId};
use crate::theme::{Theme, vt100_cell_style};

const SCROLLBACK: usize = 1000;

pub struct TerminalWidget {
    id: PaneId,
    session: pty::PtySession,
    parser: vt100::Parser,
    cols: u16,
    rows: u16,
    title: String,
}

impl TerminalWidget {
    pub fn new(
        id: PaneId,
        cols: u16,
        rows: u16,
        cwd: &Path,
        tx: &MsgSender,
    ) -> anyhow::Result<Self> {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let session = pty::PtySession::spawn(id, cols, rows, cwd, tx.clone())?;
        let parser = vt100::Parser::new(rows, cols, SCROLLBACK);
        Ok(TerminalWidget {
            id,
            session,
            parser,
            cols,
            rows,
            title: shell_title(),
        })
    }

    pub fn id(&self) -> PaneId {
        self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// Feed raw PTY output bytes into the vt100 parser (from `Msg::PtyOutput`).
    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.process(bytes);
    }

    /// Send encoded key bytes to the shell (§7.3). A write to an already-exited child just
    /// errors and is logged; the terminal is removed from the manager on `Msg::PtyExited`.
    pub fn write_input(&mut self, bytes: &[u8]) {
        // Typing jumps back to the live bottom, like a normal terminal.
        self.parser.screen_mut().set_scrollback(0);
        self.session.write(bytes);
    }

    /// Scroll the vt100 scrollback view: positive `lines` scrolls up into history, negative
    /// scrolls back down toward the live output.
    pub fn scroll(&mut self, lines: isize) {
        let current = self.parser.screen().scrollback() as isize;
        let next = (current + lines).max(0) as usize;
        self.parser.screen_mut().set_scrollback(next);
    }

    /// Match the vt100 grid + PTY to `cols`×`rows` (idempotent when unchanged).
    pub fn resize(&mut self, cols: u16, rows: u16) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        if (cols, rows) == (self.cols, self.rows) {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        self.parser.screen_mut().set_size(rows, cols);
        self.session.resize(cols, rows);
    }

    /// Blit the vt100 screen into `area`. When `focused`, the cursor cell is drawn reverse-video
    /// (the editor uses nvim's own cursor; the terminal has no ratatui frame cursor here).
    pub fn render(&self, area: Rect, buf: &mut Buffer, _theme: &Theme, focused: bool) {
        let screen = self.parser.screen();
        let (rows, cols) = screen.size();
        let max_rows = area.height.min(rows);
        let max_cols = area.width.min(cols);

        for row in 0..max_rows {
            for col in 0..max_cols {
                let Some(cell) = screen.cell(row, col) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    continue; // the wide char at the previous col already covers this column
                }
                let x = area.x + col;
                let y = area.y + row;
                let Some(buf_cell) = buf.cell_mut((x, y)) else {
                    continue;
                };
                let symbol: &str = if cell.has_contents() {
                    cell.contents()
                } else {
                    " "
                };
                buf_cell.set_symbol(symbol);
                buf_cell.set_style(vt100_cell_style(cell));
            }
        }

        if focused && !screen.hide_cursor() {
            let (crow, ccol) = screen.cursor_position();
            if crow < max_rows
                && ccol < max_cols
                && let Some(cur) = buf.cell_mut((area.x + ccol, area.y + crow))
            {
                cur.modifier.insert(Modifier::REVERSED);
            }
        }
    }
}

/// A short human title for the terminal tab, derived from the shell's basename.
fn shell_title() -> String {
    std::env::var("SHELL")
        .ok()
        .and_then(|s| {
            Path::new(&s)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "shell".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::component::Msg;
    use std::time::{Duration, Instant};

    /// §11's PTY check: run a command in a real shell and confirm its output lands on the
    /// vt100 screen. Skips gracefully if no PTY can be allocated (e.g. a sandboxed CI without
    /// a controlling terminal).
    #[tokio::test]
    async fn shell_echo_reaches_vt100_screen() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Msg>();
        let cwd = std::env::temp_dir();
        let mut term = match TerminalWidget::new(1000, 80, 24, &cwd, &tx) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("skipping: could not allocate pty: {e:#}");
                return;
            }
        };

        // Type a command with a unique marker and press Enter.
        term.write_input(b"echo scrivo_pty_marker\r");

        let deadline = Instant::now() + Duration::from_secs(10);
        let mut found = false;
        while Instant::now() < deadline {
            match tokio::time::timeout(Duration::from_millis(500), rx.recv()).await {
                Ok(Some(Msg::PtyOutput { id, bytes })) if id == term.id() => {
                    term.feed(&bytes);
                    if term
                        .parser
                        .screen()
                        .contents()
                        .contains("scrivo_pty_marker")
                    {
                        found = true;
                        break;
                    }
                }
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(_) => {} // timeout tick — keep waiting until the deadline
            }
        }
        assert!(
            found,
            "expected the echoed marker to appear on the vt100 screen"
        );
    }
}
