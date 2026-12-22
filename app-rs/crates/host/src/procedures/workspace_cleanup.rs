//! `workspaceCleanup` (trpc/router/workspace-cleanup/workspace-cleanup.ts): `inspect`, and the
//! teardown that `destroy` runs (runtime/teardown/teardown.ts). `destroy` is in `destroy.rs`.

use std::path::PathBuf;
use std::time::Duration;

use rusqlite::OptionalExtension;
use serde_json::{Value, json};

use super::{Answer, Ctx, read_db};
use crate::terminal_layer::TerminalLayer;
use crate::trpc::{Call, Output};

pub(super) mod project_deletion;

/// `TEARDOWN_TIMEOUT_MS` (shared/constants.ts).
const TEARDOWN_TIMEOUT: Duration = Duration::from_secs(60);

/// `cleanupGitOps.readWorktreeState`'s worker-pool limit.
const STATE_TIMEOUT: Duration = Duration::from_secs(15);

/// The rows `isLocalCheckoutWorkspace` loads, and its verdict.
pub(super) struct Workspace {
    pub worktree: String,
    pub kind: String,
    pub project: Option<(String, String)>,
    /// The workspace's files are the project's checkout.
    pub shares_project_checkout: bool,
}

/// `isLocalCheckoutWorkspace`: a deleted project still counts. Reads the disk, so call it off
/// the async threads.
pub(super) fn workspace(
    conn: &rusqlite::Connection,
    id: &str,
) -> rusqlite::Result<Option<Workspace>> {
    let row = conn
        .query_row(
            "select w.worktree_path, w.type, p.id, p.repo_path from workspaces w
             left join projects p on p.id = w.project_id where w.id = ?1",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?
                        .zip(r.get::<_, Option<String>>(3)?),
                ))
            },
        )
        .optional()?;
    Ok(row.map(|(worktree, kind, project)| {
        let same_path = project
            .as_ref()
            .is_some_and(|(_, repo)| normalize(&worktree) == normalize(repo));
        Workspace {
            shares_project_checkout: same_path || kind == "local",
            worktree,
            kind,
            project,
        }
    }))
}

/// `realpathSync`, else `path.resolve`.
fn normalize(path: &str) -> PathBuf {
    std::fs::canonicalize(path)
        .unwrap_or_else(|_| crate::js::resolve(&std::env::current_dir().unwrap_or_default(), path))
}

/// `gitWorktreeStateTask`: uncommitted changes, and commits on no remote. A session's repo has
/// no remote, so its first commit does not count. `None` when git fails.
async fn worktree_state(worktree: &str, ignore_initial_commit: bool) -> Option<(bool, bool)> {
    // simple-git's `status()` arguments; `isClean()` is no file entry.
    let status = super::git::git(worktree, &["status", "--porcelain", "-b", "-u", "--null"])
        .await
        .ok()?;
    let has_changes = status
        .split('\0')
        .any(|entry| !entry.is_empty() && !entry.starts_with("## "));
    let unpushed = super::git::git(
        worktree,
        &["rev-list", "--count", "HEAD", "--not", "--remotes"],
    )
    .await
    .ok()
    .and_then(|count| count.trim().parse::<u64>().ok())
    .is_some_and(|count| count > u64::from(ignore_initial_commit));
    Some((has_changes, unpushed))
}

/// `workspaceCleanup.inspect`: what the delete dialog warns about. Git failures warn nothing.
pub async fn inspect(ctx: Ctx, call: Call) -> Answer {
    let Some(id) = super::workspace::input_string(&call, "workspaceId") else {
        return Answer::Original;
    };
    let Some(found) = read_db(&ctx, move |conn| workspace(conn, &id)).await else {
        return Answer::Original;
    };
    let shares = found.as_ref().is_some_and(|w| w.shares_project_checkout);
    let state = match &found {
        // Nothing on disk goes away with a local workspace.
        Some(w) if !shares => tokio::time::timeout(
            STATE_TIMEOUT,
            worktree_state(&w.worktree, w.kind == "session"),
        )
        .await
        .ok()
        .flatten(),
        _ => None,
    };
    let (has_changes, has_unpushed_commits) = state.unwrap_or_default();
    Answer::Value(Output::json(json!({
        "canDelete": true,
        "reason": null,
        "hasChanges": has_changes,
        "hasUnpushedCommits": has_unpushed_commits,
        "sharesProjectCheckout": shares,
    })))
}

