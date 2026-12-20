//! `workspaceCleanup.destroy` and `workspace.delete` (`destroyWorkspace`, workspace-cleanup.ts):
//! the delete saga, under a claim on the original's own delete and restore guard (6-4e-3b-3).
//!
//! Everything that can hand the call to the original runs before the archive: the claim, the
//! naming wait, the rows, the teardown command and the host's worktree folder. From the archive
//! on, every failure un-archives the workspace where the original does, and the claim is
//! checked again before the files go.

use std::path::Path;
use std::sync::Arc;

use rusqlite::OptionalExtension;
use serde_json::{Value, json};

use super::ops::{self, Deleted, ProjectRoot};
use super::{TEARDOWN_TIMEOUT, Workspace, run_teardown_command, teardown_command, workspace};
use crate::bridge::{Bridge, CANCEL_NAMING_TIMEOUT, Message, WorkspaceChange};
use crate::procedures::{Answer, Ctx, input, read_db, write_db};
use crate::terminal_layer::TerminalLayer;
use crate::trpc::{Call, Output, procedure_error};

/// `teardownMode`.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    /// A failed script refuses the delete, so the user can retry without it.
    Blocking,
    /// A failed script is a warning: nobody is there to ask.
    BestEffort,
    Skip,
}

#[derive(Debug, PartialEq)]
struct Input {
    workspace_id: String,
    delete_branch: bool,
    force: bool,
    teardown: Mode,
    /// The startup reconcile: only a row that is still archived is deleted.
    resume: bool,
}

/// `destroy`'s zod input; `None` is what zod refuses, for the original to answer.
fn destroy_input(call: &Call) -> Option<Input> {
    let input = input::object(call)?;
    let flag = |key| input.get(key).map_or(Some(false), Value::as_bool);
    Some(Input {
        workspace_id: input.get("workspaceId")?.as_str()?.to_owned(),
        delete_branch: flag("deleteBranch")?,
        force: flag("force")?,
        teardown: if flag("skipTeardown")? {
            Mode::Skip
        } else {
            Mode::Blocking
        },
        resume: false,
    })
}

/// `workspace.delete`: the CLI's delete, with nobody to ask about dirty files or a failed script.
fn delete_input(call: &Call) -> Option<Input> {
    let input = input::object(call)?;
    Some(Input {
        workspace_id: input.get("id")?.as_str()?.to_owned(),
        delete_branch: false,
        force: true,
        teardown: Mode::BestEffort,
        resume: false,
    })
}

pub async fn destroy(ctx: Ctx, call: Call) -> Answer {
    match destroy_input(&call) {
        Some(input) => run(ctx, &call.path, input).await,
        None => Answer::Original,
    }
}

pub async fn delete(ctx: Ctx, call: Call) -> Answer {
    match delete_input(&call) {
        Some(input) => run(ctx, &call.path, input).await,
        None => Answer::Original,
    }
}

/// The startup reconcile's call (`runArchivedWorkspaceReconcile`): the branch is kept, dirty
/// files refuse the delete and un-archive the row, and a failed teardown is a warning. The row
/// is already archived, so the archive step writes nothing.
pub(super) async fn resume(ctx: Ctx, workspace_id: String) -> Answer {
    let input = Input {
        workspace_id,
        delete_branch: false,
        force: false,
        teardown: Mode::BestEffort,
        resume: true,
    };
    run(ctx, "workspaceCleanup.destroy", input).await
}

/// Why the startup reconcile left a row alone once it held the claim.
pub(super) const RESUME_LIVE_AGAIN: &str = "not resumed: row is live again";

