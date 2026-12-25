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
        naming_prompt("p", Some(" rule "), Some("r"))
            .contains("<naming-instructions>\nrule\n</naming-instructions>")
    );
}

const WORKSPACE: &str = "w1";

/// A scratch host database with one workspace, and a fake `claude` that answers with `answer`
/// after `delay` seconds and keeps its arguments.
fn fixture(
    answer: &str,
    delay: u32,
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
               archived_at integer, updated_at integer);
             create table projects (id text primary key, naming_instructions text);
             create table host_agent_configs (id text primary key, preset_id text, parent_id text);
             insert into projects values ('p1', null);
             insert into host_agent_configs values ('cfg-1', 'claude', null);
             insert into workspaces values ('{WORKSPACE}', 'fix the login', 'p1', null, 0);"
        ))
        .unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let args = dir.path().join("args");
    let cli = bin.join("claude");
    std::fs::write(
        &cli,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nsleep {delay}\nprintf '%s\\n' '{answer}'\n",
            args.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&cli, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let path = db.display().to_string();
    let ctx = Ctx::from_env(|key| (key == "HOST_DB_PATH").then(|| path.clone()));
    let events = broadcast::channel(8);
    let env = Env::from([(
        "PATH".to_owned(),
        format!("{}:/bin:/usr/bin", bin.display()),
    )]);
    let naming = Arc::new(Naming::with_env(ctx, events.0, Some(env)));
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
/// and its small model; sent again it starts nothing.
#[tokio::test]
async fn a_started_workspace_is_named_by_its_agents_cli() {
    let (dir, naming, _events) = fixture(
        r#"{"title":"Fix the login flow","branchName":"fix-login"}"#,
        0,
    );
    let rest = naming.apply(&[start("cfg-1")]).await;
    assert!(rest.is_empty(), "{rest:?}");
    settled(&naming).await;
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

    rusqlite::Connection::open(dir.path().join("host.db"))
        .unwrap()
        .execute("update workspaces set name = 'kept'", [])
        .unwrap();
    naming.apply(&[start("cfg-1")]).await;
    settled(&naming).await;
    assert_eq!(name(dir.path()), "kept");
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
