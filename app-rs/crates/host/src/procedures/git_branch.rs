//! `git` branch writes (trpc/router/git/git.ts, wave 3d second part): `checkoutBranch` and
//! `renameBranch`.
//!
//! Both first cancel the workspace's naming job and wait for a branch rename it is committing
//! (`cancelAndWaitWorkspaceTitleCommit`). The job lives in the original's memory, so the bridge
//! does it (`cancelNaming`); when that fails, the call goes to the original, which cancels the
//! job itself. Cancelling twice changes nothing.
//!
//! `checkoutBranch` runs `gitCheckoutBranchTask`. Reading the status, the worktrees and the refs
//! changes nothing, so a failure there goes to the original; once the fetch or the switch has
//! run, the answer is given here. `renameBranch` hands a failed `branch --list` to the original;
//! once `ls-remote` has reached the remote, a failed `branch -m` is answered here.

use std::time::Duration;

use rusqlite::{OptionalExtension, params};
use serde_json::{Map, Value, json};

use super::git::{parse_status, worktree};
use super::git_remote::{NETWORK_LIMIT, branch_name, git_failure, known_branches, timed_out};
use super::git_write::{Failure, failure_answer, input, mark, run};
use super::workspace_creation::{normalize, parse_worktrees};
use super::{Answer, Ctx, read_db, write_db};
use crate::bridge::{Bridge, CANCEL_NAMING_TIMEOUT, Message, WorkspaceChange};
use crate::git_env::Env;
use crate::trpc::{Call, Output, procedure_error};

/// `cancelAndWaitWorkspaceTitleCommit` through the bridge; false when it was not done.
async fn cancel_naming(bridge: &Bridge, workspace_id: &str) -> bool {
    let message = Message::CancelNaming {
        workspace_id: workspace_id.to_owned(),
    };
    match bridge.publish_once(&[message], CANCEL_NAMING_TIMEOUT).await {
        Ok(()) => true,
        Err(error) => {
            eprintln!(
                "[front-door] naming for {workspace_id} was not cancelled, so the original takes the call: {error:#}"
            );
            false
        }
    }
}

/// What `gitCheckoutBranchTask` refuses with, and `CHECKOUT_REFUSALS` answers.
#[derive(Debug, PartialEq)]
enum Refusal {
    Dirty,
    HeldElsewhere,
    FetchFailed,
    NotFound,
}

impl Refusal {
    fn answer(&self, branch: &str, path: &str) -> Answer {
        let (code, message) = match self {
            Self::Dirty => (
                "PRECONDITION_FAILED",
                "Commit or discard the changes in this workspace first.".to_owned(),
            ),
            Self::HeldElsewhere => (
                "CONFLICT",
                format!("{branch} is checked out in another workspace."),
            ),
            Self::FetchFailed => (
                "INTERNAL_SERVER_ERROR",
                format!("Could not fetch {branch} from origin."),
            ),
            Self::NotFound => (
                "NOT_FOUND",
                format!("No branch {branch} here or on origin."),
            ),
        };
        let (shape, meta) = procedure_error(code, &message, path);
        Answer::Error(shape, meta)
    }
}

#[derive(Debug, PartialEq)]
enum Checkout {
    Done,
    Refused(Refusal),
    /// Reading the status, the worktrees or the refs failed: nothing was written.
    Unstarted,
    TimedOut,
}

