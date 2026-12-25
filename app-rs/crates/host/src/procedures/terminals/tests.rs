use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::{agent_input_ok, colors};
use crate::procedures::{Answer, Caller, Ctx, lookup, settle};
use crate::pty_daemon::manifest::Namespace;
use crate::terminal::sanitize_prompt_for_pty;
use crate::terminal_agents::{Binding, matches_agent_binding};
use crate::terminal_layer::{Config, TerminalLayer};
use crate::trpc::{Call, Output};

#[test]
fn prompts_lose_controls_as_sanitize_prompt_for_pty_does() {
    assert_eq!(
        sanitize_prompt_for_pty("a\r\nb\rc\x1b[31mred\x1b[0m\x1b]0;title\x07\tx\x00\u{9b}2Jy"),
        "a\nb\ncred    xy"
    );
    // An unterminated OSC keeps its text; only its lead byte goes.
    assert_eq!(sanitize_prompt_for_pty("\x1b]0;open"), "]0;open");
}

#[test]
fn colors_are_checked_and_stripped_as_zod_does() {
    let ok = json!({"foreground":"#ffffff","background":"#000000","cursor":"#AbCdEf","extra":1});
    assert_eq!(
        colors(&ok),
        Some(json!({"foreground":"#ffffff","background":"#000000","cursor":"#AbCdEf"}))
    );
    assert_eq!(
        colors(&json!({"foreground":"#fff","background":"#000000","cursor":"#000000"})),
        None
    );
    let ansi = vec![json!("#000000"); 16];
    let with =
        json!({"foreground":"#ffffff","background":"#000000","cursor":"#000000","ansi":ansi});
    assert!(colors(&with).is_some());
    let short = json!({"foreground":"#ffffff","background":"#000000","cursor":"#000000","ansi":["#000000"]});
    assert_eq!(colors(&short), None);
}

#[test]
fn agent_inputs_zod_refuses_go_to_the_original() {
    let map = |v: Value| v.as_object().unwrap().clone();
    assert!(agent_input_ok(
        "findActive",
        &map(json!({"workspaceId":"w","agentId":"claude"}))
    ));
    assert!(!agent_input_ok(
        "findActive",
        &map(json!({"workspaceId":"w","agentId":"nope"}))
    ));
    assert!(agent_input_ok(
        "listByWorkspace",
        &map(json!({"workspaceId":"w","definitionId":"custom:mine"}))
    ));
    assert!(!agent_input_ok(
        "listByWorkspace",
        &map(json!({"workspaceId":"w","definitionId":"custom:"}))
    ));
    assert!(!agent_input_ok(
        "seedResumeCandidate",
        &map(json!({"workspaceId":"w","terminalId":"t","agentId":"codex","agentSessionId":""}))
    ));
    assert!(!agent_input_ok("get", &map(json!({"workspaceId":"w"}))));
    // The launching ones are checked here too, and answered by `agents.rs` (6-4e-2c).
    assert!(agent_input_ok(
        "resume",
        &map(json!({"workspaceId":"w","terminalId":"t"}))
    ));
    assert!(!agent_input_ok(
        "accountRestartCandidates",
        &map(json!({"provider":"gemini"}))
    ));
    assert!(!agent_input_ok(
        "getOrCreate",
        &map(json!({"workspaceId":"w","agentId":"codex","initialCommand":" "}))
    ));
    assert!(agent_input_ok(
        "getOrCreate",
        &map(json!({"workspaceId":"w","agentId":"codex","initialCommand":"codex","cwd":"/x"}))
    ));
    assert!(!agent_input_ok("unknown", &map(json!({}))));
}

#[test]
fn a_binding_is_current_while_its_launch_runs() {
    let expected = Binding {
        terminal_id: "t".into(),
        workspace_id: "w".into(),
        agent_id: "claude".into(),
        launch_id: Some("l1".into()),
        started_at: 1,
        ..Binding::default()
    };
    let relaunched = Binding {
        launch_id: Some("l2".into()),
        ..expected.clone()
    };
    let ended = Binding {
        ended_at: Some(2),
        ..expected.clone()
    };
    assert!(matches_agent_binding(Some(&expected), &expected));
    assert!(!matches_agent_binding(Some(&relaunched), &expected));
    assert!(!matches_agent_binding(Some(&ended), &expected));
    assert!(!matches_agent_binding(None, &expected));
}