/// `resolveTeardownCommand`, off the async threads: the `[archive]` command and its folder,
/// `None` for no teardown. `Err`: the config is the original's to read.
pub(super) async fn teardown_command(
    repo: String,
    worktree: String,
    project_id: String,
    app_home: String,
) -> Result<Option<(String, Option<String>)>, ()> {
    tokio::task::spawn_blocking(move || {
        super::config::teardown_command(&repo, &worktree, &project_id, &app_home)
    })
    .await
    .map_err(|_| ())?
}

/// Where a teardown runs: `runTeardown`'s options.
pub(super) struct Teardown {
    pub workspace_id: String,
    pub worktree: String,
    pub repo: String,
    pub project_id: String,
    pub app_home: String,
    pub timeout: Duration,
}

/// `runTeardown`: the workspace's `[archive]` commands in a hidden terminal, as a
/// `TeardownResult`. `Err`: the config is the original's to read.
pub(super) async fn run_teardown(layer: &TerminalLayer, t: Teardown) -> Result<Value, ()> {
    let Some(command) = teardown_command(t.repo, t.worktree, t.project_id, t.app_home).await?
    else {
        return Ok(json!({ "status": "skipped" }));
    };
    Ok(run_teardown_command(layer, t.workspace_id, command, t.timeout).await)
}

/// `runTeardown` with its command resolved: the command in a hidden terminal, as a
/// `TeardownResult`.
pub(super) async fn run_teardown_command(
    layer: &TerminalLayer,
    workspace_id: String,
    (initial_command, cwd): (String, Option<String>),
    timeout: Duration,
) -> Value {
    let timeout_ms = u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX);
    let ran = match crate::js::random_uuid() {
        Some(terminal_id) => {
            crate::terminal_api::run(
                layer,
                crate::terminal_api::Run {
                    terminal_id,
                    workspace_id,
                    initial_command,
                    cwd,
                    timeout_ms,
                },
            )
            .await
        }
        None => json!({ "kind": "TERMINAL_START_FAILED", "error": "no terminal id" }),
    };
    teardown_result(&ran, timeout_ms)
}

/// The `rustTerminals().run` branch of `runTeardown`.
fn teardown_result(ran: &Value, timeout_ms: u64) -> Value {
    if ran.get("kind").is_some() {
        let error = ran["error"].as_str().unwrap_or_default();
        return json!({
            "status": "failed",
            "exitCode": null,
            "signal": null,
            "timedOut": false,
            "outputTail": format!("Failed to start teardown session: {error}"),
        });
    }
    let output = ran["output"].as_str().unwrap_or_default();
    let timed_out = ran["timedOut"].as_bool().unwrap_or(false);
    let tail = if timed_out {
        format!("{output}\n[teardown timed out after {timeout_ms}ms]\n")
    } else {
        output.to_owned()
    };
    if ran["exitCode"] == 0 && !timed_out {
        let mut ok = json!({ "status": "ok" });
        if !tail.is_empty() {
            ok["output"] = json!(tail);
        }
        return ok;
    }
    json!({
        "status": "failed",
        "exitCode": ran["exitCode"],
        "signal": ran["signal"],
        "timedOut": timed_out,
        "outputTail": tail,
    })
}

mod destroy;
pub(super) mod ops;
pub(super) mod reconcile;

pub use destroy::{delete, destroy};

#[cfg(test)]
mod tests;