/// A thrown `TRPCError`, with the cause the original's `errorFormatter` puts in `data`.
#[derive(Debug)]
struct Failure {
    code: &'static str,
    message: String,
    cause: Option<(&'static str, Box<Value>)>,
    /// The other holder of the claim owns the tombstone now: it is not un-archived.
    keep_archived: bool,
}

impl Failure {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            cause: None,
            keep_archived: false,
        }
    }

    fn internal(message: String) -> Self {
        Self::new("INTERNAL_SERVER_ERROR", message)
    }

    fn with_cause(mut self, key: &'static str, value: Value) -> Self {
        self.cause = Some((key, Box::new(value)));
        self
    }

    fn answer(self, path: &str) -> Answer {
        let (mut shape, mut meta) = procedure_error(self.code, &self.message, path);
        if let Some((key, value)) = self.cause {
            shape["data"][key] = *value;
            meta.remove(&format!("data.{key}"));
        }
        Answer::Error(shape, meta)
    }
}

/// The rows the saga works from, read after the naming job has stopped.
struct Rows {
    found: Option<Workspace>,
    name: String,
    branch: Option<String>,
    reason: &'static str,
    /// The row exists and is archived.
    archived: bool,
    /// The project's name and its own worktree folder.
    project: Option<(String, Option<String>)>,
    /// The host's worktree folder; `None` when there is no settings row yet.
    host_base_dir: Option<Option<String>>,
}

fn rows(conn: &rusqlite::Connection, id: &str) -> rusqlite::Result<Rows> {
    let found = workspace(conn, id)?;
    let extra = conn
        .query_row(
            "select w.name, w.branch, w.pull_request_id, p.name, p.worktree_base_dir,
                    w.archived_at is not null
               from workspaces w left join projects p on p.id = w.project_id where w.id = ?1",
            [id],
            |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, bool>(5)?,
                ))
            },
        )
        .optional()?;
    let (name, branch, pull_request, project_name, project_base, archived) =
        extra.unwrap_or_default();
    let project = found
        .as_ref()
        .and_then(|w| w.project.as_ref())
        .map(|_| (project_name.unwrap_or_default(), project_base));
    Ok(Rows {
        reason: ops::archive_reason(conn, pull_request.as_deref()),
        host_base_dir: ops::host_worktree_base_dir(conn)?,
        found,
        name: name.unwrap_or_default(),
        branch,
        archived,
        project,
    })
}

/// What the saga needs from this host, all known before it claims the workspace.
struct Host {
    bridge: Bridge,
    layer: Arc<TerminalLayer>,
    app_home: String,
    home: String,
}

/// The original's guard, claimed under `claim` for the whole run; released on every way out.
async fn run(ctx: Ctx, path: &str, input: Input) -> Answer {
    let Some(bridge) = ctx.bridge.clone() else {
        return Answer::Original;
    };
    let (Some(layer), Some(app_home), Some(home), Some(claim)) = (
        bridge.terminals_ready().await,
        ctx.app_home(),
        ctx.home.clone(),
        crate::js::random_uuid(),
    ) else {
        return Answer::Original;
    };
    let id = input.workspace_id.clone();
    match bridge.claim_destroy(&id, &claim).await {
        Ok(Ok(())) => {}
        Ok(Err(busy)) => {
            return Failure::new("CONFLICT", busy.message())
                .with_cause("deleteInProgress", json!({ "kind": "DELETE_IN_PROGRESS" }))
                .answer(path);
        }
        Err(error) => {
            // The claim may have been taken with its answer lost: free it before handing over.
            eprintln!(
                "[workspace-cleanup] could not claim {id}, the original deletes it: {error:#}"
            );
            release(&bridge, &id, &claim).await;
            return Answer::Original;
        }
    }
    let host = Host {
        bridge,
        layer,
        app_home,
        home,
    };
    let answer = claimed(&ctx, &host, &claim, input).await;
    release(&host.bridge, &id, &claim).await;
    match answer {
        Some(Ok(value)) => Answer::Value(Output::json(value)),
        Some(Err(failure)) => failure.answer(path),
        None => Answer::Original,
    }
}

