use std::path::Path;

use serde_json::{Value, json};

use super::*;

pub(super) fn git(dir: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs")
        .status;
    assert!(status.success(), "git {args:?}");
}

/// A repository with one commit and no remote.
pub(super) fn repo(dir: &Path) {
    std::fs::create_dir_all(dir).expect("dir");
    git(dir, &["init", "-q", "-b", "main"]);
    std::fs::write(dir.join("a.txt"), "a").expect("write");
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", "first"]);
}

/// A host database with project `p1` on `repo` and the given workspaces.
fn host(root: &Path, repo: &Path, rows: &[(&str, Option<&str>, &Path, &str)]) -> Ctx {
    let path = root.join("host.db");
    let conn = rusqlite::Connection::open(&path).expect("db");
    conn.execute_batch(
        "create table projects (id text primary key, repo_path text not null);
         create table workspaces (id text primary key, project_id text,
             worktree_path text not null, type text not null default 'worktree');",
    )
    .expect("schema");
    conn.execute(
        "insert into projects values ('p1', ?1)",
        [repo.to_string_lossy()],
    )
    .expect("project");
    for (id, project, worktree, kind) in rows {
        conn.execute(
            "insert into workspaces values (?1, ?2, ?3, ?4)",
            rusqlite::params![id, project, worktree.to_string_lossy(), kind],
        )
        .expect("workspace");
    }
    let path = path.to_string_lossy().into_owned();
    super::super::tests::ctx(&[("HOST_DB_PATH", &path)])
}

async fn inspected(ctx: &Ctx, id: &str) -> Value {
    let call = Call {
        path: "workspaceCleanup.inspect".into(),
        input: Some(json!({ "json": { "workspaceId": id } })),
    };
    let Answer::Value(output) = inspect(ctx.clone(), call).await else {
        panic!("not answered");
    };
    output.json_value()
}

fn state(changes: bool, unpushed: bool, shares: bool) -> Value {
    json!({
        "canDelete": true,
        "reason": null,
        "hasChanges": changes,
        "hasUnpushedCommits": unpushed,
        "sharesProjectCheckout": shares,
    })
}

#[tokio::test]
async fn inspect_warns_about_work_that_the_delete_loses() {
    let dir = tempfile::tempdir().expect("tempdir");
    let main = dir.path().join("main");
    repo(&main);
    let wt = dir.path().join("wt");
    repo(&wt);
    std::fs::write(wt.join("new.txt"), "n").expect("write");
    let session = dir.path().join("session");
    repo(&session);
    let ctx = host(
        dir.path(),
        &main,
        &[
            ("wt", Some("p1"), &wt, "worktree"),
            ("session", None, &session, "session"),
            (
                "same",
                Some("p1"),
                &dir.path().join("main/../main"),
                "worktree",
            ),
            ("local", Some("p1"), &wt, "local"),
            ("gone", Some("p1"), &dir.path().join("gone"), "worktree"),
        ],
    );
    // An untracked file, and a commit on no remote.
    assert_eq!(inspected(&ctx, "wt").await, state(true, true, false));
    // A session's first commit is its baseline.
    assert_eq!(inspected(&ctx, "session").await, state(false, false, false));
    // The project's own checkout, by path or by type: nothing on disk goes away.
    assert_eq!(inspected(&ctx, "same").await, state(false, false, true));
    assert_eq!(inspected(&ctx, "local").await, state(false, false, true));
    // Git fails, or there is no such workspace: no warning.
    assert_eq!(inspected(&ctx, "gone").await, state(false, false, false));
    assert_eq!(inspected(&ctx, "nope").await, state(false, false, false));
}

#[tokio::test]
async fn inspect_input_zod_refuses_goes_to_the_original() {
    let dir = tempfile::tempdir().expect("tempdir");
    let ctx = host(dir.path(), dir.path(), &[]);
    let call = Call {
        path: "workspaceCleanup.inspect".into(),
        input: Some(json!({ "json": { "workspaceId": 1 } })),
    };
    assert!(matches!(inspect(ctx, call).await, Answer::Original));
}

