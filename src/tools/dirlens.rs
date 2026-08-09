//! `dirlens` CLI wrapper (`docs/DESIGN.md` §17.4, §10 module M): the window onto scrivo author's
//! own analysis tool, run as a subprocess (same pattern as the `gh` wrapper, §16.4). Optional —
//! when `dirlens` isn't installed, the Todos panel falls back to `rg` (§17.2) and Project Insights
//! hides itself (§17.4).

use std::path::Path;

use tokio::process::Command;

/// One TODO/FIXME/… item (from `dirlens -K --json` or the `rg` fallback).
#[derive(Debug, Clone)]
pub struct TodoItem {
    pub path: std::path::PathBuf,
    pub line: u32,
    pub kind: String,
    pub text: String,
}

/// Project overview stats (from `dirlens --agent --json` `project_summary`).
#[derive(Debug, Clone, Default)]
pub struct Overview {
    pub estimated_tokens: u64,
    pub todo_count: u64,
    pub missing_tests: u64,
    pub entry_points: u64,
    /// `(path, used_by_count)`, most-depended-on first.
    pub most_depended_on: Vec<(String, u64)>,
}

/// Impact of the current file (from `dirlens --focus <file> --json`).
#[derive(Debug, Clone, Default)]
pub struct Impact {
    pub focus: String,
    pub depends_on_direct: usize,
    pub depends_on_transitive: usize,
    pub depended_by_direct: usize,
    pub depended_by_transitive: usize,
    /// First handful of direct dependents (who breaks if you change this file).
    pub dependents_sample: Vec<String>,
}

/// Whether `dirlens` is installed (checked once at startup; §17.4). Synchronous — runs during
/// `App::new` before the event loop.
pub fn is_available() -> bool {
    tokio::task::block_in_place(|| {
        std::process::Command::new("dirlens")
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    })
}

/// Collect TODO/FIXME items, preferring `dirlens -K --json -G`, falling back to `rg` (§17.2).
pub async fn todos(root: &Path, dirlens_available: bool) -> Vec<TodoItem> {
    if dirlens_available && let Some(items) = todos_via_dirlens(root).await {
        return items;
    }
    todos_via_rg(root).await
}

async fn todos_via_dirlens(root: &Path) -> Option<Vec<TodoItem>> {
    let out = Command::new("dirlens")
        .args(["-K", "--json", "-G"])
        .current_dir(root)
        .output()
        .await
        .ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let mut items = Vec::new();
    collect_todos(&v, root, &mut items);
    Some(items)
}

/// Walk the dirlens tree, gathering each node's `todos` array against its `path`.
fn collect_todos(node: &serde_json::Value, root: &Path, out: &mut Vec<TodoItem>) {
    if let Some(path) = node.get("path").and_then(|p| p.as_str())
        && let Some(todos) = node.get("todos").and_then(|t| t.as_array())
    {
        for t in todos {
            let line = t.get("line").and_then(|l| l.as_u64()).unwrap_or(0) as u32;
            let kind = t
                .get("kind")
                .and_then(|k| k.as_str())
                .unwrap_or("TODO")
                .to_string();
            let text = t
                .get("text")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            out.push(TodoItem {
                path: root.join(path),
                line,
                kind,
                text,
            });
        }
    }
    if let Some(children) = node.get("children").and_then(|c| c.as_array()) {
        for child in children {
            collect_todos(child, root, out);
        }
    }
}

/// `rg` fallback: match the common todo keywords with word boundaries (§17.2 — same "may catch a
/// string outside a comment" limitation as dirlens, §13).
async fn todos_via_rg(root: &Path) -> Vec<TodoItem> {
    let out = match Command::new("rg")
        .args(["--json", "-e", r"\b(TODO|FIXME|HACK|XXX|BUG|NOTE)\b"])
        .current_dir(root)
        .output()
        .await
    {
        Ok(o) => o,
        Err(_) => return Vec::new(),
    };
    let mut items = Vec::new();
    for line in out.stdout.split(|&b| b == b'\n') {
        if line.is_empty() {
            continue;
        }
        if let Some(item) = parse_rg_todo(line, root) {
            items.push(item);
        }
    }
    items
}

fn parse_rg_todo(line: &[u8], root: &Path) -> Option<TodoItem> {
    let v: serde_json::Value = serde_json::from_slice(line).ok()?;
    if v.get("type")?.as_str()? != "match" {
        return None;
    }
    let data = v.get("data")?;
    let rel = data.get("path")?.get("text")?.as_str()?;
    let line_number = data.get("line_number")?.as_u64()? as u32;
    let text = data
        .get("lines")
        .and_then(|l| l.get("text"))
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let kind = data
        .get("submatches")
        .and_then(|s| s.as_array())
        .and_then(|a| a.first())
        .and_then(|m| m.get("match"))
        .and_then(|m| m.get("text"))
        .and_then(|t| t.as_str())
        .unwrap_or("TODO")
        .to_string();
    Some(TodoItem {
        path: root.join(rel),
        line: line_number,
        kind,
        text,
    })
}

/// Project overview from `dirlens --agent --json -G` (`--budget` keeps the output bounded on big
/// repos, §17.4).
pub async fn overview(root: &Path) -> Option<Overview> {
    let out = Command::new("dirlens")
        .args(["--agent", "--json", "-G", "--budget", "4000"])
        .current_dir(root)
        .output()
        .await
        .ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let ps = v.get("project_summary")?;
    let num = |k: &str| ps.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
    let most_depended_on = ps
        .get("most_depended_on")
        .and_then(|m| m.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    Some((
                        e.get("path")?.as_str()?.to_string(),
                        e.get("used_by_count")?.as_u64()?,
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Overview {
        estimated_tokens: num("estimated_tokens"),
        todo_count: num("todo_count"),
        missing_tests: num("missing_tests_count"),
        entry_points: num("entry_points_count"),
        most_depended_on,
    })
}

/// Impact analysis for `file` from `dirlens --focus <file> -G --json` (§17.4).
pub async fn impact(root: &Path, file: &Path) -> Option<Impact> {
    // dirlens wants a path relative to (or inside) the scanned root.
    let rel = file.strip_prefix(root).unwrap_or(file);
    let out = Command::new("dirlens")
        .arg("--focus")
        .arg(rel)
        .args(["-G", "--json"])
        .current_dir(root)
        .output()
        .await
        .ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let list_len = |group: &str, kind: &str| {
        v.get(group)
            .and_then(|g| g.get(kind))
            .and_then(|l| l.as_array())
            .map(|a| a.len())
            .unwrap_or(0)
    };
    let dependents_sample = v
        .get("depended_on_by")
        .and_then(|g| g.get("direct"))
        .and_then(|l| l.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .take(8)
                .collect()
        })
        .unwrap_or_default();
    Some(Impact {
        focus: v
            .get("focus")
            .and_then(|f| f.as_str())
            .unwrap_or("")
            .to_string(),
        depends_on_direct: list_len("depends_on", "direct"),
        depends_on_transitive: list_len("depends_on", "transitive"),
        depended_by_direct: list_len("depended_on_by", "direct"),
        depended_by_transitive: list_len("depended_on_by", "transitive"),
        dependents_sample,
    })
}
