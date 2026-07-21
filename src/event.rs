//! Unify every event source into the single `Msg` stream the main loop drains
//! (`docs/DESIGN.md` §3.1, §3.4, §7.2).
//!
//! Crossterm input and the redraw-coalescing tick are the only sources Phase 0 has. Later
//! modules (PTY output/exit, Neovim RPC notifications, FS watch, git/rg job results) don't need
//! a new arm here — per §3.4 they just hold a clone of the same `MsgSender` and push `Msg`
//! values onto it from their own tokio task, so `next()` picks them up for free via `rx`.

use std::time::Duration;

use crossterm::event::{self, Event as CtEvent};
use tokio::sync::mpsc;
use tokio::time::{Interval, MissedTickBehavior, interval};

use crate::component::{Msg, MsgSender};

/// ~60fps redraw-coalescing tick (§3.2: "PTY 出力は高頻度になり得るため ~16ms でコアレスする").
pub const TICK_PERIOD: Duration = Duration::from_millis(16);

pub fn tick_interval() -> Interval {
    let mut iv = interval(TICK_PERIOD);
    // A missed tick (e.g. the app was blocked drawing a big frame) should not cause a burst of
    // catch-up ticks; redraw coalescing only cares that *a* tick eventually arrives.
    iv.set_missed_tick_behavior(MissedTickBehavior::Delay);
    iv
}

/// Read crossterm input on a dedicated OS thread — `crossterm::event::read()` blocks the
/// calling thread, so it cannot run directly on a tokio task — and forward each event onto the
/// shared `Msg` channel, the same sink every other IO task uses (§3.4). Returns once the
/// receiving end is dropped (app shutting down) or the terminal file descriptor errors out.
pub fn spawn_input_reader(tx: MsgSender) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        loop {
            let sent = match event::read() {
                Ok(CtEvent::Key(key)) => tx.send(Msg::Key(key)).is_ok(),
                Ok(CtEvent::Mouse(mouse)) => tx.send(Msg::Mouse(mouse)).is_ok(),
                Ok(CtEvent::Resize(cols, rows)) => tx.send(Msg::Resize(cols, rows)).is_ok(),
                // FocusGained/FocusLost/Paste: not consumed yet: keep the reader alive.
                Ok(_) => true,
                Err(_) => false,
            };
            if !sent {
                return;
            }
        }
    })
}

/// Wait for the next `Msg`, whichever arrives first: an async job result / forwarded input
/// event on `rx`, or the coalescing tick. Returns `None` once `rx` is closed (every sender
/// dropped), which the main loop treats as "time to shut down".
pub async fn next(rx: &mut mpsc::UnboundedReceiver<Msg>, tick: &mut Interval) -> Option<Msg> {
    tokio::select! {
        msg = rx.recv() => msg,
        _ = tick.tick() => Some(Msg::Tick),
    }
}
