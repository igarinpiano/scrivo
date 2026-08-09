//! Commit history via git2 revwalk (`docs/DESIGN.md` §6.7, §16). `CommitInfo` is the shared
//! commit type reused by the Commit Graph (module K, `git/graph.rs`) and the Git Tools history
//! panels (module J), so it lives here as the one definition (§6.7).

use std::path::Path;

use git2::{Oid, Repository, Sort};

/// One commit's summary info. `parents` drives the graph lane algorithm (module K).
#[derive(Debug, Clone)]
pub struct CommitInfo {
    pub id: Oid,
    pub short_id: String,
    pub summary: String,
    pub author: String,
    /// Relative time like "3 days ago".
    pub time: String,
    pub parents: Vec<Oid>,
}

/// Walk up to `limit` commits from HEAD in topological + time order (§16.2).
pub fn history(root: &Path, limit: usize) -> Vec<CommitInfo> {
    history_for_path(root, None, limit)
}

/// Like [`history`], but when `path` is set, keep only commits that changed that path (File
/// History, §16.1). `path` is relative to the repo workdir.
pub fn history_for_path(root: &Path, path: Option<&Path>, limit: usize) -> Vec<CommitInfo> {
    let repo = match Repository::discover(root) {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    let mut walk = match repo.revwalk() {
        Ok(w) => w,
        Err(_) => return Vec::new(),
    };
    let _ = walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME);
    if walk.push_head().is_err() {
        return Vec::new();
    }

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let mut out = Vec::new();
    for oid in walk.flatten() {
        if out.len() >= limit {
            break;
        }
        let Ok(commit) = repo.find_commit(oid) else {
            continue;
        };
        if let Some(path) = path
            && !commit_touches_path(&repo, &commit, path)
        {
            continue;
        }
        out.push(CommitInfo {
            id: oid,
            short_id: oid.to_string()[..7].to_string(),
            summary: commit.summary().ok().flatten().unwrap_or("").to_string(),
            author: commit.author().name().unwrap_or("?").to_string(),
            time: relative_time(now - commit.time().seconds()),
            parents: commit.parent_ids().collect(),
        });
    }
    out
}

/// Whether `commit` changed `path` relative to its first parent (or, for a root commit, whether
/// the path exists in its tree).
fn commit_touches_path(repo: &Repository, commit: &git2::Commit, path: &Path) -> bool {
    let tree = match commit.tree() {
        Ok(t) => t,
        Err(_) => return false,
    };
    let parent_tree = commit.parent(0).ok().and_then(|p| p.tree().ok());
    let mut opts = git2::DiffOptions::new();
    opts.pathspec(path);
    match repo.diff_tree_to_tree(parent_tree.as_ref(), Some(&tree), Some(&mut opts)) {
        Ok(diff) => diff.deltas().len() > 0,
        Err(_) => false,
    }
}

fn relative_time(secs_ago: i64) -> String {
    let s = secs_ago.max(0);
    const MIN: i64 = 60;
    const HOUR: i64 = 60 * MIN;
    const DAY: i64 = 24 * HOUR;
    const WEEK: i64 = 7 * DAY;
    const MONTH: i64 = 30 * DAY;
    const YEAR: i64 = 365 * DAY;
    let (n, unit) = if s < MIN {
        (s, "second")
    } else if s < HOUR {
        (s / MIN, "minute")
    } else if s < DAY {
        (s / HOUR, "hour")
    } else if s < WEEK {
        (s / DAY, "day")
    } else if s < MONTH {
        (s / WEEK, "week")
    } else if s < YEAR {
        (s / MONTH, "month")
    } else {
        (s / YEAR, "year")
    };
    let plural = if n == 1 { "" } else { "s" };
    format!("{n} {unit}{plural} ago")
}
