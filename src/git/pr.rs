//! Pull Requests via the `gh` CLI (`docs/DESIGN.md` §16.4): scrivo shells out to `gh` rather
//! than implementing a GitHub client. Best-effort — when `gh` is missing/unauthenticated or the
//! repo has no GitHub remote, the PR section simply doesn't appear.

use std::path::Path;

use tokio::process::Command;

#[derive(Debug, Clone)]
pub struct PrInfo {
    pub number: u64,
    pub title: String,
    pub author: String,
    pub head: String,
}

/// List open PRs, or `None` if `gh` can't answer (not installed, not authed, not a GitHub repo).
/// The `None` case is normal (§16.4 "静かに縮退"), not an error.
pub async fn list(root: &Path) -> Option<Vec<PrInfo>> {
    let out = Command::new("gh")
        .args([
            "pr",
            "list",
            "--json",
            "number,title,author,headRefName",
            "--limit",
            "20",
        ])
        .current_dir(root)
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let arr = v.as_array()?;
    Some(
        arr.iter()
            .filter_map(|pr| {
                Some(PrInfo {
                    number: pr.get("number")?.as_u64()?,
                    title: pr.get("title")?.as_str()?.to_string(),
                    author: pr
                        .get("author")
                        .and_then(|a| a.get("login"))
                        .and_then(|l| l.as_str())
                        .unwrap_or("?")
                        .to_string(),
                    head: pr
                        .get("headRefName")
                        .and_then(|h| h.as_str())
                        .unwrap_or("")
                        .to_string(),
                })
            })
            .collect(),
    )
}
