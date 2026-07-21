//! Commit graph rendering (`docs/DESIGN.md` §16.2): assign each commit a lane (column) so
//! concurrent branches render side by side, and emit box-drawing lines — commit lines plus the
//! connector lines that show branches (`│╲`) and merges (`│╱`), in the style of `git log
//! --graph` / `tig` / `lazygit`.

use git2::Oid;

use crate::git::log::CommitInfo;

/// One rendered line of the graph: either a commit (node + lanes) or a connector line between
/// two commits (the diagonals that split/join lanes).
#[derive(Debug, Clone)]
pub enum GraphLine {
    Commit {
        commit: CommitInfo,
        /// Pre-rendered graph column (box-drawing chars), two cells per lane.
        prefix: String,
    },
    Connector {
        prefix: String,
    },
}

/// Build the full list of graph lines for a topologically-ordered commit list (newest first).
pub fn build_graph(commits: &[CommitInfo]) -> Vec<GraphLine> {
    // Each lane holds the Oid it's currently waiting to place, or None if free.
    let mut active: Vec<Option<Oid>> = Vec::new();
    let mut lines = Vec::new();

    for commit in commits {
        let node = active
            .iter()
            .position(|l| *l == Some(commit.id))
            .or_else(|| active.iter().position(|l| l.is_none()))
            .unwrap_or_else(|| {
                active.push(None);
                active.len() - 1
            });

        // Commit line: ● at the node, │ at every other occupied lane.
        let mut prefix = String::new();
        let width = active.len().max(node + 1);
        for i in 0..width {
            let ch = if i == node {
                '●'
            } else if active.get(i).map(|l| l.is_some()).unwrap_or(false) {
                '│'
            } else {
                ' '
            };
            prefix.push(ch);
            prefix.push(' ');
        }
        lines.push(GraphLine::Commit {
            commit: commit.clone(),
            prefix,
        });

        // Lanes (other than the node) that were also waiting on this commit merge into it.
        let merged: Vec<usize> = active
            .iter()
            .enumerate()
            .filter(|(i, l)| *i != node && **l == Some(commit.id))
            .map(|(i, _)| i)
            .collect();
        for &i in &merged {
            active[i] = None;
        }

        // The node follows its first parent; extra parents open new lanes (a merge).
        let mut branched: Vec<usize> = Vec::new();
        match commit.parents.split_first() {
            Some((first, rest)) => {
                active[node] = Some(*first);
                for parent in rest {
                    let lane = if let Some(free) = active.iter().position(|l| l.is_none()) {
                        active[free] = Some(*parent);
                        free
                    } else {
                        active.push(Some(*parent));
                        active.len() - 1
                    };
                    branched.push(lane);
                }
            }
            None => active[node] = None,
        }

        // Emit a connector line when the node splits (merge → extra parents) or lanes joined it.
        if !branched.is_empty() || !merged.is_empty() {
            lines.push(GraphLine::Connector {
                prefix: connector_line(&active, node, &branched, &merged),
            });
        }

        // Trim trailing free lanes to keep the graph narrow.
        while active.last() == Some(&None) {
            active.pop();
        }
    }

    lines
}

/// Render a connector line: continuing lanes as `│`, plus diagonals from the node out to each
/// branched lane (`╲`/`╱`) and in from each merged lane.
fn connector_line(
    active: &[Option<Oid>],
    node: usize,
    branched: &[usize],
    merged: &[usize],
) -> String {
    let width = active.len().max(node + 1).max(
        branched
            .iter()
            .chain(merged.iter())
            .max()
            .map(|m| m + 1)
            .unwrap_or(0),
    );
    let mut cells = vec![' '; width];
    for (i, cell) in cells.iter_mut().enumerate() {
        if active.get(i).map(|l| l.is_some()).unwrap_or(false) {
            *cell = '│';
        }
    }
    // The node lane continues down (first parent), unless it went nowhere.
    if active.get(node).map(|l| l.is_some()).unwrap_or(false) {
        cells[node] = '│';
    }
    // A branch splits outward from the node (top at node → bottom at the new lane): `╲` to the
    // right, `╱` to the left, like `git log --graph`'s `|\`.
    for &lane in branched {
        if lane < cells.len() && lane != node {
            cells[lane] = if lane > node { '╲' } else { '╱' };
        }
    }
    // A merge joins inward toward the node (top at the old lane → bottom at the node): the
    // opposite diagonal, like `|/`.
    for &lane in merged {
        if lane < cells.len() && lane != node {
            cells[lane] = if lane > node { '╱' } else { '╲' };
        }
    }
    // Two cells per lane (matching the commit line's spacing).
    let mut s = String::new();
    for c in cells {
        s.push(c);
        s.push(' ');
    }
    s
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

    fn commit_lines(lines: &[GraphLine]) -> Vec<&CommitInfo> {
        lines
            .iter()
            .filter_map(|l| match l {
                GraphLine::Commit { commit, .. } => Some(commit),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn linear_history_has_no_connectors() {
        let commits = vec![commit(3, &[2]), commit(2, &[1]), commit(1, &[])];
        let lines = build_graph(&commits);
        // Only commit lines, no connectors, for a straight history.
        assert!(lines.iter().all(|l| matches!(l, GraphLine::Commit { .. })));
        assert_eq!(commit_lines(&lines).len(), 3);
    }

    #[test]
    fn merge_produces_a_connector_line() {
        // 4 merges 3 and 2, both from 1.
        let commits = vec![
            commit(4, &[3, 2]),
            commit(3, &[1]),
            commit(2, &[1]),
            commit(1, &[]),
        ];
        let lines = build_graph(&commits);
        // The merge opens a second parent lane → at least one connector line with a diagonal.
        assert!(lines.iter().any(|l| matches!(l, GraphLine::Connector { prefix } if prefix.contains('╲') || prefix.contains('╱'))));
        assert_eq!(commit_lines(&lines).len(), 4);
    }
}
