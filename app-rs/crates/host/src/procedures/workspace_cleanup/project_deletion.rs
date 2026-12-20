//! `project.remove` and `project.purge`, and the purge sweep (projects/project-deletion.ts,
//! 6-4e-3c): a soft delete that archives the project's live workspaces and stops them, and the
//! permanent delete of a soft-deleted project. Behind `ORGANON_NEXT_WORKSPACE_CLEANUP=1`.

use std::time::Duration;

use rusqlite::{OptionalExtension, params};
use serde_json::json;

use super::super::{Answer, Caller, Ctx, read_db, write_db};
use super::{TEARDOWN_TIMEOUT, Teardown, run_teardown};
use crate::bridge::{Bridge, Change, Message, WorkspaceChange};
use crate::terminal_layer::TerminalLayer;
use crate::trpc::{Call, Output, procedure_error};

/// `PROJECT_RESTORE_WINDOW_MS`: thirty days.
const RESTORE_WINDOW_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// `PROJECT_PURGE_INTERVAL_MS`: six hours.
const PURGE_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// The original runs its first sweep after its startup work; waiting keeps the two apart.
const FIRST_SWEEP_DELAY: Duration = Duration::from_secs(60);

/// What `softDeleteProject` reads before it writes.
struct Live {
    repo_path: String,
    deleted: bool,
    /// The live workspaces, with the teardown each needs (`stopWorkspace`).
    workspaces: Vec<(String, Option<Teardown>)>,
}