/// `gitCheckoutBranchTask` within `limit`.
async fn checkout_in(root: &str, env: &Env, branch: &str, limit: Duration) -> Checkout {
    let task = async {
        let Ok(raw) = run(env, root, &["status", "--porcelain", "-b", "-u", "--null"]).await else {
            return Checkout::Unstarted;
        };
        if !parse_status(&raw).files.is_empty() {
            return Checkout::Refused(Refusal::Dirty);
        }
        let Ok(list) = run(env, root, &["worktree", "list", "--porcelain"]).await else {
            return Checkout::Unstarted;
        };
        let holder = parse_worktrees(&list)
            .into_iter()
            .find(|w| w.branch.as_deref() == Some(branch));
        if holder.is_some_and(|h| normalize(&h.path) != normalize(root)) {
            return Checkout::Refused(Refusal::HeldElsewhere);
        }
        let Ok(known) = known_branches(env, root).await else {
            return Checkout::Unstarted;
        };
        if !known.iter().any(|k| k == branch)
            && let Err(text) = run(env, root, &["fetch", "origin", branch]).await
            && !text.to_lowercase().contains("couldn't find remote ref")
        {
            return Checkout::Refused(Refusal::FetchFailed);
        }
        if run(env, root, &["switch", branch]).await.is_err() {
            return Checkout::Refused(Refusal::NotFound);
        }
        Checkout::Done
    };
    tokio::time::timeout(limit, task)
        .await
        .unwrap_or(Checkout::TimedOut)
}

/// `updateLocalWorkspace(ctx, id, { branch })`: the row's branch and `updatedAt`; false when
/// there is no row.
async fn record_branch(ctx: &Ctx, workspace_id: String, branch: String) -> Option<bool> {
    let now = super::agent_configs::now_ms();
    write_db(ctx, move |tx| {
        let changed = tx.execute(
            "update \"workspaces\" set \"branch\" = ?1, \"updated_at\" = ?2 where \"workspaces\".\"id\" = ?3",
            params![branch, now, workspace_id],
        )?;
        Ok(changed > 0)
    })
    .await
}

/// What the original runs after its row write: the naming job learns the user chose the
/// branch, `workspace:changed`, then `invalidateStatus`. No row, no write: the mark only.
fn after_checkout(workspace_id: &str, recorded: bool) -> Vec<Message> {
    let id = || workspace_id.to_owned();
    let mut messages = Vec::new();
    if recorded {
        messages.push(Message::BranchChosen { workspace_id: id() });
        messages.push(Message::Workspace {
            workspace_id: id(),
            change: WorkspaceChange::Updated,
        });
    }
    messages.push(Message::GitStatus { workspace_id: id() });
    messages
}

/// A string input git can take as an argument; `None` for the original.
fn argument(input: &Map<String, Value>, key: &str) -> Option<String> {
    let value = input.get(key)?.as_str()?;
    (!value.contains('\0')).then(|| value.to_owned())
}

pub async fn checkout_branch(ctx: Ctx, call: Call) -> Answer {
    let Some((input, id, bridge)) = input(&ctx, &call) else {
        return Answer::Original;
    };
    let Some(branch) = input
        .get("branch")
        .and_then(branch_name)
        .filter(|b| !b.contains('\0'))
    else {
        return Answer::Original;
    };
    let Some(root) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    if !cancel_naming(&bridge, &id).await {
        return Answer::Original;
    }
    let env = crate::git_env::for_repo(&root).await;
    match checkout_in(&root, &env, &branch, NETWORK_LIMIT).await {
        Checkout::Done => {}
        Checkout::Refused(refusal) => return refusal.answer(&branch, &call.path),
        Checkout::Unstarted => return Answer::Original,
        Checkout::TimedOut => return git_failure(timed_out("checkoutBranch"), &call.path),
    }
    // Not recorded: the original runs the task again on the branch it is now on, which
    // fetches nothing and switches to itself, then writes the row. Files written in between
    // make it refuse the dirty tree instead, with HEAD already moved: the original's own
    // failed row write after the switch leaves the same state.
    let Some(recorded) = record_branch(&ctx, id.clone(), branch.clone()).await else {
        return Answer::Original;
    };
    if let Err(error) = bridge.publish(&after_checkout(&id, recorded)).await {
        eprintln!("[front-door] checkout of {id} was not reported to the original: {error:#}");
    }
    Answer::Value(Output::json(json!({ "branch": branch })))
}

