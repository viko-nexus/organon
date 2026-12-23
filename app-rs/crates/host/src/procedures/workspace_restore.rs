//! `workspaces.restore` (trpc/router/workspaces/workspaces.ts), phase 13 step 6-4e-6: an
//! archived workspace's worktree made again on its branch. 6-4e-6b ports the worker task
//! `gitRestoreWorktreeTask` (workers/tasks/git.ts); 6-4e-6c the procedure.
#![allow(dead_code)]

use std::time::Duration;

use super::git_write::run;
use super::workspace_create::worktree::{
    AddFailure, Plan, Ref, add_branch_worktree, enable_push_auto_setup_remote, prune_worktrees,
    resolve_ref, worktree_of_branch,
};
use super::workspace_creation::normalize;
use crate::git_env::Env;

/// `RESTORE_FETCH_TIMEOUT_MS`.
const FETCH_TIMEOUT: Duration = Duration::from_secs(15);

/// `RestoreWorktreeResult`, with what the task throws and what only the original can do.
#[derive(Debug, PartialEq)]
pub(in crate::procedures) enum Outcome {
    Restored,
    AlreadyRegistered,
    RegisteredElsewhere(String),
    PathOccupied,
    BranchMissing,
    FetchFailed,
    /// The task threw: the original's CONFLICT message.
    Threw(String),
    /// A case the port does not run as the original does; nothing was written.
    HandBack,
}

/// What the task needs (its input, less the git environment).
pub(in crate::procedures) struct Task<'a> {
    pub repo: &'a str,
    pub worktree: &'a str,
    pub branch: &'a str,
    pub remote: &'a str,
    pub sparse_paths: &'a [String],
}

/// `gitRestoreWorktreeTask`'s handler.
pub(in crate::procedures) async fn restore_worktree(env: &Env, task: &Task<'_>) -> Outcome {
    // The port's ref resolution names `origin` only.
    if task.remote != "origin" {
        return Outcome::HandBack;
    }
    prune_worktrees(env, task.repo).await;
    if let Some(registered) = worktree_of_branch(env, task.repo, task.branch).await {
        return if normalize(&registered) == normalize(task.worktree) {
            Outcome::AlreadyRegistered
        } else {
            Outcome::RegisteredElsewhere(registered)
        };
    }
    match crate::js::is_missing_path(std::path::Path::new(task.worktree)) {
        Some(true) => {}
        Some(false) => return Outcome::PathOccupied,
        None => return Outcome::HandBack,
    }
    let branch_ref = match branch_ref(env, task).await {
        Ok(Some(found)) => found,
        Ok(None) => {
            match fetch_remote_branch(env, task).await {
                Ok(true) => {}
                Ok(false) => return Outcome::FetchFailed,
                Err(e) => return Outcome::Threw(e),
            }
            match branch_ref(env, task).await {
                Ok(Some(found)) => found,
                Ok(None) => return Outcome::BranchMissing,
                Err(e) => return Outcome::Threw(e),
            }
        }
        Err(e) => return Outcome::Threw(e),
    };
    let short_name = match &branch_ref {
        Ref::Local { short_name } | Ref::RemoteTracking { short_name, .. } => short_name.clone(),
        _ => return Outcome::BranchMissing,
    };
    let plan = Plan {
        branch: short_name,
        start_point: branch_ref,
        used_existing_branch: true,
    };
    match add_branch_worktree(env, task.repo, &plan, task.worktree, task.sparse_paths).await {
        // Kept: the restore owns it from here.
        Ok(_created) => {}
        Err(AddFailure::HandBack) => return Outcome::HandBack,
        Err(AddFailure::Git(e)) => return Outcome::Threw(e),
    }
    enable_push_auto_setup_remote(env, task.repo, task.worktree).await;
    Outcome::Restored
}

/// `resolveRef`, kept only as a local or remote-tracking branch.
async fn branch_ref(env: &Env, task: &Task<'_>) -> Result<Option<Ref>, String> {
    Ok(resolve_ref(env, task.repo, task.branch)
        .await?
        .filter(|r| matches!(r, Ref::Local { .. } | Ref::RemoteTracking { .. })))
}

/// `fetchRemoteBranch`: `true` when the remote was looked at (or there is no such remote),
/// `false` when it could not be reached.
async fn fetch_remote_branch(env: &Env, task: &Task<'_>) -> Result<bool, String> {
    let remotes = run(env, task.repo, &["remote"]).await?;
    if !remotes.lines().any(|name| name.trim() == task.remote) {
        return Ok(true);
    }
    let refspec = format!(
        "refs/heads/{branch}:refs/remotes/{remote}/{branch}",
        branch = task.branch,
        remote = task.remote
    );
    let args = ["fetch", task.remote, &refspec, "--quiet", "--no-tags"];
    let error = match tokio::time::timeout(FETCH_TIMEOUT, run(env, task.repo, &args)).await {
        Ok(Ok(_)) => return Ok(true),
        Ok(Err(e)) => e,
        Err(_) => "timed out".to_owned(),
    };
    if error.contains("couldn't find remote ref") {
        return Ok(true);
    }
    eprintln!(
        "[git/restoreWorktree] fetch {} failed: {error}",
        task.branch
    );
    Ok(false)
}

#[cfg(test)]
mod tests;
