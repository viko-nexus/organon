use super::*;
use std::path::Path;

fn names(title: &str, branch: &str, vague: bool) -> Names {
    Names {
        title: title.into(),
        branch_name: branch.into(),
        vague,
    }
}

#[test]
fn decide_matches_the_original_table() {
    let d = |names: Option<&Names>, can: Option<bool>, attempt, agent, reply| {
        decide(names, can, attempt, "fix  the login\nnow", agent, reply)
    };
    // No names: the prompt's title on the first attempt, retries while an agent may still name.
    assert_eq!(
        d(None, Some(true), 1, true, false),
        Decision {
            title: Some("fix the login now".into()),
            branch_name: None,
            pending: true,
            gave_up: false
        }
    );
    assert_eq!(
        d(None, Some(true), 3, true, false),
        Decision {
            title: None,
            branch_name: None,
            pending: false,
            gave_up: true
        }
    );
    let fixed = names("Fix login", "fix-login", false);
    // A failed branch probe counts as no names.
    assert!(d(Some(&fixed), None, 2, true, false).pending);
    assert_eq!(
        d(Some(&fixed), Some(true), 1, true, false),
        Decision {
            title: Some("Fix login".into()),
            branch_name: Some("fix-login".into()),
            pending: false,
            gave_up: false
        }
    );
    // A vague prompt waits for the agent's reply before its branch.
    let vague = names("Help", "help", true);
    let first = d(Some(&vague), Some(true), 1, true, false);
    assert_eq!((first.branch_name, first.pending), (None, true));
    let later = d(Some(&vague), Some(true), 2, true, true);
    assert_eq!(
        (later.branch_name, later.pending),
        (Some("help".into()), false)
    );
}