#[test]
fn teardown_command_prefers_the_workspace_config() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (repo, wt, home) = (
        dir.path().join("repo"),
        dir.path().join("wt"),
        dir.path().join("home"),
    );
    for d in [&repo, &wt, &home] {
        std::fs::create_dir_all(d.join(".organon")).expect("dir");
    }
    let s = |p: &Path| p.to_string_lossy().into_owned();
    let command = || super::super::config::teardown_command(&s(&repo), &s(&wt), "p1", &s(&home));
    assert_eq!(command(), Ok(None));
    // `teardown.sh` in the main checkout, then the workspace's own.
    std::fs::write(repo.join(".organon/teardown.sh"), "").expect("write");
    let script = |root: &Path| {
        let path = s(&root.join(".organon/teardown.sh"));
        format!("exec bash -c 'bash '\\''{path}'\\'''")
    };
    assert_eq!(command(), Ok(Some((script(&repo), None))));
    std::fs::write(wt.join(".organon/teardown.sh"), "").expect("write");
    assert_eq!(command(), Ok(Some((script(&wt), None))));
    // No worktree path is no worktree, not the host's folder.
    assert_eq!(
        super::super::config::teardown_command(&s(&repo), "", "p1", &s(&home)),
        Ok(Some((script(&repo), None)))
    );
    // v1 commands, the workspace's over the repository's.
    std::fs::write(repo.join(".organon/config.json"), r#"{"teardown":["a"]}"#).expect("write");
    std::fs::write(
        wt.join(".organon/config.json"),
        r#"{"teardown":["b","c's"]}"#,
    )
    .expect("write");
    assert_eq!(
        command(),
        Ok(Some(("exec bash -c 'b && c'\\''s'".into(), None)))
    );
    // The workspace's local overlay wraps them.
    std::fs::write(
        wt.join(".organon/config.local.json"),
        r#"{"teardown":{"before":["x"]}}"#,
    )
    .expect("write");
    assert_eq!(
        command(),
        Ok(Some(("exec bash -c 'x && b && c'\\''s'".into(), None)))
    );
    // config.toml wins over v1, the workspace's first.
    std::fs::write(
        repo.join(".organon/config.toml"),
        "[archive]\nrun = [\"r\"]\n",
    )
    .expect("write");
    assert_eq!(command(), Ok(Some(("exec bash -c 'r'".into(), None))));
    std::fs::write(
        wt.join(".organon/config.toml"),
        "[archive]\nrun = [\"w\"]\n",
    )
    .expect("write");
    assert_eq!(command(), Ok(Some(("exec bash -c 'w'".into(), None))));
    // A config the original calls invalid is its call.
    std::fs::write(wt.join(".organon/config.toml"), "[archive\n").expect("write");
    assert_eq!(command(), Err(()));
}

#[test]
fn teardown_results_read_as_the_original_reads_them() {
    let ran = |v: Value| teardown_result(&v, 60_000);
    assert_eq!(
        ran(json!({"exitCode":0,"signal":null,"timedOut":false,"output":""})),
        json!({"status":"ok"})
    );
    assert_eq!(
        ran(json!({"exitCode":0,"signal":null,"timedOut":false,"output":"done"})),
        json!({"status":"ok","output":"done"})
    );
    assert_eq!(
        ran(json!({"exitCode":2,"signal":null,"timedOut":false,"output":"no"})),
        json!({"status":"failed","exitCode":2,"signal":null,"timedOut":false,"outputTail":"no"})
    );
    assert_eq!(
        ran(json!({"exitCode":null,"signal":null,"timedOut":true,"output":"x"})),
        json!({"status":"failed","exitCode":null,"signal":null,"timedOut":true,
               "outputTail":"x\n[teardown timed out after 60000ms]\n"})
    );
    assert_eq!(
        ran(json!({"kind":"TERMINAL_START_FAILED","error":"boom"})),
        json!({"status":"failed","exitCode":null,"signal":null,"timedOut":false,
               "outputTail":"Failed to start teardown session: boom"})
    );
}

#[test]
fn inspect_is_answered_only_when_switched_on() {
    let off = super::super::tests::ctx(&[("HOST_DB_PATH", "/x/host.db")]);
    assert!(super::super::lookup("workspaceCleanup.inspect", &off).is_none());
    let on = super::super::tests::ctx(&[
        ("HOST_DB_PATH", "/x/host.db"),
        ("ORGANON_NEXT_WORKSPACE_CLEANUP", "1"),
    ]);
    assert!(super::super::lookup("workspaceCleanup.inspect", &on).is_some());
    assert!(super::super::lookup("workspaceCleanup.destroy", &on).is_none());
}
