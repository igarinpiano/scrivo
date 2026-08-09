//! git2 wrapper (`docs/DESIGN.md` §2, §10 module E): the working-tree status snapshot the Source
//! Control view and the status bar consume, plus stage/unstage. The synchronous git2 calls are
//! wrapped by callers in `Cmd::Spawn` so they don't block the UI (§6.7).
//!
//! Modules J/K (Git Tools/graph) add `blame.rs`/`log.rs`/`graph.rs` alongside this.

pub mod graph;
pub mod log;
pub mod pr;

use std::path::{Path, PathBuf};

use git2::{Repository, Status, StatusOptions};

/// One changed path in the working tree / index.
#[derive(Debug, Clone)]
pub struct StatusEntry {
    /// Path relative to the repo workdir.
    pub path: PathBuf,
    /// Staged in the index (added/modified/deleted/renamed in INDEX_*).
    pub staged: bool,
    /// Changed in the working tree (WT_*), including untracked.
    pub worktree: bool,
    /// A single-letter code for display (`M`/`A`/`D`/`R`/`?`).
    pub code: char,
}

/// A snapshot of the repo state for the SCM view + status bar (§6.1 `Msg::GitStatus`).
#[derive(Debug, Clone, Default)]
pub struct StatusSnapshot {
    pub branch: Option<String>,
    pub entries: Vec<StatusEntry>,
    /// True when the workspace has no git repo (SCM view shows guidance).
    pub no_repo: bool,
}

impl StatusSnapshot {
    pub fn staged_count(&self) -> usize {
        self.entries.iter().filter(|e| e.staged).count()
    }
    pub fn changed_count(&self) -> usize {
        self.entries.iter().filter(|e| e.worktree).count()
    }
}

/// Compute the working-tree status for the repo containing `root`. Returns a `no_repo` snapshot
/// (not an error) when there's no git repo, so the SCM view can degrade gracefully.
pub fn status(root: &Path) -> StatusSnapshot {
    let repo = match Repository::discover(root) {
        Ok(r) => r,
        Err(_) => {
            return StatusSnapshot {
                no_repo: true,
                ..Default::default()
            };
        }
    };
    let branch = current_branch(&repo);

    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .renames_head_to_index(true);

    let mut entries = Vec::new();
    if let Ok(statuses) = repo.statuses(Some(&mut opts)) {
        for st in statuses.iter() {
            let s = st.status();
            if s.is_ignored() {
                continue;
            }
            let path = st.path().map(PathBuf::from).unwrap_or_default();
            let staged = s.intersects(
                Status::INDEX_NEW
                    | Status::INDEX_MODIFIED
                    | Status::INDEX_DELETED
                    | Status::INDEX_RENAMED
                    | Status::INDEX_TYPECHANGE,
            );
            let worktree = s.intersects(
                Status::WT_NEW
                    | Status::WT_MODIFIED
                    | Status::WT_DELETED
                    | Status::WT_RENAMED
                    | Status::WT_TYPECHANGE,
            );
            entries.push(StatusEntry {
                path,
                staged,
                worktree,
                code: status_code(s),
            });
        }
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));

    StatusSnapshot {
        branch,
        entries,
        no_repo: false,
    }
}

fn current_branch(repo: &Repository) -> Option<String> {
    let head = repo.head().ok()?;
    if head.is_branch() {
        head.shorthand().ok().map(str::to_string)
    } else {
        // Detached HEAD: show the short commit id.
        head.target().map(|oid| format!("({:.7})", oid.to_string()))
    }
}

fn status_code(s: Status) -> char {
    if s.intersects(Status::WT_NEW) && !s.intersects(Status::INDEX_NEW) {
        '?'
    } else if s.intersects(Status::INDEX_NEW) {
        'A'
    } else if s.intersects(Status::WT_DELETED | Status::INDEX_DELETED) {
        'D'
    } else if s.intersects(Status::WT_RENAMED | Status::INDEX_RENAMED) {
        'R'
    } else {
        'M'
    }
}

/// Stage a path (`git add`). `path` is relative to the repo workdir.
pub fn stage(root: &Path, path: &Path) -> anyhow::Result<()> {
    let repo = Repository::discover(root)?;
    let mut index = repo.index()?;
    let full = repo.workdir().unwrap_or(root).join(path);
    if full.exists() {
        index.add_path(path)?;
    } else {
        // Deleted file: remove it from the index.
        index.remove_path(path)?;
    }
    index.write()?;
    Ok(())
}

/// A snapshot of refs for the Git Tools panel (module J): branches, remotes, stashes (§16.1).
#[derive(Debug, Clone, Default)]
pub struct RefsSnapshot {
    pub no_repo: bool,
    pub current_branch: Option<String>,
    pub branches: Vec<String>,
    pub remotes: Vec<String>,
    pub stashes: Vec<String>,
}