#[tokio::test]
async fn without_the_layer_every_terminal_call_is_the_originals() {
    let ctx = Ctx::from_env(|_| None);
    for path in [
        "terminal.createSession",
        "terminalAgents.get",
        "notifications.hook",
        "ports.getAll",
    ] {
        assert!(lookup(path, &ctx).is_none(), "{path}");
    }
}

/// While the layer starts, its calls wait for it instead of going to the original, which has
/// handed its terminals over; a layer that never comes answers `SERVICE_UNAVAILABLE`.
#[tokio::test]
async fn calls_wait_for_a_starting_layer() {
    let mut ctx = Ctx::from_env(|_| None);
    let bridge =
        crate::bridge::Bridge::new("http://127.0.0.1:9", "s".into(), reqwest::Client::new());
    ctx.bridge = Some(bridge.clone());
    assert!(lookup("terminal.list", &ctx).is_none());
    bridge.expect_terminals(true);
    let procedure = lookup("terminal.list", &ctx).expect("waits for the layer");
    assert!(procedure.protected);
    let call = Call {
        path: "terminal.list".into(),
        input: Some(json!({ "json": {"workspaceId":"w1"} })),
    };
    match settle(&procedure, ctx.clone(), call, Caller::default()).await {
        Answer::Error(shape, _) => {
            assert_eq!(shape["data"]["code"], "SERVICE_UNAVAILABLE", "{shape}")
        }
        _ => panic!("the call did not fail"),
    }
}

fn daemon_script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../app/packages/pty-daemon/src/main.ts")
}

struct Host {
    _dir: tempfile::TempDir,
    _tmp: tempfile::TempDir,
    ctx: Ctx,
    layer: Arc<TerminalLayer>,
}

async fn host() -> Host {
    host_with(daemon_script(), None).await
}

async fn host_with(script: PathBuf, bridge: Option<&str>) -> Host {
    let dir = tempfile::tempdir().unwrap();
    // The daemon's socket path must stay short.
    let tmp = tempfile::Builder::new()
        .prefix("p")
        .tempdir_in("/tmp")
        .unwrap();
    let db = dir.path().join("host.db");
    let migrations =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../app/packages/host-service/drizzle");
    crate::migrate::migrate(&db, &migrations, None, 1).unwrap();
    let worktree = dir.path().join("work");
    std::fs::create_dir(&worktree).unwrap();
    crate::db::open_read_write(&db)
        .unwrap()
        .execute(
            "insert into workspaces (id, worktree_path, branch, name, type, created_at)
             values ('w1', ?1, 'main', 'w1', 'worktree', 1)",
            [worktree.display().to_string()],
        )
        .unwrap();
    let home = dir.path().join("app");
    std::fs::create_dir(&home).unwrap();
    let layer = TerminalLayer::open(Config {
        db_path: db.clone(),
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
        home: dir.path().display().to_string(),
        hook_url: String::new(),
        development: false,
        plain_shell: true,
        host_trustd: Some(false),
        bridge: bridge
            .map(|url| crate::bridge::Bridge::new(url, "s".into(), reqwest::Client::new())),
    })
    .unwrap();
    layer.start();
    let (db_text, home_text) = (db.display().to_string(), dir.path().display().to_string());
    let mut ctx = Ctx::from_env(move |key| match key {
        "HOST_DB_PATH" => Some(db_text.clone()),
        "HOME" => Some(home_text.clone()),
        _ => None,
    });
    let bridge =
        crate::bridge::Bridge::new("http://127.0.0.1:9", "s".into(), reqwest::Client::new());
    bridge.hand_terminals_to(&layer);
    ctx.bridge = Some(bridge);
    Host {
        _dir: dir,
        _tmp: tmp,
        ctx,
        layer,
    }
}

impl Host {
    async fn call(&self, path: &str, input: Value) -> Result<Value, Value> {
        let procedure = lookup(path, &self.ctx).unwrap_or_else(|| panic!("{path} is not Rust's"));
        let call = Call {
            path: path.into(),
            input: Some(json!({ "json": input })),
        };
        match settle(&procedure, self.ctx.clone(), call, Caller::default()).await {
            Answer::Value(Output::Value { json, .. }) => Ok(json),
            Answer::Value(Output::Undefined) => Ok(Value::Null),
            Answer::Error(shape, _) => Err(shape),
            Answer::Original => panic!("{path} went to the original"),
        }
    }

