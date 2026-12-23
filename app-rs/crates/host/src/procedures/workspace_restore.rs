//! `workspaces.restore` (trpc/router/workspaces/workspaces.ts), phase 13 step 6-4e-6: an
//! archived workspace's worktree made again on its branch. 6-4e-6b ports the worker task
//! `gitRestoreWorktreeTask` (workers/tasks/git.ts); 6-4e-6c the procedure, behind
//! `ORGANON_NEXT_WORKSPACE_RESTORE`.
//!
//! The restore holds the original's own restore guard through the bridge (6-4e-6a), so neither
//! side deletes or restores the workspace meanwhile. What the port cannot do as the original
//! does goes back to it before anything is written, with the guard released.

use std::collections::BTreeMap;
use std::time::Duration;

use rusqlite::OptionalExtension;
use serde_json::{Map, Value, json};

use super::config::initial_command;
use super::git_write::run;
use super::terminals::layer;
use super::workspace::find_workspace;
use super::workspace_create::saga::{
    git_env, start_terminal, unread_setup_command, workspace_on_branch,
};
use super::workspace_create::worktree::{
    AddFailure, Plan, Ref, add_branch_worktree, enable_push_auto_setup_remote, prune_worktrees,
    resolve_ref, worktree_of_branch,
};
use super::workspace_creation::normalize;
use super::workspace_update::to_cloud_shape;
use super::{Answer, Ctx, read_db, write_db};
use crate::bridge::{Bridge, Message, WorkspaceChange};
use crate::git_env::Env;
use crate::trpc::{Call, Output};

/// `RESTORE_FETCH_TIMEOUT_MS`.
const FETCH_TIMEOUT: Duration = Duration::from_secs(15);
/// The worker pool's limit on the task.
const TASK_TIMEOUT: Duration = Duration::from_secs(120);
const BUSY: &str = "This workspace is already being restored or deleted";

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

/// `workspaces.restore`: `{ workspace }`, the row as `toCloudShape` gives it.
pub(in crate::procedures) async fn restore(ctx: Ctx, call: Call) -> Answer {
    let (Some(bridge), Some(_)) = (ctx.bridge.clone(), ctx.organization_id.as_ref()) else {
        return Answer::Original;
    };
    let Some(id) = super::input::object(&call)
        .and_then(|input| input.get("workspaceId")?.as_str().map(str::to_owned))
    else {
        return Answer::Original;
    };
    let wanted = id.clone();
    let Some(row) = read_db(&ctx, move |c| find_workspace(c, &wanted)).await else {
        return Answer::Original;
    };
    let Some(row) = row else {
        return Answer::not_found(&format!("Workspace not found: {id}"), &call.path);
    };
    if row.get("archivedAt").is_some_and(|v| !v.is_null()) {
        let Some(claim) = crate::js::random_uuid() else {
            return Answer::Original;
        };
        match bridge.claim_restore(&id, &claim).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => return error("CONFLICT", BUSY, &call.path),
            Err(_) => return Answer::Original,
        }
        let answer = restore_claimed(&ctx, &bridge, &call.path, &id, &claim, &row).await;
        if !matches!(bridge.release_destroy(&id, &claim).await, Ok(true)) {
            eprintln!("[workspaces.restore] the restore guard of {id} had lapsed");
        }
        if let Some(answer) = answer {
            return answer;
        }
    }
    let wanted = id.clone();
    let fresh = read_db(&ctx, move |c| find_workspace(c, &wanted))
        .await
        .flatten();
    shaped(&ctx, fresh.as_ref().unwrap_or(&row))
}

fn error(code: &str, message: &str, path: &str) -> Answer {
    let (shape, meta) = crate::trpc::procedure_error(code, message, path);
    Answer::Error(shape, meta)
}

fn shaped(ctx: &Ctx, row: &Map<String, Value>) -> Answer {
    let meta = BTreeMap::from([
        ("workspace.createdAt".to_owned(), json!(["Date"])),
        ("workspace.updatedAt".to_owned(), json!(["Date"])),
    ]);
    Answer::Value(Output::Value {
        json: json!({ "workspace": to_cloud_shape(ctx, row) }),
        meta,
    })
}

