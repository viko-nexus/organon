//! The create on scratch repositories and a migrated scratch database, with a stand-in for the
//! original's bridge routes. No terminal layer: these creates start no terminal.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::super::super::{Answer, Caller, lookup, settle, tests::ctx};
use crate::trpc::{Call, Output};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

/// The original's `/front-door/bridge` and `/front-door/workspace-create`: records every body,
/// and launches each agent as a chat.
async fn original() -> (String, Seen) {
    use axum::{Router, extract::State, routing::post};
    let seen: Seen = Arc::default();
    let record = |route: &'static str| {
        move |State(seen): State<Seen>, body: String| async move {
            let value: Value = serde_json::from_str(&body).unwrap_or_default();
            let answer = if route == "create" {
                let agents: Vec<Value> = value["launches"]
                    .as_array()
                    .map(|l| {
                        l.iter()
                            .map(|_| {
                                json!({ "ok": true, "kind": "terminal", "sessionId": "t-chat",
                                        "label": "Claude", "chatSessionId": "c1" })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                json!({ "result": { "data": { "agents": agents } } })
            } else {
                json!({ "applied": 1, "missing": [] })
            };
            seen.lock().unwrap().push((route.to_owned(), value));
            axum::Json(answer)
        }
    };
    let app = Router::new()
        .route("/front-door/bridge", post(record("bridge")))
        .route("/front-door/workspace-create", post(record("create")))
        .with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (base, seen)
}

fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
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
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

struct Host {
    _dir: tempfile::TempDir,
    root: PathBuf,
    repo: PathBuf,
    db: PathBuf,
    ctx: super::super::super::Ctx,
    seen: Seen,
}

const PROJECT: &str = "11111111-1111-4111-8111-111111111111";
const ID: &str = "22222222-2222-4222-8222-222222222222";

async fn host() -> Host {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let repo = root.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "a").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    let db = root.join("host.db");
    let migrations =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../app/packages/host-service/drizzle");
    crate::migrate::migrate(&db, &migrations, None, 1).unwrap();
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute(
        "insert into projects (id, name, repo_path, worktree_base_dir, created_at)
         values (?1, 'Repo', ?2, ?3, 1)",
        rusqlite::params![
            PROJECT,
            repo.to_str().unwrap(),
            root.join("trees").to_str().unwrap()
        ],
    )
    .unwrap();
    let (db_text, home) = (
        db.display().to_string(),
        root.join("app").display().to_string(),
    );
    let mut ctx = ctx(&[
        ("HOST_DB_PATH", &db_text),
        ("ORGANON_HOME_DIR", &home),
        ("ORGANIZATION_ID", "org"),
        ("HOST_CLIENT_ID", "host"),
        ("ORGANON_NEXT_WORKSPACE_CREATE", "1"),
    ]);
    let (base, seen) = original().await;
    ctx.bridge = Some(crate::bridge::Bridge::new(
        &base,
        "s".into(),
        reqwest::Client::new(),
    ));
    Host {
        _dir: dir,
        root,
        repo,
        db,
        ctx,
        seen,
    }
}

impl Host {
    async fn call(&self, path: &str, input: Value) -> Answer {
        let procedure = lookup(path, &self.ctx).expect("Rust's");
        let call = Call {
            path: path.into(),
            input: Some(json!({ "json": input })),
        };
        let caller = Caller {
            user_id: Some("u1".into()),
            ..Caller::default()
        };
        settle(&procedure, self.ctx.clone(), call, caller).await
    }

    fn rows(&self) -> Vec<(String, String, Option<String>, String, String)> {
        let conn = rusqlite::Connection::open(&self.db).unwrap();
        let mut select = conn
            .prepare("select id, type, branch, name, worktree_path from workspaces order by created_at, id")
            .unwrap();
        select
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn worktrees(&self) -> String {
        let out = std::process::Command::new("git")
            .args(["worktree", "list", "--porcelain"])
            .current_dir(&self.repo)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn branches(&self) -> String {
        let out = std::process::Command::new("git")
            .args(["branch", "--format=%(refname:short)"])
            .current_dir(&self.repo)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn seen(&self) -> Vec<(String, Value)> {
        self.seen.lock().unwrap().clone()
    }
}

fn value(answer: Answer) -> (Value, Vec<String>) {
    match answer {
        Answer::Value(Output::Value { json, meta }) => (json, meta.keys().cloned().collect()),
        Answer::Error(shape, _) => panic!("error: {shape}"),
        _ => panic!("not answered here"),
    }
}

fn error_of(answer: Answer) -> Value {
    match answer {
        Answer::Error(shape, _) => shape,
        _ => panic!("no error"),
    }
}

#[tokio::test]
async fn without_the_flag_the_original_answers() {
    let host = host().await;
    let mut off = host.ctx.clone();
    off.next_workspace_create = false;
    assert!(lookup("workspaces.create", &off).is_none());
    assert!(lookup("workspaces.createLocal", &off).is_none());
    assert!(lookup("workspaces.createEnqueued", &host.ctx).is_none());
    assert!(lookup("workspaces.create", &host.ctx).is_some());
}

#[tokio::test]
async fn a_prompt_creates_a_named_branch_in_its_own_worktree() {
    let host = host().await;
    let input = json!({
        "projectId": PROJECT,
        "id": ID,
        "agents": [{ "agent": "claude", "prompt": "Fix the login page", "surface": "chat", "extra": 1 }],
        "tags": ["B", "a"],
    });
    let (answer, meta) = value(host.call("workspaces.create", input).await);
    let branch = format!("fix-login-page-{}", &ID[..8]);
    let path = host.root.join("trees/Repo").join(&branch);
    assert!(path.join("a.txt").exists());
    assert!(
        host.worktrees()
            .contains(&format!("branch refs/heads/{branch}"))
    );
    assert_eq!(
        host.rows(),
        [(
            ID.into(),
            "worktree".into(),
            Some(branch.clone()),
            "New workspace".into(),
            path.display().to_string()
        )]
    );
    let conn = rusqlite::Connection::open(&host.db).unwrap();
    let tags: Vec<(String, String)> = conn
        .prepare("select tag, created_by_user_id from workspace_tags order by tag")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(tags, [("a".into(), "u1".into()), ("b".into(), "u1".into())]);

    let workspace = &answer["workspace"];
    assert_eq!(
        answer,
        json!({
            "workspace": {
                "id": ID, "organizationId": "org", "projectId": PROJECT, "hostId": "host",
                "name": "New workspace", "branch": branch, "type": "worktree",
                "createdByUserId": "u1", "taskId": null,
                "createdAt": workspace["createdAt"], "updatedAt": workspace["updatedAt"],
            },
            "terminals": [],
            "agents": [{ "ok": true, "kind": "terminal", "sessionId": "t-chat",
                         "label": "Claude", "chatSessionId": "c1" }],
            "alreadyExists": false,
            "txid": null,
        })
    );
    let keys: Vec<&str> = answer
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        ["workspace", "terminals", "agents", "alreadyExists", "txid"]
    );
    assert_eq!(meta, ["workspace.createdAt", "workspace.updatedAt"]);

    // The row is announced, then named, then the agent launched; zod's unknown key is gone.
    let seen = host.seen();
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert_eq!(
        seen[0],
        (
            "bridge".into(),
            json!({ "messages": [{ "kind": "workspace", "workspaceId": ID, "change": "created" }] })
        )
    );
    assert_eq!(
        seen[1].1,
        json!({ "messages": [{ "kind": "startNaming", "workspaceId": ID,
            "prompt": "Fix the login page", "branch": branch, "agent": "claude" }] })
    );
    assert_eq!(seen[2].0, "create");
    assert_eq!(seen[2].1["workspaceId"], ID);
    assert_eq!(
        seen[2].1["launches"],
        json!([{ "agent": "claude", "prompt": "Fix the login page", "surface": "chat" }])
    );

    // The same id again is the same workspace.
    let again = json!({ "projectId": PROJECT, "id": ID });
    let (answer, _) = value(host.call("workspaces.create", again).await);
    assert_eq!(answer["alreadyExists"], true);
    assert_eq!(host.rows().len(), 1);
    let other_branch = json!({ "projectId": PROJECT, "id": ID, "branch": "other" });
    let refused = error_of(host.call("workspaces.create", other_branch).await);
    assert_eq!(refused["message"], "Workspace ID is already in use");
}

#[tokio::test]
async fn a_typed_name_and_a_typed_branch() {
    let host = host().await;
    let named = json!({ "projectId": PROJECT, "name": "My Work" });
    let (answer, _) = value(host.call("workspaces.create", named).await);
    assert_eq!(answer["workspace"]["branch"], "my-work");
    assert_eq!(answer["workspace"]["name"], "My Work");
    // An existing branch is checked out as it is; naming is not asked for without a prompt.
    git(&host.repo, &["branch", "feature"]);
    let typed = json!({ "projectId": PROJECT, "branch": "feature" });
    let (answer, _) = value(host.call("workspaces.create", typed.clone()).await);
    assert_eq!(answer["workspace"]["branch"], "feature");
    // The same branch again finds its workspace.
    let (again, _) = value(host.call("workspaces.create", typed).await);
    assert_eq!(again["alreadyExists"], true);
    assert_eq!(again["workspace"]["id"], answer["workspace"]["id"]);
    assert!(
        host.seen()
            .iter()
            .all(|(_, body)| body["messages"][0]["kind"] != "startNaming")
    );
}

#[tokio::test]
async fn local_workspaces_share_the_checkout() {
    let host = host().await;
    let (first, _) = value(
        host.call("workspaces.createLocal", json!({ "projectId": PROJECT }))
            .await,
    );
    let (second, _) = value(
        host.call(
            "workspaces.create",
            json!({ "projectId": PROJECT, "checkout": "local" }),
        )
        .await,
    );
    assert_eq!(first["workspace"]["name"], "local");
    assert_eq!(second["workspace"]["name"], "local 2");
    let rows = host.rows();
    assert!(
        rows.iter()
            .all(|r| r.1 == "local" && r.2.as_deref() == Some("main"))
    );
    assert!(rows.iter().all(|r| r.4 == host.repo.display().to_string()));
    assert!(!host.worktrees().contains("trees"));
}

#[tokio::test]
async fn what_this_host_does_not_run_goes_to_the_original_untouched() {
    let host = host().await;
    // A branch some other worktree has out: the original adopts it.
    git(
        &host.repo,
        &["worktree", "add", "-q", "-b", "elsewhere", "../elsewhere"],
    );
    let before = (host.rows(), host.worktrees(), host.branches());
    let cases = [
        json!({ "projectId": PROJECT, "taskId": "33333333-3333-4333-8333-333333333333" }),
        json!({ "projectId": PROJECT, "pr": 4 }),
        json!({ "projectId": PROJECT, "worktreePath": "/x" }),
        json!({ "projectId": PROJECT, "agents": [{ "agent": "claude", "prompt": "" }] }),
        json!({ "projectId": PROJECT, "checkout": "local", "branch": "b" }),
        json!({ "projectId": PROJECT, "name": "" }),
        json!({ "projectId": "44444444-4444-4444-8444-444444444444" }),
        json!({ "projectId": PROJECT, "branch": "elsewhere" }),
        json!({ "projectId": PROJECT, "agents": [{ "agent": "claude", "prompt": "x",
                "surface": "chat", "mode": "plan" }] }),
    ];
    for input in cases {
        let answer = host.call("workspaces.create", input.clone()).await;
        assert!(matches!(answer, Answer::Original), "{input}");
        assert_eq!(
            (host.rows(), host.worktrees(), host.branches()),
            before,
            "{input}"
        );
    }
    // A relative worktree base the original resolves against its own folder.
    let conn = rusqlite::Connection::open(&host.db).unwrap();
    conn.execute("update projects set worktree_base_dir = 'rel'", [])
        .unwrap();
    let answer = host
        .call(
            "workspaces.create",
            json!({ "projectId": PROJECT, "name": "x" }),
        )
        .await;
    assert!(matches!(answer, Answer::Original));
    assert_eq!((host.rows(), host.worktrees()), (before.0, before.1));
    assert!(host.seen().is_empty());
}

#[tokio::test]
async fn a_launch_option_the_agent_lacks_is_refused_before_anything_is_written() {
    let host = host().await;
    let input = json!({ "projectId": PROJECT,
        "agents": [{ "agent": "no-such-agent", "prompt": "x", "model": "m" }] });
    let refused = error_of(host.call("workspaces.create", input).await);
    assert_eq!(
        refused["message"],
        "No host agent config matching 'no-such-agent' (tried instance id then preset id)."
    );
    assert_eq!(refused["data"]["code"], "NOT_FOUND");
    assert!(host.rows().is_empty());
    assert!(!host.root.join("trees").exists());
}

#[tokio::test]
async fn a_failed_insert_takes_back_only_its_own_worktree() {
    let host = host().await;
    git(
        &host.repo,
        &["worktree", "add", "-q", "-b", "keep", "../keep"],
    );
    let conn = rusqlite::Connection::open(&host.db).unwrap();
    conn.execute_batch(
        "create trigger refuse before insert on workspaces begin select raise(abort, 'boom'); end;",
    )
    .unwrap();
    let refused = error_of(
        host.call(
            "workspaces.create",
            json!({ "projectId": PROJECT, "name": "Doomed" }),
        )
        .await,
    );
    assert_eq!(
        refused["message"],
        "Failed to persist workspace locally: boom"
    );
    assert_eq!(refused["data"]["code"], "INTERNAL_SERVER_ERROR");
    assert!(!host.root.join("trees/Repo/doomed").exists());
    assert!(!host.worktrees().contains("doomed"));
    assert!(host.root.join("keep/a.txt").exists());
    assert!(host.worktrees().contains("refs/heads/keep"));
    assert!(host.seen().is_empty());
}

#[test]
fn an_unread_setup_config_fails_its_setup_terminal_and_says_why() {
    let command = super::unread_setup_command("/w/it's here");
    let run = std::process::Command::new("/bin/sh")
        .args(["-c", &format!("{command} && echo chained")])
        .output()
        .unwrap();
    assert!(!run.status.success());
    assert!(run.stdout.is_empty(), "nothing after it runs");
    assert_eq!(
        String::from_utf8_lossy(&run.stderr),
        "Organon: the setup config of /w/it's here could not be read here, so nothing was run.\n"
    );
}
