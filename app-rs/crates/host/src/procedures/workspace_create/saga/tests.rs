//! The create on scratch repositories and a migrated scratch database, with a stand-in for the
//! original's bridge routes and `gh`. PRs come from a local bare `origin`. Only the ignored test
//! runs a terminal layer, on a real daemon.

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::super::super::{Answer, Caller, lookup, settle, tests::ctx};
use crate::native_chat::NativeChat;
use crate::trpc::{Call, Output};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

/// The original's `/front-door/bridge` and `/front-door/workspace-create`: records every body,
/// and launches each agent as a chat.
async fn original() -> (String, Seen) {
    use axum::{Router, extract::State, routing::post};
    let seen: Seen = Arc::default();
    let record = |route: &'static str| {
        move |State(seen): State<Seen>, headers: axum::http::HeaderMap, body: String| async move {
            let mut value: Value = serde_json::from_str(&body).unwrap_or_default();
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
            } else if route == "trpc" {
                json!({ "result": { "data": { "json": { "workspaceId": value["json"]["id"] } } } })
            } else {
                json!({ "applied": 1, "missing": [] })
            };
            if route == "trpc" {
                let header = |name| headers.get(name).and_then(|v| v.to_str().ok());
                value = json!({ "body": value, "user": header("x-organon-user-id"),
                                "machine": header("x-organon-client-machine-id") });
            }
            seen.lock().unwrap().push((route.to_owned(), value));
            axum::Json(answer)
        }
    };
    let app = Router::new()
        .route("/front-door/bridge", post(record("bridge")))
        .route("/front-door/workspace-create", post(record("create")))
        .route("/trpc/{*path}", post(record("trpc")))
        .with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (base, seen)
}