/// `project.remove` (`softDeleteProject`): the project and its live workspaces are archived
/// (reason `deleted`, one timestamp, which `restore` matches), each workspace is announced as
/// deleted and the project too, then every workspace runs its teardown and its terminals stop;
/// a failure there is only logged. Worktrees stay on disk. `{ success: true, repoPath }`, with
/// `null` for an unknown project; an already deleted one answers its path and does nothing.
/// The original answers when this host has no bridge or terminal layer, the app home is
/// unknown, the database fails, a teardown config is the original's to read, or the live
/// workspaces changed after their configs were checked; nothing is written then.
pub(crate) async fn remove(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    let Some(bridge) = ctx.bridge.clone() else {
        return Answer::Original;
    };
    let Some(project_id) = super::super::project::uuid_input(&call, "projectId") else {
        return Answer::Original;
    };
    let (Some(layer), Some(app_home)) = (bridge.terminals_ready().await, ctx.app_home()) else {
        return Answer::Original;
    };
    let id = project_id.clone();
    let read = read_db(&ctx, move |conn| live(conn, &id, &app_home)).await;
    let live = match read {
        None => return Answer::Original,
        Some(None) => return removed(None),
        Some(Some(live)) => live,
    };
    if live.deleted {
        return removed(Some(&live.repo_path));
    }
    // A config the original reads differently hands the call back while nothing is written.
    let teardowns: Vec<_> = live
        .workspaces
        .iter()
        .filter_map(|(_, t)| t.as_ref())
        .map(|t| {
            (
                t.repo.clone(),
                t.worktree.clone(),
                t.project_id.clone(),
                t.app_home.clone(),
            )
        })
        .collect();
    let readable = tokio::task::spawn_blocking(move || {
        teardowns.iter().all(|(repo, worktree, project, home)| {
            super::super::config::teardown_command(repo, worktree, project, home).is_ok()
        })
    })
    .await;
    if !readable.is_ok_and(|ok| ok) {
        return Answer::Original;
    }
    let now = super::super::agent_configs::now_ms();
    let id = project_id.clone();
    let mut checked: Vec<String> = live.workspaces.iter().map(|(w, _)| w.clone()).collect();
    checked.sort();
    let user = caller.user_id;
    let wrote = write_db(&ctx, move |tx| {
        let deleted: Option<Option<i64>> = tx
            .query_row(
                "select deleted_at from projects where id = ?1",
                [&id],
                |r| r.get(0),
            )
            .optional()?;
        if deleted.is_none_or(|at| at.is_some()) {
            return Ok(Some(false));
        }
        let mut current: Vec<String> = tx
            .prepare("select id from workspaces where project_id = ?1 and archived_at is null")?
            .query_map([&id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        current.sort();
        if current != checked {
            return Ok(None);
        }
        tx.execute(
            "update projects set deleted_at = ?1, deleted_by_user_id = ?2, updated_at = ?1
             where id = ?3",
            params![now, user, id],
        )?;
        tx.execute(
            "update workspaces set archived_at = ?1, archive_reason = 'deleted', updated_at = ?1
             where project_id = ?2 and archived_at is null",
            params![now, id],
        )?;
        Ok(Some(true))
    })
    .await;
    match wrote {
        // A workspace came or went since the read: nothing was written.
        None | Some(None) => return Answer::Original,
        // Deleted, or gone, since the read.
        Some(Some(false)) => return removed(Some(&live.repo_path)),
        Some(Some(true)) => {}
    }
    let mut messages: Vec<Message> = live
        .workspaces
        .iter()
        .map(|(workspace_id, _)| Message::Workspace {
            workspace_id: workspace_id.clone(),
            change: WorkspaceChange::Deleted,
        })
        .collect();
    messages.push(Message::Project {
        project_id: project_id.clone(),
        change: Change::Deleted,
    });
    if let Err(error) = bridge.publish(&messages).await {
        eprintln!(
            "[project-deletion] project {project_id} was not reported to the original: {error:#}"
        );
    }
    futures_util::future::join_all(
        live.workspaces
            .into_iter()
            .map(|(workspace_id, teardown)| stop_workspace(&layer, workspace_id, teardown)),
    )
    .await;
    removed(Some(&live.repo_path))
}

fn removed(repo_path: Option<&str>) -> Answer {
    Answer::Value(Output::json(
        json!({ "success": true, "repoPath": repo_path }),
    ))
}

/// The project, and its live workspaces with what `isLocalCheckoutWorkspace` says of each.
/// Reads the disk.
fn live(conn: &rusqlite::Connection, id: &str, app_home: &str) -> rusqlite::Result<Option<Live>> {
    let project: Option<(String, Option<i64>)> = conn
        .query_row(
            "select repo_path, deleted_at from projects where id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((repo_path, deleted_at)) = project else {
        return Ok(None);
    };
    let mut workspaces = Vec::new();
    if deleted_at.is_none() {
        let ids: Vec<String> = conn
            .prepare("select id from workspaces where project_id = ?1 and archived_at is null")?
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for workspace_id in ids {
            let teardown = super::workspace(conn, &workspace_id)?.and_then(|w| {
                let (project_id, repo) = w.project?;
                (!w.shares_project_checkout).then(|| Teardown {
                    workspace_id: workspace_id.clone(),
                    worktree: w.worktree,
                    repo,
                    project_id,
                    app_home: app_home.to_owned(),
                    timeout: TEARDOWN_TIMEOUT,
                })
            });
            workspaces.push((workspace_id, teardown));
        }
    }
    Ok(Some(Live {
        repo_path,
        deleted: deleted_at.is_some(),
        workspaces,
    }))
}

/// `stopWorkspace`: the teardown, then the workspace's terminals. Failures are only logged.
async fn stop_workspace(layer: &TerminalLayer, workspace_id: String, teardown: Option<Teardown>) {
    if let Some(teardown) = teardown {
        let ran = run_teardown(layer, teardown).await;
        if !ran.as_ref().is_ok_and(|r| r["status"] != "failed") {
            eprintln!("[project-deletion] teardown failed for workspace {workspace_id}: {ran:?}");
        }
    }
    let (_, failed) = layer.terminals.dispose_workspace(&workspace_id).await;
    if failed > 0 {
        eprintln!(
            "[project-deletion] terminals may still be running in workspace {workspace_id}: {failed} failed"
        );
    }
}

/// `project.purge` (`purgeDeletedProject`): a soft-deleted project deleted for good now.
/// Anything else is refused with the original's PRECONDITION_FAILED. `{ success: true }`.
pub(crate) async fn purge(ctx: Ctx, call: Call) -> Answer {
    let Some(bridge) = ctx.bridge.clone() else {
        return Answer::Original;
    };
    let Some(project_id) = super::super::project::uuid_input(&call, "projectId") else {
        return Answer::Original;
    };
    let id = project_id.clone();
    let project = read_db(&ctx, move |conn| {
        conn.query_row(
            "select repo_path, deleted_at from projects where id = ?1",
            [&id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?)),
        )
        .optional()
    })
    .await;
    let (repo_path, deleted_at) = match project {
        None => return Answer::Original,
        Some(Some((repo_path, Some(deleted_at)))) => (repo_path, deleted_at),
        Some(_) => {
            let (shape, meta) = procedure_error(
                "PRECONDITION_FAILED",
                "Only a deleted project can be deleted permanently",
                &call.path,
            );
            return Answer::Error(shape, meta);
        }
    };
    match purge_project(&ctx, &bridge, &project_id, &repo_path, deleted_at).await {
        Ok(()) => Answer::Value(Output::json(json!({ "success": true }))),
        Err(Failed::Unread) => Answer::Original,
        // Git may have removed worktrees already: the original must not run it again.
        Err(Failed::Unwritten) => {
            let (shape, meta) = procedure_error(
                "INTERNAL_SERVER_ERROR",
                "The project could not be deleted from the host database",
                &call.path,
            );
            Answer::Error(shape, meta)
        }
    }
}

/// Why a purge stopped.
#[derive(Debug, PartialEq)]
enum Failed {
    /// Before anything was done: the workspaces could not be read.
    Unread,
    /// After the git step: the rows could not be deleted.
    Unwritten,
}

/// `purgeProject`: each worktree of the project that is not its checkout and is on disk goes
/// through `git worktree remove` without force, so git keeps a dirty one, and the repository
/// is never touched; then the project's workspaces, the project and its tag folder settings
/// are deleted, and the scope's tag folders announced. A project restored meanwhile is kept.
async fn purge_project(
    ctx: &Ctx,
    bridge: &Bridge,
    project_id: &str,
    repo_path: &str,
    deleted_at: i64,
) -> Result<(), Failed> {
    let (id, repo) = (project_id.to_owned(), repo_path.to_owned());
    let worktrees = read_db(ctx, move |conn| {
        // Not in the original: a folder a live project's workspace also uses is left alone.
        let rows: Vec<String> = conn
            .prepare(
                "select worktree_path from workspaces
                 where project_id = ?1 and type != 'local' and worktree_path != ?2
                   and worktree_path not in (
                     select w.worktree_path from workspaces w
                       join projects p on p.id = w.project_id
                      where w.archived_at is null and p.deleted_at is null)",
            )?
            .query_map(params![id, repo], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows
            .into_iter()
            .filter(|path| std::path::Path::new(path).exists())
            .collect::<Vec<_>>())
    })
    .await
    .ok_or(Failed::Unread)?;
    if !worktrees.is_empty() {
        let env = crate::git_env::for_repo(repo_path).await;
        for worktree in &worktrees {
            match super::ops::remove_worktree(&env, repo_path, worktree, false).await {
                Ok(removed) if removed.still_registered => eprintln!(
                    "[project-deletion] left worktree on disk for project {project_id}: {worktree} ({:?})",
                    removed.remove_error
                ),
                Ok(_) => {}
                // The original's `try` ends the loop at the first failed task.
                Err(error) => {
                    eprintln!(
                        "[project-deletion] left worktrees on disk for project {project_id}: {error}"
                    );
                    break;
                }
            }
        }
    }
    let id = project_id.to_owned();
    let deleted = write_db(ctx, move |tx| {
        let still: Option<Option<i64>> = tx
            .query_row(
                "select deleted_at from projects where id = ?1",
                [&id],
                |r| r.get(0),
            )
            .optional()?;
        if still.is_some_and(|at| at != Some(deleted_at)) {
            return Ok(false);
        }
        tx.execute("delete from workspaces where project_id = ?1", [&id])?;
        tx.execute("delete from projects where id = ?1", [&id])?;
        tx.execute("delete from tag_folder_settings where scope = ?1", [&id])?;
        Ok(true)
    })
    .await
    .ok_or(Failed::Unwritten)?;
    if !deleted {
        eprintln!("[project-deletion] project {project_id} was restored during its purge: kept");
        return Ok(());
    }
    let message = Message::TagFolders {
        scope: project_id.to_owned(),
        user_id: None,
    };
    if let Err(error) = bridge.publish(&[message]).await {
        eprintln!("[project-deletion] tag folders of {project_id} were not reported: {error:#}");
    }
    Ok(())
}

/// `purgeExpiredProjects`: every project deleted longer ago than the restore window, purged.
/// The number found; `None` when they could not be read.
async fn purge_expired(ctx: &Ctx, bridge: &Bridge, now: i64) -> Option<usize> {
    let expired = read_db(ctx, move |conn| {
        conn.prepare("select id, repo_path, deleted_at from projects where deleted_at < ?1")?
            .query_map([now - RESTORE_WINDOW_MS], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
    })
    .await?;
    for (id, repo, deleted_at) in &expired {
        if let Err(failed) = purge_project(ctx, bridge, id, repo, *deleted_at).await {
            eprintln!("[project-deletion] project {id} could not be purged: {failed:?}");
        }
    }
    Some(expired.len())
}

/// The purge sweep: once the original has migrated the database and run its startup work,
/// then every six hours, as host-service's `projectPurgeTimer`. Runs only while this host
/// answers `project.purge`; the original must not sweep then (6-4e-3d).
pub(crate) async fn sweep(ctx: Ctx) {
    let Some(bridge) = ctx.bridge.clone() else {
        return;
    };
    if !ctx.next_workspace_cleanup || ctx.db_path.is_none() {
        return;
    }
    while ctx.original_version().is_none() {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    tokio::time::sleep(FIRST_SWEEP_DELAY).await;
    loop {
        let (round_ctx, round_bridge) = (ctx.clone(), bridge.clone());
        // Its own task, so a panic in one round does not end the sweep.
        let round = tokio::spawn(async move {
            let now = super::super::agent_configs::now_ms();
            purge_expired(&round_ctx, &round_bridge, now).await
        });
        match round.await {
            Ok(Some(_)) => {}
            Ok(None) => {
                eprintln!("[project-deletion] project purge failed: the database was not read")
            }
            Err(error) => eprintln!("[project-deletion] project purge failed: {error}"),
        }
        tokio::time::sleep(PURGE_INTERVAL).await;
    }
}

#[cfg(test)]
mod tests;