/// The workspace row's branch; `None` when the database cannot be read.
async fn row_branch(ctx: &Ctx, workspace_id: String) -> Option<Option<String>> {
    read_db(ctx, move |conn| {
        conn.query_row(
            "select \"branch\" from \"workspaces\" where \"workspaces\".\"id\" = ?1 limit 1",
            [&workspace_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .map(Option::flatten)
    })
    .await
}

pub async fn rename_branch(ctx: Ctx, call: Call) -> Answer {
    let Some((input, id, bridge)) = input(&ctx, &call) else {
        return Answer::Original;
    };
    let (Some(old_name), Some(new_name)) =
        (argument(&input, "oldName"), argument(&input, "newName"))
    else {
        return Answer::Original;
    };
    let Some(root) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    if !cancel_naming(&bridge, &id).await {
        return Answer::Original;
    }
    let env = crate::git_env::for_repo(&root).await;
    let Ok(listed) = run(&env, &root, &["branch", "--list", &old_name]).await else {
        return Answer::Original;
    };
    // Background naming may have renamed the branch after the caller read it; then the row
    // holds the branch the workspace has now.
    let old_name = if crate::js::trim(&listed).is_empty() {
        let Some(branch) = row_branch(&ctx, id.clone()).await else {
            return Answer::Original;
        };
        branch.unwrap_or(old_name)
    } else {
        old_name
    };
    // A failed `ls-remote` (no remote, say) leaves the rename to go ahead.
    let pushed = run(&env, &root, &["ls-remote", "--heads", "origin", &old_name])
        .await
        .is_ok_and(|out| !crate::js::trim(&out).is_empty());
    if pushed {
        let (shape, meta) = procedure_error(
            "PRECONDITION_FAILED",
            "Cannot rename a branch that has been pushed to remote",
            &call.path,
        );
        return Answer::Error(shape, meta);
    }
    if let Err(text) = run(&env, &root, &["branch", "-m", &old_name, &new_name]).await {
        return failure_answer(Failure::Git(text), &call.path);
    }
    mark(&bridge, id).await;
    Answer::Value(Output::json(json!({ "name": new_name })))
}

#[cfg(test)]
mod tests {
    use super::super::git_write::tests::{repo, test_env};
    use super::*;
    use axum::http::StatusCode;

    fn git(root: &str, args: &[&str]) -> std::io::Result<String> {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }

    fn head(root: &str) -> std::io::Result<String> {
        git(root, &["rev-parse", "--abbrev-ref", "HEAD"])
    }

    /// A repository on `main` with a bare origin that holds `main` and `remote-only`, and a
    /// local branch `local`. The origin is in a folder of its own, removed with it.
    fn with_origin() -> std::io::Result<([tempfile::TempDir; 2], String, String)> {
        let (dir, root) = repo()?;
        let side = tempfile::tempdir()?;
        let origin = format!("{}/origin.git", side.path().display());
        git(&root, &["init", "-q", "--bare", &origin])?;
        git(&root, &["remote", "add", "origin", &origin])?;
        git(&root, &["push", "-q", "origin", "main"])?;
        git(&origin, &["branch", "remote-only", "main"])?;
        git(&root, &["branch", "local"])?;
        Ok(([dir, side], root, origin))
    }

    #[tokio::test]
    async fn a_checkout_runs_as_the_worker_task_does() -> std::io::Result<()> {
        let (_dirs, root, origin) = with_origin()?;
        let dir = std::path::Path::new(&root);
        let env = test_env();
        let limit = Duration::from_secs(20);
        let checkout = |b: &'static str| checkout_in(&root, &env, b, limit);

        assert_eq!(checkout("local").await, Checkout::Done);
        assert_eq!(head(&root)?, "local");
        // Fetched from origin first, then created as a tracking branch.
        assert_eq!(checkout("remote-only").await, Checkout::Done);
        assert_eq!(head(&root)?, "remote-only");
        assert_eq!(
            git(&root, &["rev-parse", "--abbrev-ref", "@{upstream}"])?,
            "origin/remote-only"
        );
        // The branch it is on already.
        assert_eq!(checkout("remote-only").await, Checkout::Done);
        assert_eq!(checkout("nope").await, Checkout::Refused(Refusal::NotFound));

        std::fs::write(dir.join("untracked.txt"), "u")?;
        assert_eq!(checkout("main").await, Checkout::Refused(Refusal::Dirty));
        std::fs::remove_file(dir.join("untracked.txt"))?;

        let other = format!("{origin}-other");
        git(&root, &["worktree", "add", "-q", &other, "local"])?;
        assert_eq!(
            checkout("local").await,
            Checkout::Refused(Refusal::HeldElsewhere)
        );

        std::fs::remove_dir_all(&origin)?;
        assert_eq!(
            checkout("gone").await,
            Checkout::Refused(Refusal::FetchFailed)
        );
        // A known branch is not fetched, so a missing origin does not matter.
        assert_eq!(checkout("main").await, Checkout::Done);

        std::fs::write(format!("{root}/.git/index.lock"), "")?;
        assert_eq!(
            checkout("remote-only").await,
            Checkout::Refused(Refusal::NotFound)
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_slow_fetch_times_out() -> std::io::Result<()> {
        let (_dir, root, _origin) = with_origin()?;
        let mut env = test_env();
        env.insert("GIT_SSH_COMMAND".into(), "sleep 5 #".into());
        git(
            &root,
            &["remote", "set-url", "origin", "ssh://example.test/r.git"],
        )?;
        let timed = checkout_in(&root, &env, "late", Duration::from_millis(300)).await;
        assert_eq!(timed, Checkout::TimedOut);
        Ok(())
    }

    #[test]
    fn refusals_answer_as_checkout_refusals_does() {
        let answer = |r: Refusal| match r.answer("feat", "git.checkoutBranch") {
            Answer::Error(shape, _) => (
                shape["data"]["code"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                shape["message"].as_str().unwrap_or_default().to_owned(),
            ),
            _ => (String::new(), String::new()),
        };
        assert_eq!(
            answer(Refusal::Dirty),
            (
                "PRECONDITION_FAILED".into(),
                "Commit or discard the changes in this workspace first.".into()
            )
        );
        assert_eq!(
            answer(Refusal::HeldElsewhere),
            (
                "CONFLICT".into(),
                "feat is checked out in another workspace.".into()
            )
        );
        assert_eq!(
            answer(Refusal::FetchFailed),
            (
                "INTERNAL_SERVER_ERROR".into(),
                "Could not fetch feat from origin.".into()
            )
        );
        assert_eq!(
            answer(Refusal::NotFound),
            (
                "NOT_FOUND".into(),
                "No branch feat here or on origin.".into()
            )
        );
    }

    #[test]
    fn a_checkout_reports_what_updatelocalworkspace_sends() {
        let kinds = |messages: Vec<Message>| {
            serde_json::to_value(messages)
                .map(|v| v.as_array().cloned().unwrap_or_default())
                .unwrap_or_default()
                .iter()
                .map(|m| m["kind"].as_str().unwrap_or_default().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            kinds(after_checkout("w", true)),
            ["branchChosen", "workspace", "gitStatus"]
        );
        assert_eq!(kinds(after_checkout("w", false)), ["gitStatus"]);
    }

    /// A host database with the workspace `w1` on `root`, and a context with a bridge.
    async fn host(
        root: &str,
        bridge: StatusCode,
    ) -> anyhow::Result<(tempfile::TempDir, Ctx, crate::bridge::testing::Seen)> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("host.db");
        let conn = rusqlite::Connection::open(&path)?;
        conn.execute_batch(
            "create table workspaces (id text primary key, project_id text,
                worktree_path text not null, branch text, head_sha text, upstream_owner text,
                upstream_repo text, upstream_branch text, pull_request_id text,
                suppressed_pull_request_id text, name text not null default '',
                type text not null default 'worktree', task_id text, created_by_user_id text,
                created_at integer not null, updated_at integer not null default 0,
                last_activity_at integer, archived_at integer, archive_reason text);",
        )?;
        conn.execute(
            "insert into workspaces (id, project_id, worktree_path, branch, created_at)
             values ('w1', 'p1', ?1, 'main', 1)",
            [root],
        )?;
        drop(conn);
        let (base, seen) = crate::bridge::testing::server(bridge).await;
        let path = path.to_string_lossy().into_owned();
        let mut ctx = super::super::tests::ctx(&[("HOST_DB_PATH", &path)]);
        ctx.bridge = Some(Bridge::new(&base, "s".into(), reqwest::Client::new()));
        Ok((dir, ctx, seen))
    }

    fn call(path: &str, input: Value) -> Call {
        Call {
            path: path.into(),
            input: Some(json!({ "json": input })),
        }
    }

    fn sent(seen: &crate::bridge::testing::Seen) -> Vec<Value> {
        seen.lock()
            .map(|s| s.iter().map(|(_, body)| body["messages"].clone()).collect())
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn a_checkout_cancels_naming_then_records_the_branch() -> anyhow::Result<()> {
        let (_repo, root, _origin) = with_origin()?;
        let (_db, ctx, seen) = host(&root, StatusCode::OK).await?;
        let input = json!({ "workspaceId": "w1", "branch": "local" });
        let answer = checkout_branch(ctx.clone(), call("git.checkoutBranch", input)).await;
        let Answer::Value(output) = answer else {
            panic!("not answered");
        };
        assert_eq!(output.json_value(), json!({ "branch": "local" }));
        assert_eq!(head(&root)?, "local");
        let conn = rusqlite::Connection::open(ctx.db_path.clone().unwrap_or_default())?;
        let (branch, updated): (String, i64) = conn.query_row(
            "select branch, updated_at from workspaces where id = 'w1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        assert_eq!(branch, "local");
        assert!(updated > 0);
        assert_eq!(
            sent(&seen),
            [
                json!([{ "kind": "cancelNaming", "workspaceId": "w1" }]),
                json!([
                    { "kind": "branchChosen", "workspaceId": "w1" },
                    { "kind": "workspace", "workspaceId": "w1", "change": "updated" },
                    { "kind": "gitStatus", "workspaceId": "w1" },
                ]),
            ]
        );
        Ok(())
    }

    #[tokio::test]
    async fn without_the_cancel_the_original_takes_the_call() -> anyhow::Result<()> {
        let (_repo, root, _origin) = with_origin()?;
        let (_db, ctx, seen) = host(&root, StatusCode::BAD_REQUEST).await?;
        let checkout = json!({ "workspaceId": "w1", "branch": "local" });
        let rename = json!({ "workspaceId": "w1", "oldName": "local", "newName": "x" });
        assert!(matches!(
            checkout_branch(ctx.clone(), call("git.checkoutBranch", checkout)).await,
            Answer::Original
        ));
        assert!(matches!(
            rename_branch(ctx.clone(), call("git.renameBranch", rename)).await,
            Answer::Original
        ));
        assert_eq!(head(&root)?, "main");
        assert_eq!(git(&root, &["branch", "--list", "local"])?, "local");
        assert_eq!(sent(&seen).len(), 2);
        Ok(())
    }

    #[tokio::test]
    async fn a_rename_runs_as_the_original_does() -> anyhow::Result<()> {
        let (_repo, root, origin) = with_origin()?;
        let (_db, ctx, seen) = host(&root, StatusCode::OK).await?;
        let rename = |old: &str, new: &str| {
            let input = json!({ "workspaceId": "w1", "oldName": old, "newName": new });
            rename_branch(ctx.clone(), call("git.renameBranch", input))
        };
        let message = |answer: Answer| match answer {
            Answer::Error(shape, _) => (
                shape["data"]["code"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                shape["message"].as_str().unwrap_or_default().to_owned(),
            ),
            Answer::Value(output) => ("value".into(), output.json_value().to_string()),
            Answer::Original => ("original".into(), String::new()),
        };
        // `main` is on origin.
        assert_eq!(
            message(rename("main", "trunk").await),
            (
                "PRECONDITION_FAILED".into(),
                "Cannot rename a branch that has been pushed to remote".into()
            )
        );
        assert_eq!(
            message(rename("local", "renamed").await),
            ("value".into(), json!({ "name": "renamed" }).to_string())
        );
        assert_eq!(git(&root, &["branch", "--list", "renamed"])?, "renamed");
        // The caller's name is gone: the row's branch is renamed instead.
        git(&root, &["checkout", "-q", "-b", "named"])?;
        let conn = rusqlite::Connection::open(ctx.db_path.clone().unwrap_or_default())?;
        conn.execute("update workspaces set branch = 'named' where id = 'w1'", [])?;
        assert_eq!(
            message(rename("stale", "fresh").await).0,
            "value".to_owned()
        );
        assert_eq!(head(&root)?, "fresh");
        // git refuses: answered with its text.
        let (code, text) = message(rename("renamed", "fresh").await);
        assert_eq!(code, "INTERNAL_SERVER_ERROR");
        assert!(text.contains("already exists"), "{text}");
        // No origin: ls-remote fails and the rename goes ahead.
        std::fs::remove_dir_all(&origin)?;
        assert_eq!(message(rename("main", "trunk").await).0, "value".to_owned());
        assert_eq!(git(&root, &["branch", "--list", "trunk"])?, "trunk");
        let kinds: Vec<Value> = sent(&seen);
        assert_eq!(
            kinds[0],
            json!([{ "kind": "cancelNaming", "workspaceId": "w1" }])
        );
        assert_eq!(
            kinds[2],
            json!([{ "kind": "gitStatus", "workspaceId": "w1" }])
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_failed_read_after_the_cancel_goes_to_the_original() -> anyhow::Result<()> {
        // A folder with a branch on its row but no repository: `git status` fails.
        let folder = tempfile::tempdir()?;
        let root = folder.path().to_string_lossy().into_owned();
        let (_db, ctx, seen) = host(&root, StatusCode::OK).await?;
        let input = json!({ "workspaceId": "w1", "branch": "local" });
        assert!(matches!(
            checkout_branch(ctx.clone(), call("git.checkoutBranch", input)).await,
            Answer::Original
        ));
        assert_eq!(
            sent(&seen),
            [json!([{ "kind": "cancelNaming", "workspaceId": "w1" }])]
        );
        Ok(())
    }

    #[tokio::test]
    async fn input_the_schema_refuses_goes_to_the_original() -> anyhow::Result<()> {
        let (_repo, root, _origin) = with_origin()?;
        let (_db, ctx, seen) = host(&root, StatusCode::OK).await?;
        for (path, input) in [
            (
                "git.checkoutBranch",
                json!({ "workspaceId": "w1", "branch": "-b" }),
            ),
            (
                "git.checkoutBranch",
                json!({ "workspaceId": "w1", "branch": "" }),
            ),
            ("git.checkoutBranch", json!({ "workspaceId": "w1" })),
            (
                "git.checkoutBranch",
                json!({ "workspaceId": "nope", "branch": "local" }),
            ),
            (
                "git.renameBranch",
                json!({ "workspaceId": "w1", "oldName": "local" }),
            ),
            (
                "git.renameBranch",
                json!({ "workspaceId": "w1", "oldName": 1, "newName": "x" }),
            ),
            (
                "git.renameBranch",
                json!({ "workspaceId": "w1", "oldName": "a\u{0}b", "newName": "x" }),
            ),
        ] {
            let answer = if path == "git.checkoutBranch" {
                checkout_branch(ctx.clone(), call(path, input.clone())).await
            } else {
                rename_branch(ctx.clone(), call(path, input.clone())).await
            };
            assert!(matches!(answer, Answer::Original), "{input}");
        }
        assert!(sent(&seen).is_empty());
        Ok(())
    }
}
