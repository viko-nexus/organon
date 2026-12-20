//! The startup reconcile of interrupted deletes (runtime/archived-workspace-reconcile.ts,
//! 6-4e-3c-2). The destroy saga archives the row first, so a crash mid-teardown leaves an
//! archived row whose worktree is still on disk. The delete resumes with best-effort teardown and
//! never with force: uncommitted files block it and un-archive the row. A folder that may not be
//! that worktree any more (made after the delete, on another branch, or unreadable) is left
//! alone. Behind `ORGANON_NEXT_WORKSPACE_CLEANUP=1`.

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use rusqlite::OptionalExtension;

use super::super::{Answer, Ctx, read_db};

/// An archived workspace whose delete may have been interrupted.
#[derive(Debug, Clone, PartialEq)]
struct Tombstone {
    id: String,
    worktree_path: String,
    branch: String,
    archived_at: i64,
}

/// The archived workspaces of projects that are not soft-deleted (those keep their worktrees for
/// a restore), with a branch: a workspace without git shares its project folder. And the paths
/// live workspaces use.
fn tombstones(conn: &rusqlite::Connection) -> rusqlite::Result<(Vec<Tombstone>, HashSet<String>)> {
    let archived = conn
        .prepare(
            "select w.id, w.worktree_path, w.branch, w.archived_at from workspaces w
               left join projects p on p.id = w.project_id
              where w.archived_at is not null and p.deleted_at is null and w.branch is not null",
        )?
        .query_map([], |r| {
            Ok(Tombstone {
                id: r.get(0)?,
                worktree_path: r.get(1)?,
                branch: r.get(2)?,
                archived_at: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let live = conn
        .prepare("select worktree_path from workspaces where archived_at is null")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<HashSet<String>>>()?;
    Ok((archived, live))
}

/// `selectStranded`: the worktree still exists and no live row owns its path. A tombstone's
/// path can be reused by a re-created workspace on the same branch; touching it would destroy a
/// healthy worktree.
fn select_stranded(
    archived: Vec<Tombstone>,
    live: &HashSet<String>,
    exists: impl Fn(&str) -> bool,
) -> Vec<Tombstone> {
    archived
        .into_iter()
        .filter(|row| !live.contains(&row.worktree_path) && exists(&row.worktree_path))
        .collect()
}

/// `isSameWorktree`: made before the archive and still on the row's branch. Any read error is
/// "not the same".
fn is_same_worktree(row: &Tombstone) -> bool {
    let created_ms = std::fs::metadata(&row.worktree_path)
        .and_then(|meta| meta.created())
        .ok()
        .and_then(|created| created.duration_since(UNIX_EPOCH).ok())
        .map(|since| since.as_secs_f64() * 1000.0);
    match created_ms {
        Some(created) if created <= row.archived_at as f64 => {
            read_checked_out_branch(Path::new(&row.worktree_path))
                .is_ok_and(|branch| branch.as_deref() == Some(row.branch.as_str()))
        }
        _ => false,
    }
}

/// `readCheckedOutBranch`: HEAD read from disk, no git process, so a cold start cannot time out.
/// `None` for a detached HEAD or a `.git` file without a pointer.
fn read_checked_out_branch(worktree: &Path) -> std::io::Result<Option<String>> {
    let dot_git = worktree.join(".git");
    let mut git_dir = dot_git.clone();
    if std::fs::metadata(&dot_git)?.is_file() {
        let text = String::from_utf8_lossy(&std::fs::read(&dot_git)?).into_owned();
        // `/^gitdir: (.+)$/m`: the first line, in JS's line terminators, with a pointer.
        let pointer = text
            .split(['\n', '\r', '\u{2028}', '\u{2029}'])
            .find_map(|line| line.strip_prefix("gitdir: ").filter(|p| !p.is_empty()));
        let Some(pointer) = pointer else {
            return Ok(None);
        };
        git_dir = crate::js::resolve(worktree, pointer);
    }
    let head = String::from_utf8_lossy(&std::fs::read(git_dir.join("HEAD"))?).into_owned();
    Ok(head
        .trim()
        .strip_prefix("ref: refs/heads/")
        .map(str::to_owned))
}

/// The tombstones to resume, each with its `isSameWorktree` verdict. Reads the disk.
fn stranded(conn: &rusqlite::Connection) -> rusqlite::Result<Vec<(Tombstone, bool)>> {
    let (archived, live) = tombstones(conn)?;
    Ok(
        select_stranded(archived, &live, |path| Path::new(path).exists())
            .into_iter()
            .map(|row| {
                let same = is_same_worktree(&row);
                (row, same)
            })
            .collect(),
    )
}

/// A live workspace that claimed this path since the snapshot.
fn live_owner(conn: &rusqlite::Connection, path: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "select 1 from workspaces where archived_at is null and worktree_path = ?1",
        [path],
        |_| Ok(()),
    )
    .optional()
    .map(|row| row.is_some())
}

/// `runArchivedWorkspaceReconcile`: the interrupted deletes resumed; `None` when the database
/// was not read.
async fn resume_interrupted(ctx: &Ctx) -> Option<usize> {
    let rows = read_db(ctx, stranded).await?;
    let mut resumed = 0;
    for (row, same) in rows {
        let (id, path) = (row.id.clone(), row.worktree_path.clone());
        if !same {
            eprintln!(
                "[archived-workspace-reconcile] left a reused or unreadable folder alone: {id} at {path}"
            );
            continue;
        }
        // Re-checked at destroy time: a workspace re-created on the same branch can claim this
        // path between the snapshot and now, and another delete may have finished it.
        let owner_path = path.clone();
        match read_db(ctx, move |conn| live_owner(conn, &owner_path)).await {
            Some(false) => {}
            Some(true) => continue,
            None => {
                eprintln!(
                    "[archived-workspace-reconcile] {id} skipped: its path's owner was not read"
                );
                continue;
            }
        }
        if !Path::new(&path).exists() {
            continue;
        }
        match super::destroy::resume(ctx.clone(), id.clone()).await {
            Answer::Value(_) => resumed += 1,
            Answer::Error(shape, _) if shape["message"] == super::destroy::RESUME_LIVE_AGAIN => {
                eprintln!(
                    "[archived-workspace-reconcile] {id} at {path}: {}",
                    super::destroy::RESUME_LIVE_AGAIN
                )
            }
            Answer::Error(shape, _) => eprintln!(
                "[archived-workspace-reconcile] failed to finish interrupted delete of {id} at {path}: {}",
                shape["message"]
            ),
            Answer::Original => eprintln!(
                "[archived-workspace-reconcile] interrupted delete of {id} at {path} not resumed: this host cannot run it"
            ),
        }
    }
    Some(resumed)
}

/// Once, after the original answers, as host-service does at startup. Runs only while this host
/// answers `workspaceCleanup.destroy`; the original must not reconcile then (6-4e-3d). Until
/// then both may run: the shared delete guard lets only one delete a workspace at a time.
pub(crate) async fn run(ctx: Ctx) {
    if ctx.bridge.is_none() || !ctx.next_workspace_cleanup || ctx.db_path.is_none() {
        return;
    }
    while ctx.original_version().is_none() {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    match resume_interrupted(&ctx).await {
        Some(0) => {}
        Some(resumed) => {
            println!("[archived-workspace-reconcile] finished {resumed} interrupted delete(s)")
        }
        None => eprintln!("[archived-workspace-reconcile] failed: the database was not read"),
    }
}

#[cfg(test)]
mod tests;