async fn release(bridge: &Bridge, id: &str, claim: &str) {
    if let Err(error) = bridge.release_destroy(id, claim).await {
        eprintln!(
            "[workspace-cleanup] the delete claim on {id} was not released, it lapses: {error:#}"
        );
    }
}

/// What a check of the claim found.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Hold {
    /// Still ours, and renewed: the steps after it get a fresh ten minutes.
    Held,
    /// The original says it is not ours: a lapse, a restart, or another holder.
    Lost,
    /// The original did not answer: nobody knows who holds it.
    Unknown,
}

/// Checks the claim before a step that cannot be undone, and renews it when it holds.
async fn hold(bridge: &Bridge, id: &str, claim: &str) -> Hold {
    match bridge.check_destroy(id, claim).await {
        Ok(false) => return Hold::Lost,
        Err(_) => return Hold::Unknown,
        Ok(true) => {}
    }
    // The same claim id is claimed again and its lapse starts over.
    match bridge.claim_destroy(id, claim).await {
        Ok(Ok(())) => Hold::Held,
        Ok(Err(_)) => Hold::Lost,
        Err(_) => Hold::Unknown,
    }
}

/// The claim before a step whose failure un-archives: lost, the tombstone is the other
/// holder's (or the startup reconciler's) and stays; unanswered, it is un-archived.
async fn ensure_held(host: &Host, id: &str, claim: &str) -> Result<(), Failure> {
    match hold(&host.bridge, id, claim).await {
        Hold::Held => Ok(()),
        found => Err(Failure {
            keep_archived: found == Hold::Lost,
            ..Failure::internal(format!(
                "The delete of workspace {id} stopped before removing its files: another delete or restore may have taken it over. Try again."
            ))
        }),
    }
}

/// `runDestroy` with the claim held. `None` hands the call to the original, only before the
/// archive.
async fn claimed(
    ctx: &Ctx,
    host: &Host,
    claim: &str,
    input: Input,
) -> Option<Result<Value, Failure>> {
    let id = input.workspace_id.clone();
    let cancel = Message::CancelNaming {
        workspace_id: id.clone(),
    };
    if let Err(error) = host
        .bridge
        .publish_once(&[cancel], CANCEL_NAMING_TIMEOUT)
        .await
    {
        eprintln!(
            "[workspace-cleanup] naming for {id} was not cancelled, the original deletes it: {error:#}"
        );
        return None;
    }
    let read_id = id.clone();
    let rows = read_db(ctx, move |conn| rows(conn, &read_id)).await?;
    // Read with the claim held: a delete or restore the original ran before it may have made
    // the row live again, and a resumed delete must not archive it anew.
    if input.resume && !rows.archived {
        return Some(Err(Failure::new("CONFLICT", RESUME_LIVE_AGAIN)));
    }
    let local = rows.found.as_ref();
    let shares = local.is_some_and(|w| w.shares_project_checkout);
    let project = local.and_then(|w| w.project.clone());

    // Resolved now: a config the original reads differently must reach it before the archive.
    let teardown = match (local, &project) {
        (Some(w), Some((project_id, repo))) if input.teardown != Mode::Skip && !shares => {
            teardown_command(
                repo.clone(),
                w.worktree.clone(),
                project_id.clone(),
                host.app_home.clone(),
            )
            .await
            .ok()?
        }
        _ => None,
    };
    // `getHostWorktreeBaseDir` inserts the settings row when there is none: the original's.
    let base_dir = match &rows.project {
        Some((_, Some(own))) => Some(own.clone()),
        Some((_, None)) if !shares => rows.host_base_dir.clone()?,
        _ => None,
    };
    if hold(&host.bridge, &id, claim).await != Hold::Held {
        return None;
    }

    let marked = local.is_some();
    if marked {
        archive(ctx, &host.bridge, &id, rows.reason).await?;
    }
    let destroyed =
        destroy_after_archive(ctx, host, claim, &input, &rows, teardown, base_dir).await;
    if marked && destroyed.as_ref().is_err_and(|f| !f.keep_archived) {
        unarchive(ctx, &host.bridge, &id).await;
    }
    Some(destroyed)
}

