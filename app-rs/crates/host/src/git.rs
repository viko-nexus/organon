//! Git reads the host does for every workspace.
//!
//! `read_workspace_refs` ports `readWorkspaceRefs` from
//! `app/packages/host-service/src/runtime/pull-requests/utils/workspace-refs.ts`.
//! `read_status` is spike-only: a summary of `git status`, not Organon's snapshot.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Serialize;
use tokio::process::Command;

use crate::github_remote::parse_github_remote;

const UNBORN_HEAD_ERROR_PATTERNS: [&str; 5] = [
    "ambiguous argument 'head'",
    "unknown revision or path not in the working tree",
    "bad revision 'head'",
    "not a valid object name head",
    "needed a single revision",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkspaceUpstream {
    pub owner: String,
    pub name: String,
    pub branch: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkspaceRefs {
    pub branch: Option<String>,
    pub head_sha: Option<String>,
    pub upstream: Option<WorkspaceUpstream>,
}

/// Runs git in `cwd`. Err carries stderr, as simple-git's rejection does.
async fn git(cwd: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new(crate::git_binary::path())
        .arg("--no-optional-locks")
        .args(args)
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .kill_on_drop(true)
        .output()
        .await
        .context("could not start git")?;
    if !output.status.success() {
        bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

async fn try_raw(cwd: &Path, args: &[&str]) -> Option<String> {
    git(cwd, args).await.ok().and_then(|out| non_empty(&out))
}

async fn try_config(cwd: &Path, key: &str) -> Option<String> {
    try_raw(cwd, &["config", "--get", key]).await
}

async fn current_branch_name(cwd: &Path) -> Option<String> {
    match git(cwd, &["symbolic-ref", "--short", "HEAD"]).await {
        Ok(out) => non_empty(&out),
        Err(_) => git(cwd, &["rev-parse", "--abbrev-ref", "HEAD"])
            .await
            .ok()
            .and_then(|out| non_empty(&out))
            .filter(|branch| branch != "HEAD"),
    }
}

async fn head_sha(cwd: &Path) -> Result<Option<String>> {
    match git(cwd, &["rev-parse", "HEAD"]).await {
        Ok(out) => Ok(non_empty(&out)),
        Err(error) => {
            let message = error.to_string().to_lowercase();
            if UNBORN_HEAD_ERROR_PATTERNS
                .iter()
                .any(|pattern| message.contains(pattern))
            {
                Ok(None)
            } else {
                Err(error)
            }
        }
    }
}

fn is_url(value: &str) -> bool {
    ["http:", "https:", "git@", "ssh:"]
        .iter()
        .any(|prefix| value.starts_with(prefix))
}

async fn remote_value_to_url(cwd: &Path, value: &str) -> Option<String> {
    if is_url(value) {
        return Some(value.to_owned());
    }
    try_raw(cwd, &["remote", "get-url", value]).await
}

async fn workspace_upstream(cwd: &Path, local_branch: &str) -> Option<WorkspaceUpstream> {
    let push_spec = format!("{local_branch}@{{push}}");
    if let Some(push_ref) = try_raw(cwd, &["rev-parse", "--abbrev-ref", &push_spec]).await
        && let Some(slash) = push_ref.find('/').filter(|&index| index > 0)
        && let Some(url) = remote_value_to_url(cwd, &push_ref[..slash]).await
        && let Some(parsed) = parse_github_remote(&url)
    {
        return Some(WorkspaceUpstream {
            owner: parsed.owner,
            name: parsed.name,
            branch: push_ref[slash + 1..].to_owned(),
        });
    }

    let merge_ref = try_config(cwd, &format!("branch.{local_branch}.merge")).await?;
    let tracked = merge_ref
        .strip_prefix("refs/heads/")
        .unwrap_or(&merge_ref)
        .to_owned();
    if tracked.is_empty() {
        return None;
    }
    let remote_value = match try_config(cwd, &format!("branch.{local_branch}.pushRemote")).await {
        Some(value) => value,
        None => match try_config(cwd, "remote.pushDefault").await {
            Some(value) => value,
            None => try_config(cwd, &format!("branch.{local_branch}.remote")).await?,
        },
    };
    let url = remote_value_to_url(cwd, &remote_value).await?;
    let parsed = parse_github_remote(&url)?;
    Some(WorkspaceUpstream {
        owner: parsed.owner,
        name: parsed.name,
        branch: tracked,
    })
}

/// Branch, HEAD and upstream of a worktree. An unborn HEAD gives all `None`;
/// another `rev-parse HEAD` failure is an error, as in the original.
pub async fn read_workspace_refs(worktree: &Path) -> Result<WorkspaceRefs> {
    let Some(branch) = current_branch_name(worktree).await else {
        return Ok(WorkspaceRefs {
            branch: None,
            head_sha: None,
            upstream: None,
        });
    };
    let head_sha = head_sha(worktree).await?;
    let upstream = workspace_upstream(worktree, &branch).await;
    Ok(WorkspaceRefs {
        branch: Some(branch),
        head_sha,
        upstream,
    })
}

/// The worktree's git directory; for a linked worktree, the one inside the main repository.
pub async fn absolute_git_dir(worktree: &Path) -> Result<std::path::PathBuf> {
    let out = git(worktree, &["rev-parse", "--absolute-git-dir"]).await?;
    let dir = std::path::PathBuf::from(out.trim());
    Ok(std::fs::canonicalize(&dir).unwrap_or(dir))
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct StatusSummary {
    pub branch: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub staged: u32,
    pub unstaged: u32,
    pub untracked: u32,
    pub conflicted: u32,
}

/// Parses `git status --porcelain=v2 --branch -z`.
pub fn parse_porcelain_v2(output: &str) -> StatusSummary {
    let mut summary = StatusSummary::default();
    let mut records = output.split('\0');
    while let Some(record) = records.next() {
        if let Some(head) = record.strip_prefix("# branch.head ") {
            summary.branch = (head != "(detached)").then(|| head.to_owned());
        } else if let Some(ab) = record.strip_prefix("# branch.ab ") {
            for part in ab.split(' ') {
                if let Some(n) = part.strip_prefix('+') {
                    summary.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix('-') {
                    summary.behind = n.parse().unwrap_or(0);
                }
            }
        } else if record.starts_with("1 ") || record.starts_with("2 ") {
            let xy = record.get(2..4).unwrap_or("..");
            let mut chars = xy.chars();
            if chars.next().is_some_and(|x| x != '.') {
                summary.staged += 1;
            }
            if chars.next().is_some_and(|y| y != '.') {
                summary.unstaged += 1;
            }
            if record.starts_with("2 ") {
                // A rename carries its original path as the next record.
                records.next();
            }
        } else if record.starts_with("u ") {
            summary.conflicted += 1;
        } else if record.starts_with("? ") {
            summary.untracked += 1;
        }
    }
    summary
}

pub async fn read_status(worktree: &Path) -> Result<StatusSummary> {
    let out = git(worktree, &["status", "--porcelain=v2", "--branch", "-z"]).await?;
    Ok(parse_porcelain_v2(&out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_branch_counts_and_entries() {
        let out = [
            "# branch.oid 1111111111111111111111111111111111111111",
            "# branch.head main",
            "# branch.upstream origin/main",
            "# branch.ab +2 -3",
            "1 M. N... 100644 100644 100644 a a src/a.rs",
            "1 .M N... 100644 100644 100644 b b src/b.rs",
            "1 MM N... 100644 100644 100644 c c src/c.rs",
            "2 R. N... 100644 100644 100644 d d R100 src/new.rs",
            "src/old.rs",
            "u UU N... 100644 100644 100644 100644 e e e src/conflict.rs",
            "? notes.txt",
            "",
        ]
        .join("\0");
        assert_eq!(
            parse_porcelain_v2(&out),
            StatusSummary {
                branch: Some("main".into()),
                ahead: 2,
                behind: 3,
                staged: 3,
                unstaged: 2,
                untracked: 1,
                conflicted: 1,
            }
        );
    }

    #[test]
    fn detached_head_has_no_branch() {
        let summary = parse_porcelain_v2("# branch.head (detached)\0");
        assert_eq!(summary.branch, None);
    }
}