    async fn screen_until(&self, text: &str) -> String {
        for _ in 0..100 {
            let snapshot = self
                .call(
                    "terminal.snapshot",
                    json!({"terminalId":"t1","workspaceId":"w1"}),
                )
                .await
                .unwrap();
            let screen = snapshot["text"].as_str().unwrap_or_default().to_owned();
            if screen.contains(text) {
                return screen;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the screen never showed {text:?}");
    }
}

/// The layer on a real daemon, through the procedures: a terminal, its screen, an agent's hook,
/// a send to that agent, the kill that ends it, ports and the daemon's health. Needs Node 22:
/// `cargo test procedures::terminals -- --ignored`.
#[tokio::test]
#[ignore]
async fn the_layer_runs_terminals_and_agents_on_a_real_daemon() {
    let h = host().await;
    let created = h
        .call(
            "terminal.createSession",
            json!({"workspaceId":"w1","terminalId":"t1","initialCommand":"  "}),
        )
        .await
        .unwrap();
    assert_eq!(created, json!({"terminalId":"t1","status":"active"}));
    let listed = h
        .call("terminal.list", json!({"workspaceId":"w1"}))
        .await
        .unwrap();
    assert_eq!(listed["sessions"][0]["terminalId"], "t1");

    h.call(
        "terminal.writeInput",
        json!({"terminalId":"t1","workspaceId":"w1","data":"echo via-$((1+1))\n"}),
    )
    .await
    .unwrap();
    h.screen_until("via-2").await;
    let wrong = h
        .call(
            "terminal.writeInput",
            json!({"terminalId":"t1","workspaceId":"w2","data":"x"}),
        )
        .await
        .unwrap_err();
    assert_eq!(wrong["data"]["code"], "FORBIDDEN");

    // No agent yet: `send` types into the shell.
    h.call(
        "terminal.send",
        json!({"terminalId":"t1","workspaceId":"w1","text":"echo typed-$((2+3))"}),
    )
    .await
    .unwrap();
    h.screen_until("typed-5").await;

    let hooked = h
        .call(
            "notifications.hook",
            json!({"terminalId":"t1","eventType":"SessionStart","agent":{"agentId":"claude","sessionId":"s-1"}}),
        )
        .await
        .unwrap();
    assert_eq!(hooked, json!({"success":true,"ignored":false}));
    let bound = h
        .call(
            "terminalAgents.get",
            json!({"workspaceId":"w1","terminalId":"t1"}),
        )
        .await
        .unwrap();
    assert_eq!(
        (bound["agentId"].as_str(), bound["agentSessionId"].as_str()),
        (Some("claude"), Some("s-1"))
    );
    let by_workspace = h
        .call(
            "terminalAgents.listByWorkspace",
            json!({"workspaceId":"w1"}),
        )
        .await
        .unwrap();
    assert_eq!(by_workspace.as_array().map(Vec::len), Some(1));

    // The agent's message is bracketed and cleaned.
    let sent = h
        .call(
            "terminal.send",
            json!({"terminalId":"t1","workspaceId":"w1","text":"hi\x1b[31m","submit":false}),
        )
        .await
        .unwrap();
    assert_eq!(sent, json!({"terminalId":"t1","submitted":false}));

    let ports = h
        .call("ports.getAll", json!({"workspaceIds":["w1"]}))
        .await
        .unwrap();
    assert_eq!(ports, json!([]));
    let health = h
        .call("terminal.daemon.getHealth", json!(null))
        .await
        .unwrap();
    assert_eq!(health["reachable"], true);

    let killed = h
        .call(
            "terminal.killSession",
            json!({"terminalId":"t1","workspaceId":"w1"}),
        )
        .await
        .unwrap();
    assert_eq!(killed, json!({"terminalId":"t1","status":"disposed"}));
    let ended = h
        .call(
            "terminalAgents.get",
            json!({"workspaceId":"w1","terminalId":"t1"}),
        )
        .await
        .unwrap();
    assert_eq!(ended["endReason"], "disposed");
    let gone = h
        .call(
            "terminal.writeInput",
            json!({"terminalId":"t1","workspaceId":"w1","data":"x"}),
        )
        .await
        .unwrap_err();
    assert_eq!(gone["data"]["code"], "NOT_FOUND");

    // `runTeardown`'s session through the local API: run to its end, and killed at its time.
    let run = |command: &str, timeout: u64| {
        json!({"terminalId": format!("run-{timeout}"), "workspaceId":"w1",
            "initialCommand": command, "timeoutMs": timeout})
    };
    let done =
        crate::terminal_api::handle(&h.layer, "run", run("echo teardown-ok; exit 3", 10_000))
            .await
            .unwrap()
            .unwrap();
    assert_eq!(done["exitCode"], 3, "{done}");
    assert_eq!(done["timedOut"], false);
    assert!(
        done["output"].as_str().unwrap().contains("teardown-ok"),
        "{done}"
    );
    let slow = crate::terminal_api::handle(&h.layer, "run", run("sleep 30", 500))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (slow["timedOut"].clone(), slow["exitCode"].clone()),
        (json!(true), Value::Null)
    );
    h.layer.stop().await;
}

/// Without a daemon: a recorded hook reaches the original's bus, the copy of the bindings first.
#[tokio::test]
async fn a_hook_sends_the_bindings_then_the_lifecycle_to_the_original() {
    let (url, seen) = crate::bridge::testing::server(axum::http::StatusCode::OK).await;
    let h = host_with(PathBuf::from("/nonexistent/main.ts"), Some(&url)).await;
    crate::db::open_read_write(&h._dir.path().join("host.db"))
        .unwrap()
        .execute(
            "insert into terminal_sessions (id, origin_workspace_id, status, created_at)
             values ('t1', 'w1', 'active', 1)",
            [],
        )
        .unwrap();
    let hooked = h
        .call(
            "notifications.hook",
            json!({"terminalId":"t1","eventType":"Start","agent":{"agentId":"claude","sessionId":"s-1"}}),
        )
        .await
        .unwrap();
    assert_eq!(hooked, json!({"success":true,"ignored":false}));
    let kinds = |seen: &crate::bridge::testing::Seen| -> Vec<String> {
        let seen = seen.lock().unwrap();
        seen.iter()
            .flat_map(|(_, body)| body["messages"].as_array().cloned().unwrap_or_default())
            .map(|m| m["kind"].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    for _ in 0..100 {
        if kinds(&seen).contains(&"agentLifecycle".to_owned()) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let kinds = kinds(&seen);
    let lifecycle = kinds
        .iter()
        .position(|k| k == "agentLifecycle")
        .expect("lifecycle sent");
    let copy = kinds
        .iter()
        .position(|k| k == "agentBindings")
        .expect("bindings sent");
    assert!(copy < lifecycle, "{kinds:?}");
    let messages: Vec<Value> = seen
        .lock()
        .unwrap()
        .iter()
        .flat_map(|(_, body)| body["messages"].as_array().cloned().unwrap_or_default())
        .collect();
    let event = &messages
        .iter()
        .find(|m| m["kind"] == "agentLifecycle")
        .unwrap()["event"];
    assert_eq!(event["eventType"], "Start");
    assert_eq!(event["workspaceId"], "w1");
    let copy = messages
        .iter()
        .find(|m| m["kind"] == "agentBindings")
        .unwrap();
    assert_eq!(copy["bindings"][0]["terminalId"], "t1");
    h.layer.stop().await;
}

/// `/next/terminals/{action}` without a daemon: the store, the chats' copy, refused input and a
/// create that fails the way host-service's own one returns it.
#[tokio::test]
async fn the_local_api_answers_what_host_service_functions_return() {
    use crate::terminal_api::{BadInput, handle};
    let h = host_with(PathBuf::from("/nonexistent/main.ts"), None).await;
    crate::db::open_read_write(&h._dir.path().join("host.db"))
        .unwrap()
        .execute(
            "insert into terminal_sessions (id, origin_workspace_id, status, created_at)
             values ('t1', 'w1', 'active', 1)",
            [],
        )
        .unwrap();
    let layer = &h.layer;
    let ok = json!({"ok": true});
    let call = |action: &'static str, input: Value| async move {
        handle(layer, action, input).await.expect("known action")
    };

    let event = json!({"terminalId":"t1","workspaceId":"w1","eventType":"Start",
        "agentId":"claude","launchId":"l-1","occurredAt":5});
    assert_eq!(call("recordEvent", event).await, Ok(ok.clone()));
    let found = call("findActive", json!({"workspaceId":"w1","agentId":"claude"}))
        .await
        .unwrap();
    assert_eq!(found["binding"]["terminalId"], "t1");

    let chat = json!({"terminalId":"c1","workspaceId":"w1","eventType":"Start",
        "agentId":"claude","occurredAt":6,"chatSessionId":"chat-1"});
    assert_eq!(call("recordEvent", chat).await, Ok(ok.clone()));
    let update = json!({"terminalId":"c1","queuedPrompts":2,"account":null});
    assert_eq!(call("updateChat", update).await, Ok(ok.clone()));
    let shown = layer.store.get_chat("c1").unwrap();
    assert_eq!((shown.queued_prompts, shown.account), (Some(2), None));
    assert_eq!(
        call("endChat", json!({"terminalId":"c1"})).await,
        Ok(ok.clone())
    );
    assert!(layer.store.get_chat("c1").is_none());

    // A send to an agent the caller expected, after another launch took the terminal.
    let stale = json!({"terminalId":"t1","workspaceId":"w1","text":"hi","submit":true,
        "expectedAgent":{"terminalId":"t1","workspaceId":"w1","agentId":"claude","launchId":"l-0"}});
    let refused = call("sendAgent", stale).await.unwrap();
    assert_eq!(refused["kind"], "SESSION_NOT_ACTIVE");
    let elsewhere = json!({"terminalId":"t1","workspaceId":"w2","text":"hi","submit":true});
    let refused = call("sendAgent", elsewhere).await.unwrap();
    assert_eq!(refused["kind"], "SESSION_WRONG_WORKSPACE");

    assert_eq!(
        call("markDisposed", json!({"terminalId":"t1"})).await,
        Ok(ok.clone())
    );
    let gone = call("findActive", json!({"workspaceId":"w1","agentId":"claude"}))
        .await
        .unwrap();
    assert_eq!(gone, json!({"binding": null}));

    assert_eq!(
        call("list", json!({"workspaceId":"w1"})).await,
        Ok(json!([]))
    );
    let created = call("create", json!({"terminalId":"t2","workspaceId":"w1"}))
        .await
        .unwrap();
    assert!(created["kind"].is_string(), "{created}");
    assert!(created["error"].is_string(), "{created}");

    assert!(matches!(
        call("recordEvent", json!({"terminalId":"t1"})).await,
        Err(BadInput(_))
    ));
    assert!(handle(layer, "nope", json!({})).await.is_none());
    h.layer.stop().await;
}

/// `ORGANON_NEXT_SESSION_ACCOUNT=1` (7-11c): the hook's account comes from this host, and a case
/// it does not model, or the flag off, still asks the original.
#[tokio::test]
async fn the_hook_captures_a_session_account_here_behind_its_flag() {
    use crate::terminal_agents::hook::Effects;
    struct Original;
    impl Effects for Original {
        fn capture_account(
            &self,
            _agent: Option<&str>,
            _profile: &str,
            _api_key: bool,
        ) -> futures_util::future::BoxFuture<'static, Option<Value>> {
            Box::pin(async { Some(json!("original")) })
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().to_str().unwrap().to_owned();
    std::fs::create_dir(dir.path().join(".claude")).unwrap();
    std::fs::write(
        dir.path().join(".claude.json"),
        r#"{"oauthAccount":{"emailAddress":"default@example.com","accountUuid":"u-default"}}"#,
    )
    .unwrap();
    let effects = |capture: bool| super::HookEffects {
        layer: &Original,
        capture: capture.then(|| (home.clone(), Default::default())),
    };
    let here = effects(true)
        .capture_account(Some("claude"), "", false)
        .await;
    assert_eq!(
        here.as_ref().and_then(|a| a.get("email")),
        Some(&json!("default@example.com"))
    );
    assert_eq!(
        effects(true)
            .capture_account(Some("claude"), "relative", false)
            .await,
        Some(json!("original"))
    );
    assert_eq!(
        effects(false)
            .capture_account(Some("claude"), "", false)
            .await,
        Some(json!("original"))
    );
}