fn text<'a>(row: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    row.get(key).and_then(Value::as_str)
}

/// The project as the restore reads it: `requireLocalProject` and its repo path.
struct Project {
    repo: String,
    sparse: Option<String>,
    remote: Option<String>,
}

/// The steps under the guard. `None`: the restore is written, answer the row; `Some`: its
/// error, or `Original` with nothing written.
async fn restore_claimed(
    ctx: &Ctx,
    bridge: &Bridge,
    path: &str,
    id: &str,
    claim: &str,
    row: &Map<String, Value>,
) -> Option<Answer> {
    let kind = text(row, "type").unwrap_or_default();
    let Some(project_id) = text(row, "projectId").filter(|_| kind != "session") else {
        return Some(error(
            "BAD_REQUEST",
            "Session workspaces cannot be restored",
            path,
        ));
    };
    let wanted = project_id.to_owned();
    let project = read_db(ctx, move |c| {
        c.query_row(
            "select repo_path, sparse_checkout_paths, remote_name from projects
             where id = ?1 and deleted_at is null limit 1",
            [&wanted],
            |r| {
                Ok(Project {
                    repo: r.get(0)?,
                    sparse: r.get(1)?,
                    remote: r.get(2)?,
                })
            },
        )
        .optional()
    })
    .await;
    // The original's own errors: a project not set up here, or without a folder.
    let Some(Some(project)) = project.filter(|p| p.as_ref().is_some_and(|p| !p.repo.is_empty()))
    else {
        return Some(Answer::Original);
    };
    let worktree = text(row, "worktreePath").unwrap_or_default().to_owned();
    let branch = text(row, "branch").map(str::to_owned);
    let checkout = match &branch {
        Some(branch)
            if kind != "local"
                && super::workspace_creation::normalize(&worktree)
                    != super::workspace_creation::normalize(&project.repo) =>
        {
            Some(branch.clone())
        }
        _ => None,
    };
    let mut recreated = false;
    if let Some(branch) = checkout {
        let (wanted, branch_of, repo) =
            (project_id.to_owned(), branch.clone(), project.repo.clone());
        let live = read_db(ctx, move |c| {
            workspace_on_branch(c, &wanted, &branch_of, &repo)
        })
        .await;
        match live {
            None => return Some(Answer::Original),
            Some(Some(live)) => {
                let name = text(&live, "name").unwrap_or_default();
                let message =
                    format!("Branch \"{branch}\" is already open in workspace \"{name}\"");
                return Some(error("CONFLICT", &message, path));
            }
            Some(None) => {}
        }
        let Some(sparse) = super::project::sparse_checkout_paths(
            project.sparse.clone().map(Value::String).as_ref(),
        ) else {
            return Some(Answer::Original);
        };
        // The setup terminal runs in this host's terminal layer; a config the original reads
        // another way is its own.
        let Some(app_home) = ctx.app_home() else {
            return Some(Answer::Original);
        };
        match initial_command(&project.repo, None, project_id, &app_home) {
            Ok(Some(_)) if layer(ctx).is_none() => return Some(Answer::Original),
            Ok(_) => {}
            Err(()) => return Some(Answer::Original),
        }
        let remote = project
            .remote
            .clone()
            .unwrap_or_else(|| "origin".to_owned());
        let env = git_env(ctx, &project.repo).await;
        let task = Task {
            repo: &project.repo,
            worktree: &worktree,
            branch: &branch,
            remote: &remote,
            sparse_paths: &sparse,
        };
        let outcome = match tokio::time::timeout(TASK_TIMEOUT, restore_worktree(&env, &task)).await
        {
            Ok(outcome) => outcome,
            Err(_) => Outcome::Threw(
                "[host-worker] Task \"git/restoreWorktree\" timed out after 120000ms".to_owned(),
            ),
        };
        let params = json!({ "branch": branch, "remote": remote });
        match outcome {
            Outcome::Restored => recreated = true,
            Outcome::AlreadyRegistered => {}
            Outcome::HandBack => return Some(Answer::Original),
            Outcome::Threw(message) => return Some(error("CONFLICT", &message, path)),
            Outcome::RegisteredElsewhere(at) => {
                let message = format!("Branch \"{branch}\" is checked out at {at}");
                return Some(error("CONFLICT", &message, path));
            }
            Outcome::PathOccupied => {
                let message = format!("A folder already exists at {worktree}");
                return Some(error("CONFLICT", &message, path));
            }
            Outcome::BranchMissing => {
                let message = format!(
                    "Branch \"{branch}\" is not on this device or on {remote}. Only pushed commits can be restored."
                );
                let (shape, meta) = crate::trpc::user_error(
                    "NOT_FOUND",
                    &message,
                    path,
                    "serverError.workspaces.restoreBranchMissing",
                    params,
                );
                return Some(Answer::Error(shape, meta));
            }
            Outcome::FetchFailed => {
                let message = format!(
                    "Could not reach {remote} to look for branch \"{branch}\". Check your connection and access to {remote}, then try again."
                );
                let (shape, meta) = crate::trpc::user_error(
                    "BAD_GATEWAY",
                    &message,
                    path,
                    "serverError.workspaces.restoreFetchFailed",
                    params,
                );
                return Some(Answer::Error(shape, meta));
            }
        }
    }
    // A guard that lapsed meanwhile may have let a delete start.
    match bridge.check_destroy(id, claim).await {
        Ok(true) => {}
        Ok(false) => return Some(error("CONFLICT", BUSY, path)),
        Err(e) => {
            let message = format!("Could not check the restore guard of workspace {id}: {e:#}");
            return Some(error("INTERNAL_SERVER_ERROR", &message, path));
        }
    }
    if !unarchive(ctx, bridge, id).await {
        // After a checkout here the original would find the worktree registered and skip the
        // setup terminal, so it cannot take over.
        if recreated {
            let message = format!("Failed to restore workspace {id}: the database write failed");
            return Some(error("INTERNAL_SERVER_ERROR", &message, path));
        }
        return Some(Answer::Original);
    }
    if recreated {
        setup_terminal(ctx, id, &project.repo, project_id, &worktree).await;
    }
    None
}