/// `archiveLocalWorkspace`: the tombstone, then the original's `deleted` side effects. `None`
/// when nothing was written.
async fn archive(ctx: &Ctx, bridge: &Bridge, id: &str, reason: &'static str) -> Option<()> {
    let write_id = id.to_owned();
    let exists = write_db(ctx, move |tx| {
        let now = crate::procedures::agent_configs::now_ms();
        tx.execute(
            "update workspaces set archived_at = ?1, archive_reason = ?2, updated_at = ?1
              where id = ?3 and archived_at is null",
            rusqlite::params![now, reason, write_id],
        )?;
        exists(tx, &write_id)
    })
    .await?;
    if exists {
        let deleted = Message::Workspace {
            workspace_id: id.to_owned(),
            change: WorkspaceChange::Deleted,
        };
        if let Err(error) = bridge.publish(&[deleted]).await {
            eprintln!("[workspace-cleanup] the archive of {id} was not reported: {error:#}");
        }
    }
    Some(())
}

/// `unarchiveLocalWorkspace`: the workspace is live and can be deleted again.
async fn unarchive(ctx: &Ctx, bridge: &Bridge, id: &str) {
    let write_id = id.to_owned();
    let exists = write_db(ctx, move |tx| {
        let now = crate::procedures::agent_configs::now_ms();
        tx.execute(
            "update workspaces set archived_at = null, archive_reason = null, updated_at = ?1
              where id = ?2 and archived_at is not null",
            rusqlite::params![now, write_id],
        )?;
        exists(tx, &write_id)
    })
    .await;
    match exists {
        Some(true) => {
            let created = Message::Workspace {
                workspace_id: id.to_owned(),
                change: WorkspaceChange::Created,
            };
            if let Err(error) = bridge.publish(&[created]).await {
                eprintln!("[workspace-cleanup] the restore of {id} was not reported: {error:#}");
            }
        }
        Some(false) => {}
        None => eprintln!("[workspace-cleanup] {id} stays archived: the restore was not written"),
    }
}

fn exists(conn: &rusqlite::Connection, id: &str) -> rusqlite::Result<bool> {
    conn.query_row("select 1 from workspaces where id = ?1", [id], |_| Ok(()))
        .optional()
        .map(|row| row.is_some())
}

/// `isMissingPath`, off the async threads. A stat error the original throws on reads as present,
/// so the step that follows fails on the path itself.
async fn missing(path: &str, follow: bool) -> bool {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        let path = Path::new(&path);
        if follow {
            crate::js::is_missing_path(path)
        } else {
            crate::js::is_missing_entry(path)
        }
    })
    .await
    .ok()
    .flatten()
    .unwrap_or(false)
}

