//! Filesystem watching (`docs/DESIGN.md` §5, §10 module C): watch the workspace root and turn
//! change events into `Msg::FsChanged` so the Explorer can refresh.

use std::path::Path;

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::component::{Msg, MsgSender};

/// Start watching `root` recursively, forwarding changed paths as `Msg::FsChanged`. The returned
/// watcher must be kept alive (App holds it) — dropping it stops watching. Returns `None` if a
/// watcher couldn't be created (watching is best-effort; the app still runs).
pub fn spawn_watch(root: &Path, tx: MsgSender) -> Option<RecommendedWatcher> {
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(event) = res
            && matches!(
                event.kind,
                EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(_)
            )
        {
            let _ = tx.send(Msg::FsChanged(event.paths));
        }
    })
    .map_err(|e| tracing::warn!(error = %e, "could not create fs watcher"))
    .ok()?;

    watcher
        .watch(root, RecursiveMode::Recursive)
        .map_err(|e| tracing::warn!(error = %e, "could not watch workspace root"))
        .ok()?;
    Some(watcher)
}
