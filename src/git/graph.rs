//! Commit graph lane assignment (`docs/DESIGN.md` §16.2): assign each commit a lane (column) so
//! concurrent branches render side by side, in the style of `tig`/`lazygit`/`gitui`. The
//! rendering (box-drawing chars) is done by `views/graph.rs`; this file only computes lanes.

use git2::Oid;

use crate::git::log::CommitInfo;

/// One row of the graph: a commit, its lane, and the set of lanes "active" (carrying a pending
/// commit) just before this row — enough for the view to draw the vertical bars + the node.
#[derive(Debug, Clone)]
pub struct GraphRow {
    pub commit: CommitInfo,
    /// The column this commit's node sits in.
    pub lane: usize,
    /// For each lane index, whether a branch line passes through this row (drawn as `│`).
    pub lanes: Vec<bool>,
}

/// Assign lanes to a topologically-ordered commit list (newest first).
///
/// The classic algorithm: keep a set of "active lanes", each expecting a particular commit id
/// (the next ancestor along that branch). For each commit, claim the lane expecting it (or a
/// fresh lane), then replace that lane's expectation with the commit's first parent and open new
/// lanes for any additional parents (a merge).
pub fn assign_lanes(commits: &[CommitInfo]) -> Vec<GraphRow> {
    // Each entry: the Oid this lane is currently waiting to place, or None if free.
    let mut active: Vec<Option<Oid>> = Vec::new();
    let mut rows = Vec::with_capacity(commits.len());

    for commit in commits {
        // Find the lane expecting this commit, else the first free lane, else a new one.
        let lane = active
            .iter()
            .position(|l| *l == Some(commit.id))
            .or_else(|| active.iter().position(|l| l.is_none()))
            .unwrap_or_else(|| {
                active.push(None);
                active.len() - 1
            });

        // Snapshot which lanes have a line passing through this row (before the update).
        let lanes: Vec<bool> = active
            .iter()
            .enumerate()
            .map(|(i, l)| i == lane || l.is_some())
            .collect();

        rows.push(GraphRow {
            commit: commit.clone(),
            lane,
            lanes,
        });

        // Any *other* lanes also waiting on this commit merge into `lane`; free them.
        for (i, l) in active.iter_mut().enumerate() {
            if i != lane && *l == Some(commit.id) {
                *l = None;
            }
        }

        // This lane now follows the first parent; extra parents open new lanes (merge).
        match commit.parents.split_first() {
            Some((first, rest)) => {
                active[lane] = Some(*first);
                for parent in rest {
                    // Reuse a free lane if one exists, else append.
                    if let Some(free) = active.iter().position(|l| l.is_none()) {
                        active[free] = Some(*parent);
                    } else {
                        active.push(Some(*parent));
                    }
                }
            }
            None => active[lane] = None, // root commit
        }

        // Trim trailing free lanes to keep the graph narrow.
        while active.last() == Some(&None) {
            active.pop();
        }
    }

    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(id: u8, parents: &[u8]) -> CommitInfo {
        let hex = format!("{id:040x}");
        CommitInfo {
            id: Oid::from_str(&hex).unwrap(),
            short_id: format!("{id:07x}"),
            summary: format!("commit {id}"),
            author: "t".into(),
            time: "now".into(),
            parents: parents
                .iter()
                .map(|p| Oid::from_str(&format!("{p:040x}")).unwrap())
                .collect(),
        }
    }

    #[test]
    fn linear_history_is_single_lane() {
        // 3 -> 2 -> 1 -> (root)
        let commits = vec![commit(3, &[2]), commit(2, &[1]), commit(1, &[])];
        let rows = assign_lanes(&commits);
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|r| r.lane == 0));
    }

    #[test]
    fn merge_opens_a_second_lane() {
        // 4 is a merge of 3 and 2; both descend from 1.
        let commits = vec![
            commit(4, &[3, 2]),
            commit(3, &[1]),
            commit(2, &[1]),
            commit(1, &[]),
        ];
        let rows = assign_lanes(&commits);
        // The two branch tips (commits 3 and 2) must land on different lanes, and the graph
        // must widen to two lanes somewhere below the merge.
        let lane_of = |summary: &str| {
            rows.iter()
                .find(|r| r.commit.summary == summary)
                .map(|r| r.lane)
        };
        assert_ne!(lane_of("commit 3"), lane_of("commit 2"));
        assert!(rows.iter().any(|r| r.lanes.len() >= 2));
    }
}