#[test]
fn titles_and_branches_are_cleaned_as_the_original_cleans_them() {
    assert_eq!(
        trim_title("  \"Fix   the login!\"  \nsecond"),
        "Fix the login"
    );
    assert_eq!(trim_title("Done —"), "Done");
    assert_eq!(
        sanitize_custom_branch(" Feat//ABC-12  Login é "),
        "feat/abc-12-login"
    );
    assert_eq!(sanitize_custom_branch("-/x/-"), "x");
    let banner = r#"loaded {skills} {"title":"One","branchName":"one"} {"title":" Two. ","branchName":"Two Words","vague":true}"#;
    assert_eq!(
        parse_names(banner, None),
        Some(names("Two", "two-words", true))
    );
    assert_eq!(parse_names(r#"{"title":"","branchName":"!!"}"#, None), None);
    assert_eq!(parse_names("no json", None), None);
    assert_eq!(
        parse_names(
            r#"{"title":"T","branchName":"team/ab-1"}"#,
            Some("Use team/")
        ),
        Some(names("T", "team/ab-1", false))
    );
    assert!(
        naming_prompt("p", Some(" rule "), Some("r"), None)
            .contains("<naming-instructions>\nrule\n</naming-instructions>")
    );
}

const WORKSPACE: &str = "w1";

/// A scratch host database with one workspace, and a fake `claude` that answers with `answer`
/// after `delay` seconds, keeps its arguments and counts its runs.
fn fixture(
    answer: &str,
    delay: u32,
) -> (
    tempfile::TempDir,
    Arc<Naming>,
    broadcast::Receiver<Utf8Bytes>,
) {
    fixture_with(&format!(
        "printf '%s\\n' \"$@\" > args\necho run >> runs\nsleep {delay}\nprintf '%s\\n' '{answer}'"
    ))
}

/// [`fixture`] with the fake `claude`'s own script, run in the scratch folder.
fn fixture_with(
    script: &str,
) -> (
    tempfile::TempDir,
    Arc<Naming>,
    broadcast::Receiver<Utf8Bytes>,
) {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("host.db");
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch(&format!(
            "create table workspaces (id text primary key, name text not null, project_id text,
               archived_at integer, updated_at integer, branch text, worktree_path text);
             create table projects (id text primary key, naming_instructions text, repo_path text,
               remote_name text, deleted_at integer);
             create table host_agent_configs (id text primary key, preset_id text, parent_id text);
             insert into projects values ('p1', null, null, null, null);
             insert into host_agent_configs values ('cfg-1', 'claude', null);
             insert into workspaces values ('{WORKSPACE}', 'fix the login', 'p1', null, 0, null, null);
             pragma journal_mode = wal;"
        ))
        .unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let cli = bin.join("claude");
    std::fs::write(
        &cli,
        format!("#!/bin/sh\ncd '{}'\n{script}\n", dir.path().display()),
    )
    .unwrap();
    std::fs::set_permissions(&cli, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let path = db.display().to_string();
    let ctx = Ctx::from_env(|key| (key == "HOST_DB_PATH").then(|| path.clone()));
    let events = broadcast::channel(8);
    let env = Env::from([
        (
            "PATH".to_owned(),
            format!("{}:/bin:/usr/bin", bin.display()),
        ),
        ("GIT_CONFIG_GLOBAL".to_owned(), "/dev/null".to_owned()),
        ("GIT_CONFIG_NOSYSTEM".to_owned(), "1".to_owned()),
    ]);
    let naming = Arc::new(Naming::with_env(ctx, events.0, Some(env)));
    naming.listen();
    (dir, naming, events.1)
}

fn name(dir: &Path) -> String {
    rusqlite::Connection::open(dir.join("host.db"))
        .unwrap()
        .query_row(
            "select name from workspaces where id = ?1",
            [WORKSPACE],
            |r| r.get(0),
        )
        .unwrap()
}

fn runs(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("runs"))
        .map(|runs| runs.lines().count())
        .unwrap_or(0)
}

fn start(agent: &str) -> Message {
    Message::StartNaming {
        workspace_id: WORKSPACE.into(),
        prompt: "fix the login".into(),
        branch: Some("organon/fix-the-login".into()),
        agent: Some(agent.into()),
    }
}

async fn settled(naming: &Naming) {
    for _ in 0..200 {
        if naming.jobs().pending.is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the job did not end");
}

/// A `startNaming` runs here, not in the original, and names the workspace with the agent's CLI
/// and its small model; sent again while its job runs, it starts nothing.
#[tokio::test]
async fn a_started_workspace_is_named_by_its_agents_cli() {
    let (dir, naming, _events) = fixture(
        r#"{"title":"Fix the login flow","branchName":"fix-login"}"#,
        0,
    );
    let rest = naming.apply(&[start("cfg-1"), start("cfg-1")]).await;
    assert!(rest.is_empty(), "{rest:?}");
    settled(&naming).await;
    assert_eq!(runs(dir.path()), 1);
    assert_eq!(name(dir.path()), "Fix the login flow");
    let args = std::fs::read_to_string(dir.path().join("args")).unwrap();
    assert!(
        args.starts_with("--model\nhaiku\n--strict-mcp-config\n-p\n"),
        "{args}"
    );
    assert!(
        args.contains("<user-prompt>\nfix the login\n</user-prompt>"),
        "{args}"
    );
    assert!(naming.state(WORKSPACE).is_none(), "named for good");
}

/// The last attempt of an agent that names nothing sends `workspace:naming-failed`.
#[tokio::test]
async fn the_last_failed_attempt_is_announced() {
    let (_dir, naming, mut events) = fixture("not json", 0);
    naming.jobs().states.insert(
        WORKSPACE.into(),
        State {
            prompt: "fix the login".into(),
            attempts: 2,
            branch: None,
            agent: Some("claude".into()),
        },
    );
    naming.schedule(WORKSPACE, None);
    settled(&naming).await;
    let event: Value = serde_json::from_str(events.try_recv().unwrap().as_str()).unwrap();
    assert_eq!(event["type"], "workspace:naming-failed");
    assert_eq!(event["workspaceId"], WORKSPACE);
    assert_eq!(event["name"], "fix the login");
    assert!(naming.state(WORKSPACE).is_none());
}

/// A name the user typed cancels the running job, whose CLI then writes nothing, and the cancel
/// still goes to the original.
#[tokio::test]
async fn a_chosen_name_cancels_the_job() {
    let (dir, naming, _events) = fixture(r#"{"title":"Late","branchName":"late"}"#, 2);
    naming.apply(&[start("claude")]).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let chosen = [
        Message::CancelNaming {
            workspace_id: WORKSPACE.into(),
        },
        Message::NameChosen {
            workspace_id: WORKSPACE.into(),
        },
    ];
    let rest = naming.apply(&chosen).await;
    assert_eq!(rest, chosen);
    settled(&naming).await;
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert_eq!(name(dir.path()), "fix the login");
    assert!(naming.state(WORKSPACE).is_none());
}

/// An agent with no headless command keeps the prompt's title, and no CLI runs.
#[tokio::test]
async fn an_agent_without_a_headless_command_keeps_the_prompt_title() {
    let (dir, naming, _events) = fixture(r#"{"title":"Never","branchName":"never"}"#, 0);
    naming.apply(&[start("superagent")]).await;
    settled(&naming).await;
    assert_eq!(name(dir.path()), "fix the login");
    assert!(!dir.path().join("args").exists());
}

fn owed(attempts: u32) -> State {
    State {
        prompt: "fix the login".into(),
        attempts,
        branch: None,
        agent: Some("claude".into()),
    }
}

/// The `agent:lifecycle` event of a hook, as the clients get it.
fn hook(kind: &str, preview: Option<&str>) -> Utf8Bytes {
    let mut event = json!({
        "type": "agent:lifecycle", "workspaceId": WORKSPACE, "eventType": kind,
        "terminalId": "t1", "occurredAt": 1,
    });
    if let Some(preview) = preview {
        event["preview"] = preview.into();
    }
    event.to_string().into()
}

/// Waits until the listener took every event sent; it acts on each before it waits again.
async fn drained(naming: &Naming) {
    for _ in 0..250 {
        if naming.events.is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the events were not taken");
}

/// Waits until the job owed is done for good.
async fn named(naming: &Naming) {
    for _ in 0..250 {
        if naming.state(WORKSPACE).is_none() {
            return settled(naming).await;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the job is still owed");
}

/// Every `agent:lifecycle` event the clients get continues the job, the ones the original
/// relays for the agents it runs as well (`continueWorkspaceNaming`): a `Stop` retries with its
/// preview as the agent's reply, and a `Start` runs only a first attempt that never ran.
#[tokio::test]
async fn lifecycle_events_continue_the_job() {
    let (dir, naming, _events) = fixture(
        r#"{"title":"Fix the login form","branchName":"fix-login"}"#,
        0,
    );
    naming.jobs().states.insert(WORKSPACE.into(), owed(1));
    // An attempt ran already: the Start and the PermissionRequest start nothing.
    naming.events.send(hook("Start", None)).unwrap();
    naming.events.send(hook("PermissionRequest", None)).unwrap();
    naming
        .events
        .send(hook("Stop", Some("I fixed the form")))
        .unwrap();
    named(&naming).await;
    assert_eq!(runs(dir.path()), 1);
    let args = std::fs::read_to_string(dir.path().join("args")).unwrap();
    assert!(
        args.contains("<agent-reply>\nI fixed the form\n</agent-reply>"),
        "{args}"
    );
    assert_eq!(name(dir.path()), "Fix the login form");

    naming.jobs().states.insert(WORKSPACE.into(), owed(0));
    naming.events.send(hook("Start", None)).unwrap();
    named(&naming).await;
    assert_eq!(runs(dir.path()), 2);
    let args = std::fs::read_to_string(dir.path().join("args")).unwrap();
    assert!(!args.contains("<agent-reply>\n"), "{args}");
}

/// A `Stop` with an empty preview retries with no agent reply (`!!agentReply`).
#[tokio::test]
async fn an_empty_preview_is_no_reply() {
    let (dir, naming, _events) = fixture(r#"{"title":"Help","branchName":"help","vague":true}"#, 0);
    naming.jobs().states.insert(WORKSPACE.into(), owed(1));
    naming.events.send(hook("Stop", Some(""))).unwrap();
    for _ in 0..250 {
        if runs(dir.path()) == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    settled(&naming).await;
    let args = std::fs::read_to_string(dir.path().join("args")).unwrap();
    assert!(!args.contains("<agent-reply>\n"), "{args}");
    // A vague guess with no reply waits for one.
    assert_eq!(naming.state(WORKSPACE).map(|s| s.attempts), Some(2));
}

/// An archived workspace drops the naming it was owed.
#[tokio::test]
async fn an_archived_workspace_is_named_no_more() {
    // No receiver of the test's own, which would hold the events.
    let (dir, naming, _) = fixture(r#"{"title":"Late","branchName":"late"}"#, 0);
    naming.jobs().states.insert(WORKSPACE.into(), owed(1));
    let archived = Message::Workspace {
        workspace_id: WORKSPACE.into(),
        change: WorkspaceChange::Deleted,
    };
    naming.apply(&[archived]).await;
    assert!(naming.state(WORKSPACE).is_none());
    naming.events.send(hook("Stop", None)).unwrap();
    drained(&naming).await;
    settled(&naming).await;
    assert_eq!(runs(dir.path()), 0);
}

/// The provider keys of the environment do not reach the CLI, which signs in with its own login.
#[tokio::test]
async fn provider_keys_stay_out_of_the_cli() {
    let (_dir, naming, _events) = fixture_with(
        r#"if [ -n "$ANTHROPIC_API_KEY$OPENAI_API_KEY" ]; then t=Leaked; else t=Clean; fi
printf '{"title":"%s","branchName":"x"}\n' "$t""#,
    );
    let mut naming = Arc::into_inner(naming).unwrap();
    let env = naming.env.as_mut().unwrap();
    env.insert("ANTHROPIC_API_KEY".into(), "fake-anthropic".into());
    env.insert("OPENAI_API_KEY".into(), "fake-openai".into());
    let names = naming
        .generate("claude", "fix the login", None, None, None)
        .await;
    assert_eq!(names.map(|n| n.title).as_deref(), Some("Clean"));
}

/// A CLI past its timeout is stopped with the processes it started, which held its output open.
#[tokio::test]
async fn a_cli_past_its_timeout_is_stopped_with_its_children() {
    let (dir, naming, _events) = fixture_with("sleep 30 &\necho $! > child\nwait");
    let mut naming = Arc::into_inner(naming).unwrap();
    // Long enough for the shell to start its child, even on a busy machine.
    naming.timeout = Duration::from_millis(1_500);
    let began = std::time::Instant::now();
    assert_eq!(
        naming
            .generate("claude", "fix the login", None, None, None)
            .await,
        None
    );
    assert!(
        began.elapsed() < Duration::from_secs(5),
        "{:?}",
        began.elapsed()
    );
    let child = std::fs::read_to_string(dir.path().join("child")).unwrap();
    let alive = || {
        std::process::Command::new("kill")
            .args(["-0", child.trim()])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    for _ in 0..100 {
        if !alive() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the CLI's child {} still runs", child.trim());
}

/// A cancel that comes while the job's write waits for the database lock waits for that write,
/// which finishes: once `cancelNaming` answers, nothing more is written.
#[tokio::test]
async fn a_cancel_waits_for_a_blocked_write() {
    let (dir, naming, _events) = fixture(
        r#"{"title":"Fix the login flow","branchName":"fix-login"}"#,
        0,
    );
    let holder = rusqlite::Connection::open(dir.path().join("host.db")).unwrap();
    holder.execute_batch("begin immediate").unwrap();
    naming.apply(&[start("cfg-1")]).await;
    // The job holds `commit` while it writes.
    for _ in 0..250 {
        if naming.commit.try_lock().is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(naming.commit.try_lock().is_err(), "the job did not write");
    let cancel = tokio::spawn({
        let naming = naming.clone();
        async move {
            let cancel = Message::CancelNaming {
                workspace_id: WORKSPACE.into(),
            };
            naming.apply(&[cancel]).await
        }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!cancel.is_finished(), "the cancel waits for the write");
    holder.execute_batch("commit").unwrap();
    cancel.await.unwrap();
    assert_eq!(name(dir.path()), "Fix the login flow");
}

/// A workspace on `branch` in a scratch repository, which the create made with that branch, and
/// a bridge stand-in that keeps what it is sent.
async fn on_branch(
    dir: &Path,
    naming: Arc<Naming>,
    branch: &str,
) -> (
    tempfile::TempDir,
    String,
    Arc<Naming>,
    crate::bridge::testing::Seen,
) {
    let (repo, root) = crate::procedures::git_write::tests::repo().unwrap();
    git(&root, &["switch", "-q", "-c", branch]);
    rusqlite::Connection::open(dir.join("host.db"))
        .unwrap()
        .execute_batch(&format!(
            "update workspaces set branch = '{branch}', worktree_path = '{root}';
             update projects set repo_path = '{root}';"
        ))
        .unwrap();
    let mut naming = Arc::into_inner(naming).unwrap();
    let (base, seen) = crate::bridge::testing::server(axum::http::StatusCode::OK).await;
    naming.ctx.bridge = Some(crate::bridge::Bridge::new(
        &base,
        "s".into(),
        reqwest::Client::new(),
    ));
    let naming = Arc::new(naming);
    naming.jobs().states.insert(
        WORKSPACE.into(),
        State {
            branch: Some(branch.into()),
            ..owed(0)
        },
    );
    (repo, root, naming, seen)
}

fn git(root: &str, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn row_branch(dir: &Path) -> String {
    rusqlite::Connection::open(dir.join("host.db"))
        .unwrap()
        .query_row("select branch from workspaces", [], |r| r.get(0))
        .unwrap()
}

/// The branch the create made is renamed to the names' branch, under its prefix and with the
/// workspace id, then the row's name and branch are written and both are announced.
#[tokio::test]
async fn an_automatic_branch_is_renamed() {
    let (dir, naming, _events) = fixture(
        r#"{"title":"Fix the login flow","branchName":"fix-login"}"#,
        0,
    );
    let (_repo, root, naming, seen) = on_branch(dir.path(), naming, "organon/fix-the-login").await;
    // Taken by another branch: the name gets a suffix.
    git(&root, &["branch", "organon/fix-login-w1"]);
    naming.schedule(WORKSPACE, None);
    named(&naming).await;
    assert_eq!(
        git(&root, &["branch", "--show-current"]),
        "organon/fix-login-w1-2"
    );
    assert_eq!(row_branch(dir.path()), "organon/fix-login-w1-2");
    assert_eq!(name(dir.path()), "Fix the login flow");
    let sent: Vec<Value> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|(_, body)| body["messages"].clone())
        .collect();
    assert_eq!(
        sent.last().unwrap(),
        &json!([
            { "kind": "gitStatus", "workspaceId": WORKSPACE },
            { "kind": "workspace", "workspaceId": WORKSPACE, "change": "updated" },
        ])
    );
}

/// A branch the user chose, or one that went to a remote, keeps its name; the title is still
/// written.
#[tokio::test]
async fn a_chosen_or_pushed_branch_keeps_its_name() {
    let (dir, naming, _events) = fixture(
        r#"{"title":"Fix the login flow","branchName":"fix-login"}"#,
        0,
    );
    let (_repo, root, naming, _seen) = on_branch(dir.path(), naming, "organon/old").await;
    naming
        .apply(&[Message::BranchChosen {
            workspace_id: WORKSPACE.into(),
        }])
        .await;
    naming.schedule(WORKSPACE, None);
    named(&naming).await;
    assert_eq!(git(&root, &["branch", "--show-current"]), "organon/old");
    assert_eq!(name(dir.path()), "Fix the login flow");

    let (dir, naming, _events) = fixture(
        r#"{"title":"Fix the login flow","branchName":"fix-login"}"#,
        0,
    );
    let (_repo, root, naming, _seen) = on_branch(dir.path(), naming, "organon/old").await;
    let remote = tempfile::tempdir().unwrap();
    let remote_path = remote.path().to_str().unwrap();
    git(remote_path, &["init", "-q", "--bare"]);
    git(&root, &["remote", "add", "origin", remote_path]);
    git(&root, &["push", "-q", "origin", "organon/old"]);
    naming.schedule(WORKSPACE, None);
    named(&naming).await;
    assert_eq!(git(&root, &["branch", "--show-current"]), "organon/old");
    assert_eq!(row_branch(dir.path()), "organon/old");
    assert_eq!(name(dir.path()), "Fix the login flow");
}

/// A rename git refuses leaves the branch and still writes the title.
#[tokio::test]
async fn a_failed_rename_still_writes_the_title() {
    let (dir, naming, _events) = fixture(
        r#"{"title":"Fix the login flow","branchName":"fix-login"}"#,
        0,
    );
    let (_repo, root, naming, _seen) = on_branch(dir.path(), naming, "organon/old").await;
    // A ref lock git cannot take.
    std::fs::create_dir_all(format!("{root}/.git/refs/heads/organon")).unwrap();
    std::fs::write(
        format!("{root}/.git/refs/heads/organon/fix-login-w1.lock"),
        "",
    )
    .unwrap();
    naming.schedule(WORKSPACE, None);
    named(&naming).await;
    assert_eq!(git(&root, &["branch", "--show-current"]), "organon/old");
    assert_eq!(row_branch(dir.path()), "organon/old");
    assert_eq!(name(dir.path()), "Fix the login flow");
}

/// A stand-in for GitHub's API: `#7` answers, `#9` answers too late, the rest are not found.
async fn github() -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
    use axum::http::{HeaderMap, StatusCode, Uri};
    let asked: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let seen = asked.clone();
    let app = axum::Router::new().fallback(move |uri: Uri, headers: HeaderMap| {
        let seen = seen.clone();
        async move {
            let auth = headers
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_owned();
            seen.lock().unwrap().push(format!("{} {auth}", uri.path()));
            match uri.path() {
                "/repos/acme/app/issues/7" => (
                    StatusCode::OK,
                    axum::Json(
                        json!({ "title": "Login fails on Safari", "body": "Steps to reproduce" }),
                    ),
                ),
                "/repos/other/x/issues/9" => {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    (StatusCode::OK, axum::Json(json!({ "title": "Too late" })))
                }
                _ => (
                    StatusCode::NOT_FOUND,
                    axum::Json(json!({ "message": "Not Found" })),
                ),
            }
        }
    });
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (base, asked)
}

/// The issues the prompt links, at most two, reach the model as `<linked-issues>`: a bare `#7`
/// through the project's GitHub remote, and a lookup past its budget is left out.
#[tokio::test]
async fn the_prompts_github_links_are_naming_context() {
    let (dir, naming, _events) = fixture(
        r#"{"title":"Fix Safari login","branchName":"fix-safari-login"}"#,
        0,
    );
    let (_repo, root) = crate::procedures::git_write::tests::repo().unwrap();
    git(
        &root,
        &["remote", "add", "origin", "https://github.com/acme/app.git"],
    );
    rusqlite::Connection::open(dir.path().join("host.db"))
        .unwrap()
        .execute("update projects set repo_path = ?1", [&root])
        .unwrap();
    let (base, asked) = github().await;
    let mut naming = Arc::into_inner(naming).unwrap();
    naming.ctx.github_api_url = base;
    naming.github_token = Some("fake-token".into());
    naming.links_timeout = Duration::from_millis(300);
    let naming = Arc::new(naming);
    naming.jobs().states.insert(
        WORKSPACE.into(),
        State {
            prompt: "see https://github.com/other/x/issues/9 and fix #7, also #8".into(),
            ..owed(0)
        },
    );
    naming.schedule(WORKSPACE, None);
    named(&naming).await;
    let args = std::fs::read_to_string(dir.path().join("args")).unwrap();
    assert!(
        args.contains(
            "</user-prompt>\n\n<linked-issues>\n#7: Login fails on Safari\nSteps to reproduce\n</linked-issues>\n"
        ),
        "{args}"
    );
    assert!(!args.contains("Too late"), "{args}");
    let mut asked = asked.lock().unwrap().clone();
    asked.sort();
    assert_eq!(
        asked,
        [
            "/repos/acme/app/issues/7 token fake-token",
            "/repos/other/x/issues/9 token fake-token",
        ]
    );
    assert_eq!(name(dir.path()), "Fix Safari login");
}