/// `runDestroy` from step 1 on, and `runDestroyPhases`. An `Err` un-archives the workspace,
/// unless the claim was lost to another holder.
async fn destroy_after_archive(
    ctx: &Ctx,
    host: &Host,
    claim: &str,
    input: &Input,
    rows: &Rows,
    teardown: Option<(String, Option<String>)>,
    base_dir: Option<String>,
) -> Result<Value, Failure> {
    let id = input.workspace_id.as_str();
    let local = rows.found.as_ref();
    let shares = local.is_some_and(|w| w.shares_project_checkout);
    let project = local.and_then(|w| w.project.clone());
    let mut warnings: Vec<String> = Vec::new();

    // Step 1: preflight.
    if let Some(w) = local
        && !input.force
        && !shares
        && (project.is_some() || w.kind == "session")
    {
        match tokio::time::timeout(
            super::STATE_TIMEOUT,
            super::worktree_state(&w.worktree, false),
        )
        .await
        {
            Ok(Some((true, _))) => {
                return Err(Failure::new("CONFLICT", "Worktree has uncommitted changes"));
            }
            // Status cannot be read (a missing folder): step 3b handles it.
            Ok(_) => {}
            Err(_) => {
                let late = ops::timed_out("git/worktreeState", super::STATE_TIMEOUT, None);
                return Err(Failure::internal(format!(
                    "Couldn't verify worktree state at {}: {late}",
                    w.worktree
                )));
            }
        }
    }

    // Step 2: teardown, resolved before the archive.
    if let Some(command) = teardown {
        let result =
            run_teardown_command(&host.layer, id.to_owned(), command, TEARDOWN_TIMEOUT).await;
        if result["status"] == "failed" {
            if input.teardown == Mode::Blocking {
                return Err(
                    Failure::new("PRECONDITION_FAILED", "Teardown script failed").with_cause(
                        "teardownFailure",
                        json!({
                            "kind": "TEARDOWN_FAILED",
                            "exitCode": result["exitCode"],
                            "signal": result["signal"],
                            "timedOut": result["timedOut"],
                            "outputTail": result["outputTail"],
                        }),
                    ),
                );
            }
            warnings.push(ops::teardown_warning(&result));
        }
    }

    // Step 3a: terminals and chats.
    let (_, failed) = host.layer.terminals.dispose_workspace(id).await;
    if failed > 0 {
        warnings.push(format!("{failed} terminal(s) may still be running"));
    }
    if let Err(error) = host.bridge.close_chats(id).await {
        warnings.push(format!("Failed to stop chat sessions: {error}"));
    }
    // After the original's close, which also closes the Rust chats it knows: no lock is held
    // while it calls back into this host.
    if let Some(native) = host.bridge.native_chat() {
        let closed = tokio::time::timeout(NATIVE_CLOSE_TIMEOUT, native.close_workspace(id)).await;
        match closed {
            Ok(Ok(())) => {}
            Ok(Err(error)) => warnings.push(format!("Failed to stop chat sessions: {error}")),
            Err(_) => warnings.push("Failed to stop chat sessions: timed out".into()),
        }
    }

    // Step 3b: the files.
    let project_root = |project_id: &str| ProjectRoot {
        project_id: project_id.to_owned(),
        project_name: rows.project.clone().unwrap_or_default().0,
        base_dir: base_dir.clone(),
        app_home: host.app_home.clone(),
    };
    let mut worktree_removed = false;
    let mut branch_deleted = false;
    let mut repo_env = None;
    match local {
        _ if shares => {}
        Some(w) if w.kind == "session" => {
            worktree_removed = missing(&w.worktree, false).await;
            if !worktree_removed {
                ensure_held(host, id, claim).await?;
                match ops::remove_inside_sessions_root(&w.worktree, &host.app_home).await {
                    Deleted::Removed => worktree_removed = true,
                    Deleted::OutsideRoot => warnings.push(format!(
                        "Skipped folder removal at {}: not inside the managed sessions root",
                        w.worktree
                    )),
                    Deleted::Failed(error) => {
                        return Err(Failure::internal(format!(
                            "Failed to remove session folder at {}: {error}",
                            w.worktree
                        )));
                    }
                }
            }
        }
        Some(w) if project.is_none() => {
            worktree_removed = missing(&w.worktree, false).await;
            if !worktree_removed {
                warnings.push(format!(
                    "Skipped worktree removal at {}: project metadata is missing",
                    w.worktree
                ));
            }
        }
        _ => {}
    }
    if let (Some(w), Some((project_id, repo)), false) = (local, &project, shares) {
        worktree_removed = missing(&w.worktree, false).await;
        let repo_missing = missing(repo, true).await;
        if repo_missing && !worktree_removed {
            // No repository to run `git worktree remove` in: delete the folder under the root
            // guard.
            ensure_held(host, id, claim).await?;
            match ops::remove_inside_project_root(&w.worktree, project_root(project_id)).await {
                Deleted::Removed => worktree_removed = true,
                Deleted::OutsideRoot => warnings.push(format!(
                    "Skipped worktree removal at {}: project repo at {repo} is missing and the folder is outside the managed worktrees root",
                    w.worktree
                )),
                Deleted::Failed(error) => {
                    return Err(Failure::internal(format!(
                        "Failed to remove worktree at {}: {error}",
                        w.worktree
                    )));
                }
            }
        } else if !repo_missing {
            repo_env = Some(crate::git_env::for_repo(repo).await);
        }

        if let Some(env) = &repo_env {
            ensure_held(host, id, claim).await?;
            let removed = ops::remove_worktree(env, repo, &w.worktree, true)
                .await
                .map_err(|error| {
                    Failure::internal(format!(
                        "Failed to verify worktree removal at {}: {error}",
                        w.worktree
                    ))
                })?;
            if removed.still_registered {
                let detail = removed
                    .remove_error
                    .map(|e| format!(": {e}"))
                    .unwrap_or_default();
                return Err(Failure::internal(format!(
                    "Failed to remove worktree at {}{detail}",
                    w.worktree
                )));
            }
            if !missing(&w.worktree, false).await {
                // Unregistered is not removed: git can drop the registration and still fail
                // partway through the delete.
                ensure_held(host, id, claim).await?;
                match ops::remove_tree_inside_project_root(&w.worktree, project_root(project_id))
                    .await
                {
                    Deleted::Removed => {}
                    Deleted::OutsideRoot => warnings.push(format!(
                        "Worktree at {} is no longer registered with git, but its folder is outside the managed worktrees root and was left on disk",
                        w.worktree
                    )),
                    Deleted::Failed(error) => {
                        let git = removed
                            .remove_error
                            .map(|e| format!(" (git worktree remove: {e})"))
                            .unwrap_or_default();
                        return Err(Failure::internal(format!(
                            "Worktree at {} is no longer registered with git, but its folder could not be removed: {error}{git}",
                            w.worktree
                        )));
                    }
                }
            }
            worktree_removed = missing(&w.worktree, false).await;
        }
    }

    // Step 4: the branch, after the commit point: a failure is a warning.
    // An empty branch is none, as the original's truthy check reads it.
    let branch = rows.branch.as_deref().filter(|b| !b.is_empty());
    if let (Some(env), Some((_, repo)), Some(branch), true) =
        (&repo_env, &project, branch, input.delete_branch)
    {
        let deleted = match hold(&host.bridge, id, claim).await {
            Hold::Held => ops::delete_branch(env, repo, branch).await.map(|_| ()),
            _ => Err("the delete claim on the workspace was lost".to_owned()),
        };
        match deleted {
            Ok(()) => branch_deleted = true,
            Err(error) => warnings.push(format!("Failed to delete branch {branch}: {error}")),
        }
    }

    // Step 5: caches, and the dev app profile last.
    if local.is_some() {
        host.layer.ports.invalidate_labels(Some(id));
        let app_data = ops::app_data_dir(&host.home);
        ops::remove_dev_app_profile(app_data.clone(), Some(id.to_owned()), None).await;
        let (share_id, name) = (id.to_owned(), rows.name.clone());
        let shared = read_db(ctx, move |conn| {
            Ok(ops::shares_profile_with_live_workspace(
                conn, &share_id, &name,
            ))
        })
        .await
        .unwrap_or(true);
        if !shared {
            ops::remove_dev_app_profile(app_data, None, Some(rows.name.clone())).await;
        }
    }

    Ok(json!({
        "success": true,
        "cloudDeleted": false,
        "found": local.is_some(),
        "worktreeRemoved": worktree_removed,
        "branchDeleted": branch_deleted,
        "warnings": warnings,
    }))
}

/// How long the chats this host runs get to stop; past it the delete goes on with a warning.
const NATIVE_CLOSE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

#[cfg(test)]
mod tests;