/// A `gh` that answers `gh pr view <n>` with `.git/pr-view-<n>.json` of the folder it runs in,
/// and fails for anything else.
pub(super) static FAKE_GH: LazyLock<crate::git_env::Env> = LazyLock::new(|| {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("organon-saga-gh-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let gh = dir.join("gh");
    let script =
        "#!/bin/sh\n[ \"$1 $2\" = \"pr view\" ] || exit 1\nexec cat \".git/pr-view-$3.json\"\n";
    std::fs::write(&gh, script).unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    [(
        "PATH".to_owned(),
        format!("{}:/usr/bin:/bin", dir.display()),
    )]
    .into()
});

fn git_out(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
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
            client_machine_id: Some("m1".into()),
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
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["worktree", "list", "--porcelain"])
            .current_dir(&self.repo)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn branches(&self) -> String {
        let out = std::process::Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["branch", "--format=%(refname:short)"])
            .current_dir(&self.repo)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn seen(&self) -> Vec<(String, Value)> {
        self.seen.lock().unwrap().clone()
    }

    /// What the stand-in has got once `done` holds it: the background of an enqueued create.
    async fn seen_until(&self, done: impl Fn(&[(String, Value)]) -> bool) -> Vec<(String, Value)> {
        for _ in 0..250 {
            let seen = self.seen();
            if done(&seen) {
                return seen;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the original never got it: {:?}", self.seen());
    }

    /// PR `number` on a bare `origin`: one commit past `main`, at `refs/pull/<n>/head` and,
    /// with `head_branch`, on that branch. Returns the commit.
    fn pr(&self, number: u64, head_branch: Option<&str>, cross: bool) -> String {
        let remote = self.root.join("origin.git");
        if !remote.exists() {
            git(
                &self.root,
                &["init", "-q", "--bare", "-b", "main", "origin.git"],
            );
            git(
                &self.repo,
                &["remote", "add", "origin", remote.to_str().unwrap()],
            );
            git(&self.repo, &["push", "-q", "origin", "main"]);
        }
        git(&self.repo, &["switch", "-q", "-c", "scratch"]);
        std::fs::write(self.repo.join(format!("pr-{number}.txt")), "pr").unwrap();
        git(&self.repo, &["add", "."]);
        git(&self.repo, &["commit", "-q", "-m", "pr"]);
        let head = git_out(&self.repo, &["rev-parse", "HEAD"]);
        let mut refs = vec![format!("scratch:refs/pull/{number}/head")];
        refs.extend(head_branch.map(|b| format!("scratch:refs/heads/{b}")));
        let mut push = vec!["push", "-q", "origin"];
        push.extend(refs.iter().map(String::as_str));
        git(&self.repo, &push);
        git(&self.repo, &["switch", "-q", "main"]);
        git(&self.repo, &["branch", "-q", "-D", "scratch"]);
        let view = json!({
            "number": number, "url": "https://example.invalid/pr", "title": "Add the thing",
            "headRefName": head_branch.unwrap_or("gone/branch"), "headRefOid": head,
            "baseRefName": "main", "headRepositoryOwner": { "login": "someone" },
            "headRepository": { "name": "repo" }, "isCrossRepository": cross, "state": "OPEN",
        });
        std::fs::write(
            self.repo.join(format!(".git/pr-view-{number}.json")),
            view.to_string(),
        )
        .unwrap();
        head
    }

    fn config(&self, key: &str) -> String {
        git_out(&self.repo, &["config", "--get", key])
    }

    fn fetched_refs(&self) -> String {
        git_out(
            &self.repo,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "refs/remotes",
                "refs/organon",
            ],
        )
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
    assert!(lookup("workspaces.createEnqueued", &off).is_none());
    assert!(lookup("workspaces.createLocalEnqueued", &off).is_none());
    for path in [
        "workspaces.create",
        "workspaces.createLocal",
        "workspaces.createEnqueued",
        "workspaces.createLocalEnqueued",
    ] {
        assert!(lookup(path, &host.ctx).is_some(), "{path}");
    }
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

/// `getHostWorktreeBaseDir` on a fresh database: the first create seeds the `host_settings` row
/// from the v1 setting, under `~`, and creates its worktree there.
#[tokio::test]
async fn the_first_create_seeds_the_hosts_worktree_location() {
    let mut host = host().await;
    let conn = rusqlite::Connection::open(&host.db).unwrap();
    conn.execute("update projects set worktree_base_dir = null", [])
        .unwrap();
    host.ctx.home = Some(host.root.display().to_string());
    host.ctx.legacy_worktree_base_dir = Some(" ~/legacy ".into());
    let named = json!({ "projectId": PROJECT, "name": "My Work" });
    let (answer, _) = value(host.call("workspaces.create", named).await);
    assert_eq!(answer["workspace"]["branch"], "my-work");
    let legacy = host.root.join("legacy");
    assert_eq!(
        host.rows()[0].4,
        legacy.join("Repo/my-work").display().to_string()
    );
    let stored: Option<String> = conn
        .query_row(
            "select worktree_base_dir from host_settings where id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored, Some(legacy.display().to_string()));
}

#[tokio::test]
async fn a_legacy_location_that_does_not_normalize_seeds_none() {
    let mut host = host().await;
    let conn = rusqlite::Connection::open(&host.db).unwrap();
    conn.execute("update projects set worktree_base_dir = null", [])
        .unwrap();
    host.ctx.home = Some(host.root.display().to_string());
    host.ctx.legacy_worktree_base_dir = Some("relative/x".into());
    let named = json!({ "projectId": PROJECT, "name": "My Work" });
    let (answer, _) = value(host.call("workspaces.create", named).await);
    assert_eq!(answer["workspace"]["branch"], "my-work");
    let seeded: i64 = conn
        .query_row(
            "select count(*) from host_settings where id = 1 and worktree_base_dir is null",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(seeded, 1);
}

#[tokio::test]
async fn the_seed_keeps_a_row_another_process_wrote() {
    let host = host().await;
    let mut conn = rusqlite::Connection::open(&host.db).unwrap();
    for (stored, expected) in [(Some("/kept"), Some("/kept")), (None, None)] {
        conn.execute(
            "insert or replace into host_settings (id, worktree_base_dir) values (1, ?1)",
            [stored],
        )
        .unwrap();
        let tx = conn.transaction().unwrap();
        let seeded = super::seed_host_worktree_base_dir(&tx, Some("/new".into())).unwrap();
        tx.commit().unwrap();
        assert_eq!(seeded.as_deref(), expected);
        let now: Option<String> = conn
            .query_row(
                "select worktree_base_dir from host_settings where id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(now.as_deref(), stored);
    }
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

#[tokio::test]
async fn a_pr_from_the_project_checks_out_its_head_branch() {
    let host = host().await;
    let head = host.pr(7, Some("feature/x"), false);
    let input = json!({ "projectId": PROJECT, "id": ID, "pr": 7,
        "agents": [{ "agent": "claude", "prompt": "Review it" }] });
    let (answer, _) = value(host.call("workspaces.create", input).await);
    let path = host.root.join("trees/Repo/feature/x");
    assert!(path.join("pr-7.txt").exists());
    assert_eq!(git_out(&path, &["rev-parse", "HEAD"]), head);
    assert_eq!(
        host.rows(),
        [(
            ID.into(),
            "worktree".into(),
            Some("feature/x".into()),
            "Add the thing".into(),
            path.display().to_string()
        )]
    );
    assert_eq!(answer["workspace"]["name"], "Add the thing");
    assert_eq!(answer["alreadyExists"], false);
    assert_eq!(host.config("branch.feature/x.remote"), "origin");
    assert_eq!(
        host.config("branch.feature/x.merge"),
        "refs/heads/feature/x"
    );
    assert_eq!(host.config("branch.feature/x.base"), "main");
    // No naming for a PR: the row is announced, then the agent launched.
    let seen = host.seen();
    let kinds: Vec<&str> = seen.iter().map(|(route, _)| route.as_str()).collect();
    assert_eq!(kinds, ["bridge", "create"], "{seen:?}");
    assert_eq!(seen[0].1["messages"][0]["change"], "created");

    // The same PR again finds its workspace.
    let again = json!({ "projectId": PROJECT, "pr": 7 });
    let (again, _) = value(host.call("workspaces.create", again).await);
    assert_eq!(again["alreadyExists"], true);
    assert_eq!(again["workspace"]["id"], ID);
}

#[tokio::test]
async fn a_pr_whose_branch_is_gone_comes_from_its_pull_ref() {
    let host = host().await;
    let head = host.pr(8, None, false);
    let (answer, _) = value(
        host.call(
            "workspaces.create",
            json!({ "projectId": PROJECT, "pr": 8 }),
        )
        .await,
    );
    assert_eq!(answer["workspace"]["branch"], "gone/branch");
    let path = host.root.join("trees/Repo/gone/branch");
    assert_eq!(git_out(&path, &["rev-parse", "HEAD"]), head);
    assert_eq!(host.config("branch.gone/branch.merge"), "refs/pull/8/head");
    assert_eq!(
        git_out(&host.repo, &["rev-parse", "refs/organon/pr-fetch/8/head"]),
        head
    );
}

#[tokio::test]
async fn a_local_branch_at_the_pr_head_is_checked_out_as_it_is() {
    let host = host().await;
    let head = host.pr(9, Some("ready"), false);
    git(&host.repo, &["branch", "ready", &head]);
    let (answer, _) = value(
        host.call(
            "workspaces.create",
            json!({ "projectId": PROJECT, "pr": 9, "name": "Mine" }),
        )
        .await,
    );
    assert_eq!(answer["workspace"]["name"], "Mine");
    assert_eq!(
        git_out(&host.root.join("trees/Repo/ready"), &["rev-parse", "HEAD"]),
        head
    );
    assert_eq!(host.config("branch.ready.merge"), "refs/heads/ready");
}

#[tokio::test]
async fn a_local_branch_at_another_commit_refuses_the_pr() {
    let host = host().await;
    let head = host.pr(10, Some("taken"), false);
    git(&host.repo, &["branch", "taken"]);
    let local = git_out(&host.repo, &["rev-parse", "taken"]);
    let before = (host.rows(), host.worktrees(), host.fetched_refs());
    let refused = error_of(
        host.call(
            "workspaces.create",
            json!({ "projectId": PROJECT, "pr": 10 }),
        )
        .await,
    );
    assert_eq!(refused["data"]["code"], "CONFLICT");
    assert_eq!(
        refused["message"],
        format!(
            "Local branch \"taken\" exists outside Organon and points at a different commit than PR #10 (local {}, PR {}). Inspect with `git log taken`, then `git branch -D taken` if safe.",
            &local[..7],
            &head[..7]
        )
    );
    assert_eq!((host.rows(), host.worktrees(), host.fetched_refs()), before);
}

#[tokio::test]
async fn a_pr_this_host_does_not_run_goes_to_the_original_before_any_fetch() {
    let host = host().await;
    host.pr(11, Some("fork-branch"), true);
    let head = host.pr(12, Some("busy"), false);
    git(&host.repo, &["worktree", "add", "-q", "../busy", &head]);
    git(&host.repo, &["-C", "../busy", "switch", "-q", "-c", "busy"]);
    let before = (
        host.rows(),
        host.worktrees(),
        host.branches(),
        host.fetched_refs(),
    );
    let cases = [
        // A fork's PR.
        json!({ "projectId": PROJECT, "pr": 11 }),
        // gh fails: no answer for this PR.
        json!({ "projectId": PROJECT, "pr": 13 }),
        // Its branch is out in another worktree.
        json!({ "projectId": PROJECT, "pr": 12 }),
        // zod refuses these.
        json!({ "projectId": PROJECT, "pr": 12, "branch": "busy" }),
        json!({ "projectId": PROJECT, "pr": 0 }),
        json!({ "projectId": PROJECT, "pr": 1.5 }),
    ];
    for input in cases {
        let answer = host.call("workspaces.create", input.clone()).await;
        assert!(matches!(answer, Answer::Original), "{input}");
        assert_eq!(
            (
                host.rows(),
                host.worktrees(),
                host.branches(),
                host.fetched_refs()
            ),
            before,
            "{input}"
        );
    }
    assert!(host.seen().is_empty());
}

#[tokio::test]
async fn a_failed_insert_takes_back_the_pr_worktree_and_the_branch_it_made() {
    let host = host().await;
    host.pr(14, Some("doomed-pr"), false);
    let conn = rusqlite::Connection::open(&host.db).unwrap();
    conn.execute_batch(
        "create trigger refuse before insert on workspaces begin select raise(abort, 'boom'); end;",
    )
    .unwrap();
    let refused = error_of(
        host.call(
            "workspaces.create",
            json!({ "projectId": PROJECT, "pr": 14 }),
        )
        .await,
    );
    assert_eq!(
        refused["message"],
        "Failed to persist workspace locally: boom"
    );
    assert!(!host.root.join("trees/Repo/doomed-pr").exists());
    assert!(!host.worktrees().contains("doomed-pr"));
    assert!(!host.branches().contains("doomed-pr"));
}

#[tokio::test]
async fn an_enqueued_create_answers_at_once_and_settles_over_the_bridge() {
    let host = host().await;
    let no_id = error_of(
        host.call("workspaces.createEnqueued", json!({ "projectId": PROJECT }))
            .await,
    );
    assert_eq!(no_id["data"]["code"], "BAD_REQUEST");
    assert_eq!(
        no_id["message"],
        "createEnqueued requires a client-minted `id`"
    );

    let input = json!({ "projectId": PROJECT, "id": ID, "name": "Queued" });
    let (answer, meta) = value(host.call("workspaces.createEnqueued", input).await);
    assert_eq!(answer, json!({ "workspaceId": ID }));
    assert!(meta.is_empty());
    let settled = |seen: &[(String, Value)]| {
        seen.iter()
            .find(|(_, body)| body["messages"][0]["kind"] == "createSettled")
            .map(|(_, body)| body["messages"][0]["event"].clone())
    };
    let seen = host.seen_until(|seen| settled(seen).is_some()).await;
    let event = settled(&seen).unwrap();
    assert!(event["occurredAt"].as_u64().is_some());
    assert_eq!(
        event,
        json!({
            "workspaceId": ID, "ok": true, "canonicalWorkspaceId": ID, "projectId": PROJECT,
            "terminals": [], "agents": [], "alreadyExists": false,
            "occurredAt": event["occurredAt"],
        })
    );
    assert_eq!(host.rows()[0].3, "Queued");

    // A create that fails settles with its message.
    git(&host.repo, &["tag", "v1"]);
    let other = "33333333-3333-4333-8333-333333333333";
    let tagged = json!({ "projectId": PROJECT, "id": other, "branch": "v1" });
    let (answer, _) = value(host.call("workspaces.createEnqueued", tagged).await);
    assert_eq!(answer, json!({ "workspaceId": other }));
    let failed = |seen: &[(String, Value)]| {
        seen.iter()
            .map(|(_, body)| &body["messages"][0])
            .find(|m| m["kind"] == "createSettled" && m["event"]["workspaceId"] == other)
            .map(|m| m["event"].clone())
    };
    let seen = host.seen_until(|seen| failed(seen).is_some()).await;
    let event = failed(&seen).unwrap();
    assert_eq!(
        event,
        json!({
            "workspaceId": other, "ok": false, "canonicalWorkspaceId": null, "projectId": null,
            "terminals": [], "agents": [], "alreadyExists": false,
            "error": "\"v1\" is a tag, not a branch — cannot check out into a workspace",
            "occurredAt": event["occurredAt"],
        })
    );

    // A local one.
    let local = "44444444-4444-4444-8444-444444444444";
    let input = json!({ "projectId": PROJECT, "id": local });
    value(host.call("workspaces.createLocalEnqueued", input).await);
    host.seen_until(|seen| {
        seen.iter()
            .any(|(_, b)| b["messages"][0]["event"]["canonicalWorkspaceId"] == local)
    })
    .await;
    assert!(host.rows().iter().any(|r| r.0 == local && r.1 == "local"));
}

#[tokio::test]
async fn an_enqueued_create_handed_back_later_goes_to_the_originals_own_enqueue() {
    let host = host().await;
    // Handed back at once: the original answers the call itself.
    let task = json!({ "projectId": PROJECT, "id": ID,
        "taskId": "33333333-3333-4333-8333-333333333333" });
    assert!(matches!(
        host.call("workspaces.createEnqueued", task).await,
        Answer::Original
    ));
    // Handed back after the answer: the original's own enqueue runs and settles it.
    git(
        &host.repo,
        &["worktree", "add", "-q", "-b", "elsewhere", "../elsewhere"],
    );
    let input = json!({ "projectId": PROJECT, "id": ID, "branch": "elsewhere" });
    let (answer, _) = value(host.call("workspaces.createEnqueued", input.clone()).await);
    assert_eq!(answer, json!({ "workspaceId": ID }));
    let seen = host
        .seen_until(|seen| seen.iter().any(|(route, _)| route == "trpc"))
        .await;
    assert_eq!(
        seen,
        [(
            "trpc".into(),
            json!({ "body": { "json": input }, "user": "u1", "machine": "m1" })
        )]
    );
    assert!(host.rows().is_empty());
}

#[tokio::test]
async fn only_a_sure_refusal_of_a_handed_back_create_settles_it() {
    use axum::{Router, http::StatusCode, routing::post};
    async fn serve(app: Router) -> String {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        base
    }
    let error = |base: String| async move {
        let bridge = crate::bridge::Bridge::new(&base, "s".into(), reqwest::Client::new());
        let short = Duration::from_millis(200);
        bridge.call("/trpc/x", &json!({}), short).await.unwrap_err()
    };
    let refusing = Router::new().route(
        "/trpc/x",
        post(|| async {
            let body = json!({ "error": { "json": { "message": "no" } } });
            (StatusCode::BAD_REQUEST, axum::Json(body))
        }),
    );
    let silent = Router::new().route(
        "/trpc/x",
        post(|| async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            "late"
        }),
    );
    let closed = {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        format!("http://{}", listener.local_addr().unwrap())
    };
    assert!(super::refused(&error(serve(refusing).await).await));
    assert!(super::refused(&error(closed).await));
    assert!(!super::refused(&error(serve(silent).await).await));
}

#[tokio::test]
async fn a_taken_pr_path_is_refused_here_and_left_alone() {
    let host = host().await;
    host.pr(15, Some("taken-pr"), false);
    let target = host.root.join("trees/Repo/taken-pr");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("keep.txt"), "mine").unwrap();
    let (rows, branches) = (host.rows(), host.branches());
    let refused = error_of(
        host.call(
            "workspaces.create",
            json!({ "projectId": PROJECT, "pr": 15 }),
        )
        .await,
    );
    assert_eq!(refused["data"]["code"], "CONFLICT");
    assert_eq!(
        refused["message"],
        format!("fatal: '{}' already exists", target.display())
    );
    assert_eq!(
        std::fs::read_to_string(target.join("keep.txt")).unwrap(),
        "mine"
    );
    assert_eq!((host.rows(), host.branches()), (rows, branches));
    assert!(host.seen().is_empty());
}

/// The setup and command terminals in a terminal layer on a real daemon. Needs Node 22 and
/// `app/` installed: `cargo test workspace_create::saga -- --ignored`.
#[tokio::test]
#[ignore]
async fn the_setup_and_command_terminals_run_in_the_new_worktree() {
    use crate::pty_daemon::manifest::Namespace;
    use crate::terminal_layer::{Config, TerminalLayer};
    let host = host().await;
    std::fs::create_dir_all(host.repo.join(".organon")).unwrap();
    std::fs::write(
        host.repo.join(".organon/config.json"),
        r#"{"setup":["echo ok > setup-ran.txt"]}"#,
    )
    .unwrap();
    git(&host.repo, &["add", "."]);
    git(&host.repo, &["commit", "-q", "-m", "setup"]);
    // The daemon's socket path must stay short.
    let tmp = tempfile::Builder::new()
        .prefix("p")
        .tempdir_in("/tmp")
        .unwrap();
    let home = host.root.join("app");
    std::fs::create_dir_all(&home).unwrap();
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../app/packages/pty-daemon/src/main.ts");
    let layer = TerminalLayer::open(Config {
        db_path: host.db.clone(),
        namespace: Namespace::new(
            "org-test",
            Some(home.to_str().unwrap()),
            "/nonexistent",
            None,
            tmp.path(),
        ),
        node: PathBuf::from(std::env::var("TEST_NODE").unwrap_or_else(|_| "node".into())),
        node_args: vec!["--experimental-strip-types".into()],
        script,
        app_home: Some(home.clone()),
        home: host.root.display().to_string(),
        hook_url: String::new(),
        development: false,
        plain_shell: true,
        host_trustd: Some(false),
        bridge: None,
    })
    .unwrap();
    layer.start();
    host.ctx.bridge.as_ref().unwrap().hand_terminals_to(&layer);
    let input = json!({ "projectId": PROJECT, "id": ID, "name": "Setup",
        "command": "echo ok > command-ran.txt" });
    let (answer, _) = value(host.call("workspaces.create", input).await);
    let labels: Vec<&str> = answer["terminals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["Workspace Setup", "Command"]);
    let path = host.root.join("trees/Repo/setup");
    for file in ["setup-ran.txt", "command-ran.txt"] {
        let mut ran = false;
        for _ in 0..250 {
            if path.join(file).exists() {
                ran = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(ran, "{file} never appeared in {}", path.display());
    }
}

// ---------------------------------------------------------------------------------------------
// workspaces.createSession
// ---------------------------------------------------------------------------------------------

const ID2: &str = "33333333-3333-4333-8333-333333333333";

async fn session_host() -> Host {
    let mut host = host().await;
    host.ctx.next_workspace_session = true;
    host
}

impl Host {
    fn sessions(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.root.join("app/sessions"))
            .map(|read| {
                read.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn session_rows(&self) -> Vec<(String, Option<String>, String, String)> {
        let conn = rusqlite::Connection::open(&self.db).unwrap();
        let mut select = conn
            .prepare("select id, project_id, name, worktree_path from workspaces where type = 'session' order by created_at, id")
            .unwrap();
        select
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }
}

#[tokio::test]
async fn a_session_is_a_new_repository_on_main_with_its_row() {
    let host = session_host().await;
    let input = json!({ "id": ID, "name": "  My Notes ", "tags": ["B", "a"], "extra": 1 });
    let (answer, meta) = value(host.call("workspaces.createSession", input).await);
    assert_eq!(host.sessions(), ["my-notes"]);
    let folder = host.root.join("app/sessions/my-notes");
    assert_eq!(git_out(&folder, &["branch", "--show-current"]), "main");
    assert_eq!(git_out(&folder, &["log", "--format=%s"]), "Initial commit");
    let path = folder.display().to_string();
    assert_eq!(
        host.session_rows(),
        [(ID.into(), None, "My Notes".into(), path.clone())]
    );
    assert_eq!(host.rows()[0].2.as_deref(), Some("main"));

    let workspace = &answer["workspace"];
    assert_eq!(
        answer,
        json!({
            "workspace": {
                "id": ID, "organizationId": "org", "projectId": null, "hostId": "host",
                "name": "My Notes", "branch": "main", "type": "session",
                "createdByUserId": "u1", "taskId": null,
                "createdAt": workspace["createdAt"], "updatedAt": workspace["updatedAt"],
            },
            "terminals": [],
            "agents": [],
        })
    );
    let keys: Vec<&str> = answer
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, ["workspace", "terminals", "agents"]);
    assert_eq!(meta, ["workspace.createdAt", "workspace.updatedAt"]);

    // A typed name asks for no naming, and there is no agent to launch.
    assert_eq!(
        host.seen(),
        [(
            "bridge".into(),
            json!({ "messages": [{ "kind": "workspace", "workspaceId": ID, "change": "created" }] })
        )]
    );

    // The same id again is the row it made, with nothing new.
    let again = json!({ "id": ID, "name": "Other" });
    let (answer, _) = value(host.call("workspaces.createSession", again).await);
    assert_eq!(answer["workspace"]["name"], "My Notes");
    assert_eq!(
        (answer["terminals"].clone(), answer["agents"].clone()),
        (json!([]), json!([]))
    );
    assert_eq!(host.sessions(), ["my-notes"]);
    assert_eq!(host.session_rows().len(), 1);
    assert_eq!(host.seen().len(), 1);
}

#[tokio::test]
async fn a_prompt_names_the_session_and_launches_its_agents() {
    let host = session_host().await;
    let input = json!({
        "id": ID,
        "agents": [{ "agent": "claude", "prompt": " Fix the login page ", "surface": "chat" }],
        "namingPrompt": "ignored, the agent's prompt comes first",
    });
    let (answer, _) = value(host.call("workspaces.createSession", input).await);
    let sessions = host.sessions();
    assert_eq!(sessions.len(), 1);
    assert!(
        sessions[0].ends_with(&format!("-{}", &ID[..8])),
        "{sessions:?}"
    );
    assert_eq!(host.session_rows()[0].2, "New session");
    assert_eq!(
        answer["agents"],
        json!([{ "ok": true, "kind": "terminal", "sessionId": "t-chat",
                 "label": "Claude", "chatSessionId": "c1" }])
    );

    let seen = host.seen();
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert_eq!(seen[0].1["messages"][0]["kind"], "workspace");
    assert_eq!(
        seen[1].1,
        json!({ "messages": [{ "kind": "startNaming", "workspaceId": ID,
            "prompt": "Fix the login page", "branch": null, "agent": "claude" }] })
    );
    assert_eq!(seen[2].0, "create");
    assert_eq!(seen[2].1["workspaceId"], ID);
    assert_eq!(
        seen[2].1["launches"],
        json!([{ "agent": "claude", "prompt": " Fix the login page ", "surface": "chat" }])
    );

    // Without agents, the naming prompt and agent name it; a fresh id is made.
    let host = session_host().await;
    let input = json!({ "namingPrompt": " Plan the trip ", "namingAgent": "codex" });
    value(host.call("workspaces.createSession", input).await);
    let rows = host.session_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].2, "New session");
    let seen = host.seen();
    assert_eq!(
        seen[1].1,
        json!({ "messages": [{ "kind": "startNaming", "workspaceId": rows[0].0,
            "prompt": "Plan the trip", "branch": null, "agent": "codex" }] })
    );
    assert_eq!(seen.len(), 2, "no agents, no launch");
}

#[tokio::test]
async fn a_session_folder_skips_names_already_claimed() {
    let host = session_host().await;
    value(
        host.call(
            "workspaces.createSession",
            json!({ "id": ID, "name": "Notes" }),
        )
        .await,
    );
    // The row keeps its folder name claimed after the folder is gone, as an archived one does.
    std::fs::remove_dir_all(host.root.join("app/sessions/notes")).unwrap();
    std::fs::create_dir_all(host.root.join("app/sessions/other")).unwrap();
    value(
        host.call(
            "workspaces.createSession",
            json!({ "id": ID2, "name": "Notes" }),
        )
        .await,
    );
    let expected =
        super::super::deduplicate_branch_name("notes", &["other".into(), "notes".into()]);
    assert_ne!(expected, "notes");
    assert_eq!(host.sessions(), {
        let mut names = vec![expected.clone(), "other".to_owned()];
        names.sort();
        names
    });
    value(
        host.call("workspaces.createSession", json!({ "name": "Other" }))
            .await,
    );
    assert_eq!(host.sessions().len(), 3);
    assert!(!host.session_rows()[2].3.ends_with("/other"));
}

#[tokio::test]
async fn a_session_it_does_not_reproduce_stays_the_original() {
    let host = session_host().await;
    let mut off = host.ctx.clone();
    off.next_workspace_session = false;
    assert!(lookup("workspaces.createSession", &off).is_none());
    let cases = [
        json!({ "id": "not-a-uuid" }),
        json!({ "name": "" }),
        json!({ "tags": "a" }),
        // No terminal layer on this host for the command.
        json!({ "name": "x", "command": "ls" }),
        // A launch option only the original validates.
        json!({ "agents": [{ "agent": "claude", "prompt": "x", "surface": "chat", "mode": "plan" }] }),
    ];
    for input in cases {
        let answer = host.call("workspaces.createSession", input.clone()).await;
        assert!(matches!(answer, Answer::Original), "{input}");
    }
    assert!(host.sessions().is_empty());
    assert!(host.session_rows().is_empty());
    assert!(host.seen().is_empty());
}

/// 7-13: the launches the original started fill the places this host left, in order.
#[test]
fn first_agents_started_here_and_there_keep_their_order() {
    let here = vec![
        Some(json!({ "ok": true, "sessionId": "t1" })),
        None,
        Some(json!({ "ok": false, "error": "no agent" })),
        None,
    ];
    let there = vec![
        json!({ "ok": true, "chatSessionId": "c1" }),
        json!({ "ok": true }),
    ];
    assert_eq!(
        super::in_order(here, there),
        [
            json!({ "ok": true, "sessionId": "t1" }),
            json!({ "ok": true, "chatSessionId": "c1" }),
            json!({ "ok": false, "error": "no agent" }),
            json!({ "ok": true }),
        ]
    );
    assert!(super::in_order(Vec::new(), Vec::new()).is_empty());
}

#[tokio::test]
async fn a_launch_that_panics_fails_only_itself() {
    let failed = super::answered(async { panic!("launch broke") }).await;
    assert_eq!(
        failed,
        Some(json!({
            "ok": false,
            "error": "Could not confirm that the agent started: the launch stopped",
        }))
    );
    assert_eq!(super::answered(async { Answer::Original }).await, None);
}

/// 7-8c-5: with no original, a launch this host does not start surely failed, and says so; the
/// client may start that chat again. A failure that may have left an agent running does not.
#[tokio::test]
async fn with_no_original_a_launch_not_started_here_surely_failed() {
    let only = ctx(&[("ORGANON_NEXT_HOST_ONLY", "1")]);
    let bridge = crate::bridge::Bridge::new(
        "http://127.0.0.1:9/front-door/bridge",
        "s".into(),
        reqwest::Client::new(),
    )
    .host_only();
    let launches = [
        json!({ "agent": "agy", "prompt": "hi", "surface": "chat" }),
        json!({ "agent": "aider", "prompt": "hi" }),
    ];
    let workspace = "0c9c4a52-5f0b-4c56-9d55-0d4a3f1b2c3d";
    assert_eq!(
        super::launch_agents(&only, None, &bridge, workspace, &launches).await,
        [
            json!({
                "ok": false, "notStarted": true,
                "error": "This agent's chats cannot start in this host",
            }),
            json!({
                "ok": false, "notStarted": true,
                "error": "This agent cannot start in this host",
            }),
        ]
    );
    let shape = json!({ "message": "spawn failed" });
    let failed = || Answer::Error(shape.clone(), Default::default());
    assert_eq!(
        super::result_of(failed(), true),
        Some(json!({ "ok": false, "error": "spawn failed", "notStarted": true }))
    );
    assert_eq!(
        super::result_of(failed(), false),
        Some(json!({ "ok": false, "error": "spawn failed" }))
    );
}

/// 7-13b: a chat launch goes to this host's chat create only with its chats and
/// `ORGANON_NEXT_CHAT_DIRECT`; otherwise it is the original's. Its answer is `launchChatAgent`'s.
#[tokio::test]
async fn a_first_chat_starts_here_only_with_this_hosts_chats() {
    let launch = json!({ "agent": "claude", "prompt": "hi", "surface": "chat" });
    let workspace = "0c9c4a52-5f0b-4c56-9d55-0d4a3f1b2c3d";
    let direct = ctx(&[("ORGANON_NEXT_CHAT_DIRECT", "1")]);
    assert_eq!(
        super::run_here(&direct, None, workspace, &launch).await,
        None
    );
    let chat =
        json!({ "kind": "chat", "sessionId": "rust:c1", "terminalId": "t1", "label": "Work" });
    assert_eq!(
        super::super::super::sessions::launched_chat(&chat, "claude-acp"),
        json!({
            "kind": "terminal", "sessionId": "t1", "label": "Work",
            "chatSessionId": "rust:c1", "chatAgentId": "claude",
        })
    );
}

#[tokio::test]
async fn a_chat_launch_takes_what_its_agent_reported_live_only_behind_the_flag() {
    let host = host().await;
    let config = "claude-cfg";
    rusqlite::Connection::open(&host.db)
        .unwrap()
        .execute_batch(
            "insert into host_agent_configs (id, preset_id, label, command, prompt_transport, env_json, display_order, created_at, updated_at)
             values ('claude-cfg', 'claude', 'Claude', 'claude', 'argv', '{}', 0, 1, 1),
                    ('agy-cfg', 'agy', 'Antigravity', 'agy', 'argv', '{}', 1, 1, 1)",
        )
        .unwrap();
    // Antigravity's catalog efforts depend on the model: none for its Claude models.
    let agy = json!([
        {"id":"model","category":"model","currentValue":"gemini-3.8-flash",
         "options":[{"id":"gemini-3.8-flash"},{"id":"claude-sonnet-4-6"},{"id":"gemini-live"}]},
        {"id":"effort","category":"thought_level","options":[{"id":"turbo"}]}
    ]);
    let options = json!([
        {"id":"model","category":"model","currentValue":"default",
         "options":[{"id":"default"},{"id":"opus[1m]"}]},
        {"id":"effort","category":"thought_level","options":[{"id":"ludicrous"}]},
        {"id":"fast","category":"model_config","options":[{"id":"on"},{"id":"off"}]}
    ]);
    let event = json!({"type":"session","session":{"configOptions":options}}).to_string();
    let chat = rusqlite::Connection::open(host.root.join("chat.db")).unwrap();
    chat.execute_batch(
        "create table chat_journal (session_id text, epoch text, seq integer, ts integer, event_json text);
         create table chat_sessions_local (session_id text, scope_id text, harness text, harness_session_id text, agent_config_id text, epoch text, status text, title text, queued_count integer, updated_at integer, closed_at integer, closed_by_user integer);",
    )
    .unwrap();
    let agy_event = json!({"type":"session","session":{"configOptions":agy}}).to_string();
    chat.execute(
        "insert into chat_sessions_local values
           ('s','w','claude-acp',null,'claude-cfg','e','idle',null,0,7,null,0),
           ('a','w','agy-acp',null,'agy-cfg','e','idle',null,0,7,null,0)",
        [],
    )
    .unwrap();
    chat.execute(
        "insert into chat_journal values ('s','e',1,1,?1), ('a','e',1,1,?2)",
        [&event, &agy_event],
    )
    .unwrap();
    let here = Some(native_chats(&["claude-acp", "agy-acp"]));
    let check_on = |ctx: super::super::super::Ctx, here: Option<Arc<NativeChat>>, launch: Value| async move {
        let mut launch = launch;
        if launch.get("agent").is_none() {
            launch["agent"] = json!(config);
        }
        launch["prompt"] = json!("x");
        let launches = [super::read_launch(&launch).unwrap()];
        match super::check_launches(&ctx, here, &launches, "workspaces.create").await {
            Ok(_) => ("ok".to_owned(), String::new()),
            Err(answer) => {
                let error = error_of(answer);
                (
                    error["data"]["code"].as_str().unwrap().to_owned(),
                    error["message"].as_str().unwrap_or_default().to_owned(),
                )
            }
        }
    };
    let check = |ctx: super::super::super::Ctx, launch: Value| {
        let here = here.clone();
        async move { check_on(ctx, here, launch).await.0 }
    };
    let mut on = host.ctx.clone();
    on.next_live_launch_options = true;
    for (launch, expected) in [
        (json!({"surface":"chat","model":"opus[1m]"}), "ok"),
        (json!({"surface":"chat","effort":"ludicrous"}), "ok"),
        (json!({"surface":"chat","fast":"on"}), "ok"),
        (json!({"surface":"chat","fast":"maybe"}), "BAD_REQUEST"),
        (json!({"surface":"chat","fast":true}), "BAD_REQUEST"),
        // The effort was reported next to the default model, not this one.
        (
            json!({"surface":"chat","model":"opus[1m]","effort":"ludicrous"}),
            "BAD_REQUEST",
        ),
        (
            json!({"surface":"chat","model":"not-offered"}),
            "BAD_REQUEST",
        ),
        // A terminal launch keeps to the catalog.
        (
            json!({"surface":"terminal","model":"opus[1m]"}),
            "BAD_REQUEST",
        ),
        (json!({"model":"opus[1m]"}), "BAD_REQUEST"),
        // A catalog model keeps its catalog efforts, live or not.
        (
            json!({"agent":"agy-cfg","surface":"chat","model":"gemini-3.8-flash","effort":"high"}),
            "ok",
        ),
        (
            json!({"agent":"agy-cfg","surface":"chat","model":"claude-sonnet-4-6","effort":"high"}),
            "BAD_REQUEST",
        ),
        (
            json!({"agent":"agy-cfg","surface":"chat","model":"gemini-3.8-flash","effort":"turbo"}),
            "ok",
        ),
        // Next to a live-only model, only an effort reported next to it.
        (
            json!({"agent":"agy-cfg","surface":"chat","model":"gemini-live"}),
            "ok",
        ),
        (
            json!({"agent":"agy-cfg","surface":"chat","model":"gemini-live","effort":"high"}),
            "BAD_REQUEST",
        ),
    ] {
        assert_eq!(
            check(on.clone(), launch.clone()).await,
            expected,
            "{launch}"
        );
    }
    let off = host.ctx.clone();
    for (launch, expected) in [
        (json!({"surface":"chat","model":"opus[1m]"}), "BAD_REQUEST"),
        // zod drops `fast` without the flag.
        (json!({"surface":"chat","fast":"maybe"}), "ok"),
    ] {
        assert_eq!(
            check(off.clone(), launch.clone()).await,
            expected,
            "{launch}"
        );
    }

    // A live pick only for a chat this host starts: refused, with what to change, before the
    // create makes anything; a catalog pick goes on as before.
    let attachment = "00000000-0000-4000-8000-000000000001";
    for (here, launch, says) in [
        (
            None,
            json!({"surface":"chat","model":"opus[1m]"}),
            "The model opus[1m] cannot start this chat yet. Instead, pick a model and effort from the list and turn Fast mode off.",
        ),
        (
            here.clone(),
            json!({"surface":"chat","fast":"on","attachmentIds":[attachment]}),
            "Fast mode cannot start a chat with attachments yet. Remove the attachments, or pick a model and effort from the list and turn Fast mode off.",
        ),
        (
            here.clone(),
            json!({"surface":"chat","effort":"ludicrous","mode":"plan"}),
            "The effort ludicrous cannot start a chat with a start mode yet. Clear the mode, or pick a model and effort from the list and turn Fast mode off.",
        ),
        // The chat create hands any `mode` key to the original, an empty one too.
        (
            here.clone(),
            json!({"surface":"chat","effort":"ludicrous","mode":""}),
            "The effort ludicrous cannot start a chat with a start mode yet. Clear the mode, or pick a model and effort from the list and turn Fast mode off.",
        ),
        // The value as sent, not as JSON.
        (
            here.clone(),
            json!({"surface":"chat","fast":"maybe"}),
            "Fast mode maybe is not one the agent offers.",
        ),
        // An agent the chat create does not serve.
        (
            Some(native_chats(&["claude-acp"])),
            json!({"agent":"agy-cfg","surface":"chat","model":"gemini-live"}),
            "The model gemini-live cannot start this chat yet. Instead, pick a model and effort from the list and turn Fast mode off.",
        ),
    ] {
        let (code, message) = check_on(on.clone(), here, launch.clone()).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            ("BAD_REQUEST", says),
            "{launch}"
        );
    }
    let catalog = json!({"agent":"agy-cfg","surface":"chat","model":"gemini-3.8-flash","attachmentIds":[attachment]});
    assert_eq!(check_on(on.clone(), None, catalog).await.0, "ok");
}

fn native_chats(harnesses: &[&str]) -> Arc<NativeChat> {
    let agents = harnesses
        .iter()
        .map(|harness| crate::native_chat::NativeAgent {
            harness: (*harness).into(),
            gateways: false,
            command: "agent".into(),
            args: vec![],
            translator: None,
        })
        .collect();
    let (native, _leaving) =
        NativeChat::new("".into(), agents, vec![], None, None, None, None, None);
    Arc::new(native)
}

#[test]
fn the_original_gets_a_create_without_its_live_picks() {
    let mut body = json!({"json":{"projectId":"p","agents":[
        {"agent":"claude","prompt":"x","surface":"chat","model":"opus[1m]","effort":"max","fast":"on"},
        {"agent":"codex","prompt":"y","surface":"chat","model":"gpt-5","effort":"live"}
    ]}});
    let picks = [
        super::LivePicks {
            launch: 0,
            model: true,
            effort: false,
            fast: true,
        },
        super::LivePicks {
            launch: 1,
            model: false,
            effort: true,
            fast: false,
        },
    ];
    assert!(super::strip_live_picks(&mut body, &picks));
    assert_eq!(
        body["json"]["agents"],
        json!([
            {"agent":"claude","prompt":"x","surface":"chat","effort":"max"},
            {"agent":"codex","prompt":"y","surface":"chat","model":"gpt-5"}
        ])
    );
    assert!(!super::strip_live_picks(&mut body, &picks));
    let mut none = json!({"json":{"projectId":"p"}});
    assert!(!super::strip_live_picks(&mut none, &picks));
    assert_eq!(none, json!({"json":{"projectId":"p"}}));
    let mut null = json!({"json":{"projectId":"p","agents":null}});
    assert!(!super::strip_live_picks(&mut null, &picks));
    assert_eq!(null, json!({"json":{"projectId":"p","agents":null}}));
}

/// A create whose live picks were taken, but that this host hands to the original before it makes
/// anything (here a project it does not have), is refused: the original would drop the picks.
#[tokio::test]
async fn a_create_with_live_picks_handed_back_before_it_makes_anything_is_refused() {
    use crate::pty_daemon::manifest::Namespace;
    use crate::terminal_layer::{Config, TerminalLayer};
    let mut host = host().await;
    rusqlite::Connection::open(&host.db)
        .unwrap()
        .execute_batch(
            "insert into host_agent_configs (id, preset_id, label, command, prompt_transport, env_json, display_order, created_at, updated_at)
             values ('claude-cfg', 'claude', 'Claude', 'claude', 'argv', '{}', 0, 1, 1)",
        )
        .unwrap();
    let options = json!([
        {"id":"model","category":"model","currentValue":"default",
         "options":[{"id":"default"},{"id":"opus[1m]"}]}
    ]);
    let event = json!({"type":"session","session":{"configOptions":options}}).to_string();
    let chat = rusqlite::Connection::open(host.root.join("chat.db")).unwrap();
    chat.execute_batch(
        "create table chat_journal (session_id text, epoch text, seq integer, ts integer, event_json text);
         create table chat_sessions_local (session_id text, scope_id text, harness text, harness_session_id text, agent_config_id text, epoch text, status text, title text, queued_count integer, updated_at integer, closed_at integer, closed_by_user integer);
         insert into chat_sessions_local values ('s','w','claude-acp',null,'claude-cfg','e','idle',null,0,7,null,0);",
    )
    .unwrap();
    chat.execute("insert into chat_journal values ('s','e',1,1,?1)", [&event])
        .unwrap();
    // Opened, not started: `agents.run` answers here once a layer is handed over.
    let tmp = tempfile::Builder::new()
        .prefix("p")
        .tempdir_in("/tmp")
        .unwrap();
    let home = host.root.join("app");
    let layer = TerminalLayer::open(Config {
        db_path: host.db.clone(),
        namespace: Namespace::new(
            "org-test",
            Some(home.to_str().unwrap()),
            "/nonexistent",
            None,
            tmp.path(),
        ),
        node: PathBuf::from("/nonexistent"),
        node_args: vec![],
        script: PathBuf::from("/nonexistent"),
        app_home: Some(home),
        home: host.root.display().to_string(),
        hook_url: String::new(),
        development: false,
        plain_shell: true,
        host_trustd: Some(false),
        bridge: None,
    })
    .unwrap();
    host.ctx.bridge.as_ref().unwrap().hand_terminals_to(&layer);
    host.ctx.next_agents_run = true;
    host.ctx.next_first_agents = true;
    host.ctx.next_chat_direct = true;
    host.ctx.next_live_launch_options = true;
    let call = |path: &str, launch: Value| {
        let procedure = lookup(path, &host.ctx).expect("Rust's");
        let missing = "33333333-3333-4333-8333-333333333333";
        let input = json!({"projectId": missing, "id": ID, "agents": [launch]});
        let call = Call {
            path: path.into(),
            input: Some(json!({ "json": input })),
        };
        let caller = Caller {
            native: Some(native_chats(&["claude-acp"])),
            ..Caller::default()
        };
        let ctx = host.ctx.clone();
        async move { settle(&procedure, ctx, call, caller).await }
    };
    let live = json!({"agent":"claude-cfg","prompt":"x","surface":"chat","model":"opus[1m]"});
    let says = "The model opus[1m] cannot start this chat yet. Instead, pick a model and effort from the list and turn Fast mode off.";
    // The check takes the pick, so the refusal below is the hand-back's.
    let native = native_chats(&["claude-acp"]);
    let here = super::chat_launches_here(&host.ctx, Some(&native));
    let launches = [super::read_launch(&live).unwrap()];
    let taken = super::check_launches(&host.ctx, here, &launches, "workspaces.create").await;
    assert_eq!(taken.ok().map(|picks| picks.len()), Some(1));
    for path in ["workspaces.create", "workspaces.createEnqueued"] {
        let error = error_of(call(path, live.clone()).await);
        assert_eq!(
            (error["data"]["code"].as_str(), error["message"].as_str()),
            (Some("BAD_REQUEST"), Some(says)),
            "{path}"
        );
        // A launch with no live pick goes to the original as before.
        let catalog = json!({"agent":"claude-cfg","prompt":"x","surface":"chat","model":"opus"});
        assert!(
            matches!(call(path, catalog).await, Answer::Original),
            "{path}"
        );
    }
    assert!(host.seen().is_empty(), "{:?}", host.seen());
}
