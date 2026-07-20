//! `PtySession`: one child shell running under a pseudo-terminal (`docs/DESIGN.md` §2, §10
//! module A). Per §3.4 the vt100 parser lives on the main task; this type only spawns the
//! child, forwards raw output bytes as `Msg::PtyOutput`, reports exit as `Msg::PtyExited`, and
//! accepts writes/resizes.

use std::io::{Read, Write};
use std::path::Path;

use anyhow::Context;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

use crate::component::{Msg, MsgSender, PaneId};

pub struct PtySession {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    cols: u16,
    rows: u16,
}

impl PtySession {
    /// Spawn a login shell under a new PTY sized `cols`×`rows`, rooted at `cwd`. Output bytes
    /// arrive as `Msg::PtyOutput { id, .. }`; the child's exit arrives as `Msg::PtyExited`.
    pub fn spawn(
        id: PaneId,
        cols: u16,
        rows: u16,
        cwd: &Path,
        tx: MsgSender,
    ) -> anyhow::Result<Self> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: rows.max(1),
                cols: cols.max(1),
                pixel_width: 0,
                pixel_height: 0,
            })
            .context("opening pty")?;

        let mut cmd = CommandBuilder::new(default_shell());
        cmd.cwd(cwd);
        // Advertise a capable terminal so shells/programs emit the escapes vt100 understands.
        cmd.env("TERM", "xterm-256color");

        let mut child = pair
            .slave
            .spawn_command(cmd)
            .context("spawning shell in pty")?;
        // Close our handle to the slave so the master read side sees EOF when the child exits.
        drop(pair.slave);

        let killer = child.clone_killer();
        let reader = pair
            .master
            .try_clone_reader()
            .context("cloning pty reader")?;
        let writer = pair.master.take_writer().context("taking pty writer")?;

        // Output reader thread (blocking read → forward raw bytes).
        let tx_out = tx.clone();
        std::thread::spawn(move || read_loop(id, reader, tx_out));

        // Wait thread: report the real exit code once the child terminates.
        std::thread::spawn(move || {
            let status = child.wait().map(|s| s.exit_code() as i32).unwrap_or(-1);
            let _ = tx.send(Msg::PtyExited { id, status });
        });

        Ok(PtySession {
            master: pair.master,
            writer,
            killer,
            cols,
            rows,
        })
    }

    /// Write raw bytes to the shell's stdin (encoded key input, §7.3).
    pub fn write(&mut self, bytes: &[u8]) {
        if let Err(e) = self.writer.write_all(bytes) {
            tracing::warn!(error = %e, "pty write failed");
        }
        let _ = self.writer.flush();
    }

    /// Resize the PTY (§3.2 resize propagation). No-op if the size is unchanged.
    pub fn resize(&mut self, cols: u16, rows: u16) {
        if (cols, rows) == (self.cols, self.rows) {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        if let Err(e) = self.master.resize(PtySize {
            rows: rows.max(1),
            cols: cols.max(1),
            pixel_width: 0,
            pixel_height: 0,
        }) {
            tracing::warn!(error = %e, "pty resize failed");
        }
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        // Kill the child so no orphaned shell survives the pane (§13 "ソケット/named pipe の後始末").
        let _ = self.killer.kill();
    }
}

fn read_loop(id: PaneId, mut reader: Box<dyn Read + Send>, tx: MsgSender) {
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break, // EOF: child closed the pty; the wait thread reports exit.
            Ok(n) => {
                if tx
                    .send(Msg::PtyOutput {
                        id,
                        bytes: buf[..n].to_vec(),
                    })
                    .is_err()
                {
                    break; // main loop gone
                }
            }
            Err(e) => {
                tracing::debug!(error = %e, "pty read ended");
                break;
            }
        }
    }
}

/// The user's login shell (`$SHELL`), falling back to bash then sh.
fn default_shell() -> String {
    if let Ok(shell) = std::env::var("SHELL")
        && !shell.is_empty()
    {
        return shell;
    }
    for candidate in ["/bin/bash", "/bin/sh"] {
        if Path::new(candidate).exists() {
            return candidate.to_string();
        }
    }
    "/bin/sh".to_string()
}
