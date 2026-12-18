//! Git reads the host does for every workspace.
//!
//! `read_workspace_refs` ports `readWorkspaceRefs` from
//! `app/packages/host-service/src/runtime/pull-requests/utils/workspace-refs.ts`.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Serialize;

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
pub(crate) async fn git(cwd: &Path, args: &[&str]) -> Result<String> {
    let output = crate::git_binary::command()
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

/// Not `std::fs::copy`: it clones the file, which macOS reports as a change of the original. The
/// git watcher would have every client read again, and each read makes a copy.
pub(crate) fn copy_index(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::write(to, std::fs::read(from)?)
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