/// Collect branches / remotes / stashes for the repo containing `root` (§16.1).
pub fn refs(root: &Path) -> RefsSnapshot {
    let mut repo = match Repository::discover(root) {
        Ok(r) => r,
        Err(_) => {
            return RefsSnapshot {
                no_repo: true,
                ..Default::default()
            };
        }
    };

    let current_branch = current_branch(&repo);

    let mut branches = Vec::new();
    if let Ok(iter) = repo.branches(Some(git2::BranchType::Local)) {
        for (branch, _) in iter.flatten() {
            if let Ok(Some(name)) = branch.name() {
                branches.push(name.to_string());
            }
        }
    }
    branches.sort();

    // `StringArray::iter` yields `Result<Option<&str>, _>`; keep the successfully-decoded names.
    let remotes = repo
        .remotes()
        .map(|r| {
            r.iter()
                .filter_map(|s| s.ok().flatten().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    // `stash_foreach` needs &mut Repository.
    let mut stashes = Vec::new();
    let _ = repo.stash_foreach(|index, message, _oid| {
        stashes.push(format!("stash@{{{index}}}: {message}"));
        true
    });

    RefsSnapshot {
        no_repo: false,
        current_branch,
        branches,
        remotes,
        stashes,
    }
}

/// Commits that touched `file` (File History, §16.1). Path is relative to the repo workdir.
pub fn file_history(root: &Path, file: &Path, limit: usize) -> Vec<crate::git::log::CommitInfo> {
    crate::git::log::history_for_path(root, Some(file), limit)
}

/// Local branch + tag names for the status-bar branch picker (VSCode-style). Tags are suffixed
/// with " (tag)" so the picker labels them, but the returned string is the checkout ref.
pub fn refs_for_picker(root: &Path) -> Vec<(String, String)> {
    let repo = match Repository::discover(root) {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    if let Ok(iter) = repo.branches(Some(git2::BranchType::Local)) {
        for (branch, _) in iter.flatten() {
            if let Ok(Some(name)) = branch.name() {
                out.push((name.to_string(), name.to_string()));
            }
        }
    }
    if let Ok(tags) = repo.tag_names(None) {
        // `iter()` yields `Result<Option<&str>>`; keep the successfully-decoded tag names.
        for tag in tags.iter().flatten().flatten() {
            out.push((format!("{tag}  (tag)"), tag.to_string()));
        }
    }
    out
}

/// A commit's details as text (header + patch), for the Detail tab (§16.2 "Commit Details").
/// `sha` is any revision spec (short id works). Returns plain lines; the Detail view colors
/// them by their diff prefix.
pub fn commit_details(root: &Path, sha: &str) -> Vec<String> {
    let repo = match Repository::discover(root) {
        Ok(r) => r,
        Err(_) => return vec!["(not a git repository)".into()],
    };
    let commit = match repo.revparse_single(sha).and_then(|o| o.peel_to_commit()) {
        Ok(c) => c,
        Err(e) => return vec![format!("could not load commit {sha}: {e}")],
    };

    let mut out = Vec::new();
    out.push(format!("commit {}", commit.id()));
    let author = commit.author();
    out.push(format!(
        "Author: {} <{}>",
        author.name().unwrap_or("?"),
        author.email().unwrap_or("?")
    ));
    out.push(format!("Date:   {}", format_time(commit.time().seconds())));
    out.push(String::new());
    for line in commit.message().unwrap_or("").lines() {
        out.push(format!("    {line}"));
    }
    out.push(String::new());

    // Diff against the first parent (or the empty tree for a root commit).
    let parent_tree = commit.parent(0).ok().and_then(|p| p.tree().ok());
    if let Ok(tree) = commit.tree()
        && let Ok(diff) = repo.diff_tree_to_tree(parent_tree.as_ref(), Some(&tree), None)
    {
        let _ = diff.print(git2::DiffFormat::Patch, |_delta, _hunk, line| {
            let prefix = match line.origin() {
                '+' | '-' | ' ' => line.origin().to_string(),
                _ => String::new(),
            };
            let text = String::from_utf8_lossy(line.content());
            out.push(format!("{prefix}{}", text.trim_end_matches('\n')));
            true
        });
    }
    out
}

fn format_time(secs: i64) -> String {
    // Minimal UTC formatting without pulling in a date crate: YYYY-MM-DD HH:MM:SS.
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Convert days-since-epoch to a calendar date (civil calendar algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{d:02} {h:02}:{m:02}:{s:02} UTC")
}

/// Check out a branch or tag by name (`git checkout <ref>`), a safe (non-forced) checkout that
/// fails on conflicting local changes.
pub fn checkout(root: &Path, refname: &str) -> anyhow::Result<()> {
    let repo = Repository::discover(root)?;
    let (object, reference) = repo.revparse_ext(refname)?;
    repo.checkout_tree(&object, None)?;
    match reference {
        // A branch: point HEAD at it.
        Some(r) => {
            if let Ok(name) = r.name() {
                repo.set_head(name)?;
            }
        }
        // A tag/commit: detached HEAD.
        None => repo.set_head_detached(object.id())?,
    }
    Ok(())
}

/// Unstage a path (`git reset HEAD -- path`), reverting the index entry to HEAD.
pub fn unstage(root: &Path, path: &Path) -> anyhow::Result<()> {
    let repo = Repository::discover(root)?;
    match repo.head().ok().and_then(|h| h.peel_to_commit().ok()) {
        Some(commit) => {
            repo.reset_default(Some(commit.as_object()), [path])?;
        }
        None => {
            // No commits yet: unstaging means removing from the index.
            let mut index = repo.index()?;
            index.remove_path(path)?;
            index.write()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn status_and_stage_roundtrip() {
        let dir = std::env::temp_dir().join(format!("scrivo_git_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Repository::init(&dir).unwrap();

        std::fs::write(dir.join("hello.txt"), "hi").unwrap();

        // Untracked file shows as a worktree change with code '?'.
        let snap = status(&dir);
        assert!(!snap.no_repo);
        let entry = snap
            .entries
            .iter()
            .find(|e| e.path == Path::new("hello.txt"))
            .expect("hello.txt should appear in status");
        assert!(entry.worktree);
        assert!(!entry.staged);
        assert_eq!(entry.code, '?');

        // After staging it becomes an index change.
        stage(&dir, Path::new("hello.txt")).unwrap();
        let snap = status(&dir);
        let entry = snap
            .entries
            .iter()
            .find(|e| e.path == Path::new("hello.txt"))
            .expect("still present after stage");
        assert!(entry.staged);
        assert_eq!(snap.staged_count(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