/// `unarchiveLocalWorkspace`: the row live again, announced as `created`. `false` when the
/// write failed; it is idempotent, so the original can do it again.
async fn unarchive(ctx: &Ctx, bridge: &Bridge, id: &str) -> bool {
    let (wanted, now) = (id.to_owned(), super::agent_configs::now_ms());
    let written = write_db(ctx, move |tx| {
        tx.execute(
            "update workspaces set archived_at = null, archive_reason = null, updated_at = ?1
             where id = ?2 and archived_at is not null",
            rusqlite::params![now, wanted],
        )
    })
    .await;
    if written.is_none() {
        return false;
    }
    let message = Message::Workspace {
        workspace_id: id.to_owned(),
        change: WorkspaceChange::Created,
    };
    if let Err(e) = bridge.publish(&[message]).await {
        eprintln!("[workspaces.restore] the restore of {id} was not sent to the original: {e:#}");
    }
    true
}

/// `startSetupTerminalIfPresent` after a new checkout: a failure is only logged.
async fn setup_terminal(ctx: &Ctx, id: &str, repo: &str, project_id: &str, worktree: &str) {
    let (Some(layer), Some(app_home)) = (layer(ctx), ctx.app_home()) else {
        return;
    };
    let setup = initial_command(repo, Some(worktree), project_id, &app_home)
        .unwrap_or_else(|()| Some((unread_setup_command(worktree), None)));
    if let Some((command, cwd)) = setup
        && let Err(e) = start_terminal(&layer, id, command, cwd).await
    {
        eprintln!("[workspaces.restore] setup warning: Failed to start setup terminal: {e}");
    }
}

#[cfg(test)]
mod tests;
