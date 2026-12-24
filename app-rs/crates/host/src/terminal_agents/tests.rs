//! host-service's `store`, `persistence`, `daemon-loss-sweep`, `transcript-path` and
//! `terminal-agents` router tests that need no agent launch, on a migrated temporary database.

use super::persistence::{self, MoveStopped, Seed, Seeded};
use super::*;
use rusqlite::params;
use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

struct Db {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

fn db() -> Db {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("host.db");
    let migrations =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../app/packages/host-service/drizzle");
    crate::migrate::migrate(&path, &migrations, None, 1).unwrap();
    crate::db::open_read_write(&path)
        .unwrap()
        .execute(
            "insert into workspaces (id, worktree_path, branch, name, type, created_at)
             values ('w1', '/tmp/w1', 'main', 'w1', 'worktree', 1)",
            [],
        )
        .unwrap();
    Db { _dir: dir, path }
}

fn store(db: &Db) -> Store {
    Store::open(db.path.clone(), "/Users/me".into()).unwrap()
}

fn terminal(store: &Store, id: &str, workspace: Option<&str>, status: &str) {
    store
        .db(|c| {
            c.execute(
                "insert into terminal_sessions (id, origin_workspace_id, status, created_at)
                 values (?1, ?2, ?3, 1)",
                params![id, workspace, status],
            )
        })
        .unwrap();
}

fn event(terminal: &str, kind: &str, agent: Option<&str>, session: Option<&str>, at: i64) -> Event {
    Event {
        terminal_id: terminal.into(),
        workspace_id: "w1".into(),
        event_type: kind.into(),
        agent_id: agent.map(Into::into),
        agent_session_id: session.map(Into::into),
        occurred_at: at,
        ..Event::default()
    }
}

fn row(store: &Store, terminal: &str) -> Option<Binding> {
    store.db(|c| persistence::get(c, terminal)).unwrap()
}

fn agent_config(
    store: &Store,
    id: &str,
    preset: &str,
    label: &str,
    resume: &str,
    env: &str,
    order: i64,
) {
    store
        .db(|c| {
            c.execute(
                "insert into host_agent_configs (id, preset_id, label, command, args_json,
                   prompt_transport, prompt_args_json, resume_args_json, fork_args_json, env_json,
                   display_order, created_at, updated_at)
                 values (?1, ?2, ?3, 'x', '[]', 'argv', '[]', ?4, '[]', ?5, ?6, 1, 1)",
                params![id, preset, label, resume, env, order],
            )
        })
        .unwrap();
}

#[test]
fn a_shell_that_exits_by_itself_is_not_resumed_and_a_killed_one_is() {
    let db = db();
    let s = store(&db);
    let exit = |terminal: &str, signal: i64, at: i64| {
        let reason = crate::terminal::exit_end_reason(signal);
        s.db(|c| persistence::mark_ended(c, terminal, reason, at))
            .unwrap();
        let candidate = s
            .db(|c| persistence::find_resume_candidate(c, "w1", terminal))
            .unwrap();
        (row(&s, terminal).unwrap().end_reason, candidate.is_some())
    };
    for (id, session) in [("typed", "s1"), ("killed", "s2"), ("quit", "s3")] {
        terminal(&s, id, Some("w1"), "active");
        s.record_event(event(id, "Start", Some("claude"), Some(session), 100))
            .unwrap();
    }

    assert_eq!(
        exit("typed", 0, 1_000),
        (Some("detached".into()), false),
        "`exit` typed in the shell"
    );
    assert_eq!(
        exit("killed", 1, 1_000),
        (Some("terminal-exited".into()), true),
        "a shell killed by SIGHUP"
    );
    // The agent's SessionEnd, then `exit` in its shell well inside the death-gasp window.
    s.record_event(event("quit", "Detached", Some("claude"), Some("s3"), 1_000))
        .unwrap();
    assert_eq!(exit("quit", 0, 2_000), (Some("detached".into()), false));
}

#[test]
fn an_ended_row_changes_reason_only_for_a_death_gasp_or_a_dispose() {
    let db = db();
    let s = store(&db);
    terminal(&s, "t1", Some("w1"), "active");
    s.record_event(event("t1", "Start", Some("claude"), Some("s1"), 100))
        .unwrap();
    let mark = |reason: &str, at: i64| {
        s.db(|c| persistence::mark_ended(c, "t1", reason, at))
            .unwrap()
    };
    assert_eq!(mark("detached", 1_000).as_deref(), Some("w1"));
    assert_eq!(
        mark("terminal-exited", 31_001),
        None,
        "a detach 30 s before is a real quit"
    );
    assert_eq!(
        row(&s, "t1").unwrap().end_reason.as_deref(),
        Some("detached")
    );
    assert_eq!(
        mark("terminal-exited", 31_000).as_deref(),
        Some("w1"),
        "the death gasp"
    );
    let ended = row(&s, "t1").unwrap();
    assert_eq!(
        (ended.ended_at, ended.end_reason.as_deref()),
        (Some(1_000), Some("terminal-exited"))
    );
    assert_eq!(mark("detached", 40_000), None, "terminal-exited is sticky");
    assert_eq!(
        mark("disposed", 40_000).as_deref(),
        Some("w1"),
        "a kill of a resumable one"
    );
    assert_eq!(mark("terminal-exited", 40_000), None, "disposed is final");
    assert_eq!(
        s.db(|c| persistence::mark_ended(c, "nope", "disposed", 1))
            .unwrap(),
        None
    );
}

#[test]
fn a_resume_candidate_is_claimed_once_and_its_chain_followed() {
    let db = db();
    let s = store(&db);
    for t in ["t1", "t2", "t3"] {
        terminal(&s, t, Some("w1"), "active");
    }
    s.record_event(event("t1", "Start", Some("claude"), Some("s1"), 100))
        .unwrap();
    s.mark_terminal_exited("t1").unwrap();
    let found = s
        .db(|c| persistence::find_resume_candidate(c, "w1", "t1"))
        .unwrap()
        .unwrap();
    assert_eq!(found.agent_session_id.as_deref(), Some("s1"));
    assert!(
        s.db(|c| persistence::find_resume_candidate(c, "w2", "t1"))
            .unwrap()
            .is_none()
    );
    let claimed = s
        .db(|c| persistence::claim_resume_candidate(c, "w1", "t1"))
        .unwrap();
    assert_eq!(claimed.unwrap().end_reason.as_deref(), Some("resumed"));
    assert!(
        s.db(|c| persistence::claim_resume_candidate(c, "w1", "t1"))
            .unwrap()
            .is_none()
    );
    s.db(|c| persistence::unclaim_resume_candidate(c, "t1"))
        .unwrap();
    assert!(
        s.db(|c| persistence::claim_resume_candidate(c, "w1", "t1"))
            .unwrap()
            .is_some()
    );
    s.db(|c| persistence::mark_resumed_into(c, "t1", "t2"))
        .unwrap();
    s.record_event(event("t2", "Start", Some("claude"), Some("s1"), 200))
        .unwrap();
    s.mark_terminal_exited("t2").unwrap();
    s.db(|c| persistence::claim_resume_candidate(c, "w1", "t2"))
        .unwrap();
    s.db(|c| persistence::mark_resumed_into(c, "t2", "t3"))
        .unwrap();
    assert_eq!(
        s.db(|c| persistence::resumed_successor_terminal(c, "w1", "t1"))
            .unwrap()
            .as_deref(),
        Some("t3")
    );
    assert_eq!(
        s.db(|c| persistence::resumed_successor_terminal(c, "w1", "t3"))
            .unwrap(),
        None
    );
    agent_config(&s, "cfg-1", "claude", "Claude", r#"["--resume"]"#, "{}", 0);
    assert_eq!(
        queries::resumed_successor(&s, "w1", "t1").unwrap(),
        Some(queries::Successor {
            terminal_id: "t3".into(),
            label: "Claude".into()
        })
    );
    assert_eq!(
        s.db(|c| persistence::find_move_stopped(c, "w1", "t1", 0))
            .unwrap(),
        Some(MoveStopped::Resumed("t2".into()))
    );
}

#[test]
fn a_resume_candidate_names_the_agent_config_that_can_resume_it() {
    let db = db();
    let s = store(&db);
    terminal(&s, "t1", Some("w1"), "active");
    s.record_event(event("t1", "Start", Some("claude"), Some("s1"), 100))
        .unwrap();
    assert!(
        queries::resume_candidate(&s, "w1", "t1").unwrap().is_none(),
        "still live"
    );
    s.mark_terminal_exited("t1").unwrap();
    let none = queries::resume_candidate(&s, "w1", "t1").unwrap().unwrap();
    assert_eq!(
        (none.agent.as_str(), none.resume_supported),
        ("claude", false)
    );
    // A custom provider shares Claude's preset but is never picked by it.
    agent_config(
        &s,
        "custom",
        "claude",
        "9Router",
        r#"["--resume"]"#,
        r#"{"ORGANON_PROVIDER_KEY":"k"}"#,
        0,
    );
    agent_config(
        &s,
        "cfg-2",
        "claude",
        "Claude Code",
        r#"["--resume"]"#,
        "{}",
        1,
    );
    let found = queries::resume_candidate(&s, "w1", "t1").unwrap().unwrap();
    assert_eq!(
        (
            found.agent.as_str(),
            found.agent_label.as_str(),
            found.resume_supported
        ),
        ("cfg-2", "Claude Code", true)
    );
    let by_id = s
        .db(|c| persistence::resolve_agent_config(c, "custom"))
        .unwrap()
        .unwrap();
    assert_eq!(by_id.label, "9Router", "by its own id it is found");
}

#[test]
fn a_seed_lands_only_on_this_workspace_s_unbound_terminal() {
    let db = db();
    let s = store(&db);
    terminal(&s, "t1", Some("w1"), "active");
    terminal(&s, "t2", Some("w1"), "active");
    assert_eq!(
        queries::seed_resume_candidate(&s, "w2", "t1", "claude", "s1", None).unwrap(),
        None
    );
    assert_eq!(
        queries::seed_resume_candidate(&s, "w1", "t9", "claude", "s1", None).unwrap(),
        None
    );
    assert_eq!(
        queries::seed_resume_candidate(&s, "w1", "t1", "claude", "s1", Some("claude")).unwrap(),
        Some(true)
    );
    let seeded = row(&s, "t1").unwrap();
    assert_eq!(
        (
            seeded.last_event_type.as_str(),
            seeded.end_reason.as_deref()
        ),
        ("Stop", Some("terminal-exited"))
    );
    s.record_event(event("t2", "Start", Some("codex"), Some("s2"), 100))
        .unwrap();
    let seed = Seed {
        terminal: "t2",
        workspace: "w1",
        agent: "claude",
        session: "s9",
        definition: None,
        at: 1,
    };
    assert_eq!(
        s.db(|c| persistence::seed_ended(c, &seed)).unwrap(),
        Seeded::AlreadyBound
    );
    assert!(queries::get(&s, "w1", "t1").unwrap().is_some());
    assert!(queries::get(&s, "w2", "t1").unwrap().is_none());
}

#[test]
fn live_reads_join_the_terminal_and_the_sweep_cleans_up() {
    let db = db();
    let s = store(&db);
    terminal(&s, "live", Some("w1"), "active");
    terminal(&s, "gone", Some("w1"), "exited");
    terminal(&s, "orphan", None, "active");
    for (t, at) in [("live", 100), ("gone", 200), ("orphan", 300)] {
        s.record_event(event(t, "Start", Some("claude"), Some(t), at))
            .unwrap();
    }
    let ids = |v: Vec<Binding>| v.into_iter().map(|b| b.terminal_id).collect::<Vec<_>>();
    assert_eq!(ids(s.list().unwrap()), vec!["live"]);
    assert_eq!(
        ids(s.list_by_workspace("w1", &ListFilter::default()).unwrap()),
        vec!["live"]
    );
    let codex = ListFilter {
        agent_id: Some("codex".into()),
        ..ListFilter::default()
    };
    assert!(s.list_by_workspace("w1", &codex).unwrap().is_empty());
    assert_eq!(
        s.find_active("w1", "claude", None)
            .unwrap()
            .unwrap()
            .terminal_id,
        "live"
    );
    assert!(
        s.find_active("w1", "claude", Some("custom:x"))
            .unwrap()
            .is_none()
    );
    s.db(|c| persistence::sweep_defunct(c, 999)).unwrap();
    assert!(
        row(&s, "orphan").is_none(),
        "a workspace-less terminal's row is dropped"
    );
    let gone = row(&s, "gone").unwrap();
    assert_eq!(
        (gone.ended_at, gone.end_reason.as_deref()),
        (Some(999), Some("terminal-exited"))
    );
    assert_eq!(row(&s, "live").unwrap().ended_at, None);
    // A new store starts with the live rows.
    assert_eq!(
        store(&db).lock().by_terminal.keys().collect::<Vec<_>>(),
        vec!["live"]
    );
}

#[test]
fn events_keep_resume_state_and_identity_as_host_service_does() {
    let db = db();
    let s = store(&db);
    terminal(&s, "t1", Some("w1"), "active");
    let mut changes = s.subscribe();
    s.record_event(event("t1", "Stop", None, None, 50)).unwrap();
    assert!(
        row(&s, "t1").is_none(),
        "no agent id and nothing bound: ignored"
    );
    s.record_event(event("t1", "Start", Some("claude"), Some("s1"), 100))
        .unwrap();
    s.record_event(event("t1", "UserPromptSubmit", None, None, 150))
        .unwrap();
    s.record_event(event("t1", "Attached", Some("claude"), Some("s1"), 160))
        .unwrap();
    let b = s.get("t1").unwrap().unwrap();
    assert_eq!(
        (b.last_event_type.as_str(), b.started_at),
        ("UserPromptSubmit", 100),
        "Attached keeps the state"
    );
    s.record_event(event("t1", "Start", Some("claude"), Some("s2"), 200))
        .unwrap();
    assert_eq!(
        s.get("t1").unwrap().unwrap().started_at,
        200,
        "a new session starts again"
    );
    // An agent swap does not inherit the old one's session or definition.
    let mut swap = event("t1", "Start", Some("codex"), None, 250);
    swap.definition_id = None;
    s.record_event(swap).unwrap();
    assert_eq!(s.get("t1").unwrap().unwrap().agent_session_id, None);
    // A straggler within 30 s of the end leaves the resume state; a new session revives it.
    s.record_event(event("t1", "Start", Some("claude"), Some("s3"), 300))
        .unwrap();
    s.record_event(event("t1", "exit", None, None, 1_000))
        .unwrap();
    assert!(s.get("t1").unwrap().is_none());
    s.record_event(event("t1", "Stop", Some("claude"), Some("s3"), 20_000))
        .unwrap();
    assert_eq!(
        row(&s, "t1").unwrap().end_reason.as_deref(),
        Some("terminal-exited")
    );
    s.record_event(event("t1", "Stop", Some("claude"), Some("s4"), 20_000))
        .unwrap();
    assert_eq!(
        row(&s, "t1").unwrap().ended_at,
        None,
        "another session revives it"
    );
    s.record_event(event("t1", "Detached", None, None, 21_000))
        .unwrap();
    s.record_event(event("t1", "Stop", Some("claude"), Some("s4"), 52_000))
        .unwrap();
    assert_eq!(
        row(&s, "t1").unwrap().ended_at,
        None,
        "well past the end it revives"
    );
    let mut seen = 0;
    while let Ok(workspace) = changes.try_recv() {
        assert_eq!(workspace, "w1");
        seen += 1;
    }
    assert!(seen >= 8, "a change per mutation: {seen}");
}

#[test]
fn a_transcript_path_stays_with_its_session() {
    let db = db();
    let s = store(&db);
    terminal(&s, "t1", Some("w1"), "active");
    s.record_event(event("t1", "Start", Some("claude"), Some("s1"), 100))
        .unwrap();
    s.db(|c| persistence::record_transcript_path(c, "t1", "s0", "/old.jsonl"))
        .unwrap();
    s.db(|c| persistence::record_transcript_path(c, "t1", "s1", "/a.jsonl"))
        .unwrap();
    let path = |s: &Store| -> Option<String> {
        s.db(|c| {
            c.query_row(
                "select transcript_path from terminal_agent_bindings",
                [],
                |r| r.get(0),
            )
        })
        .unwrap()
    };
    assert_eq!(path(&s).as_deref(), Some("/a.jsonl"));
    s.record_event(event("t1", "Stop", Some("claude"), Some("s1"), 200))
        .unwrap();
    assert_eq!(
        path(&s).as_deref(),
        Some("/a.jsonl"),
        "same session keeps it"
    );
    s.record_event(event("t1", "Start", Some("claude"), Some("s2"), 300))
        .unwrap();
    assert_eq!(path(&s), None, "the next session reports its own");
}

#[test]
fn chats_are_listed_after_the_terminal_rows() {
    let db = db();
    let s = store(&db);
    terminal(&s, "t1", Some("w1"), "active");
    s.record_event(event("t1", "Start", Some("claude"), Some("s1"), 100))
        .unwrap();
    s.record_chat_event(
        event("c2", "Start", Some("codex"), Some("x"), 100),
        "chat-2",
    );
    s.record_chat_event(event("c1", "Start", Some("claude"), None, 100), "chat-1");
    s.record_chat_event(event("t1", "Start", Some("claude"), None, 100), "chat-t1");
    s.update_chat("c2", None, Some(vec![Value::from("task")]), Some(2));
    s.record_chat_event(event("c2", "Stop", Some("codex"), None, 200), "chat-2");
    let chat = s.get_chat("c2").unwrap();
    assert_eq!(
        (
            chat.started_at,
            chat.queued_prompts,
            chat.background_tasks.map(|t| t.len())
        ),
        (100, Some(2), Some(1))
    );
    s.update_chat("c2", None, Some(vec![]), Some(0));
    let chat = s.get_chat("c2").unwrap();
    assert_eq!((chat.queued_prompts, chat.background_tasks), (None, None));
    let ids: Vec<String> = s
        .list()
        .unwrap()
        .into_iter()
        .map(|b| b.terminal_id)
        .collect();
    assert_eq!(
        ids,
        vec!["t1", "c2", "c1"],
        "a terminal row wins over its chat, chats in order"
    );
    assert_eq!(s.terminal_of_chat("chat-1").as_deref(), Some("c1"));
    assert_eq!(
        s.get_chat_or_terminal_agent("c1")
            .unwrap()
            .unwrap()
            .chat_session_id
            .as_deref(),
        Some("chat-1")
    );
    s.clear_workspace_statuses("w1", None).unwrap();
    assert_eq!(s.get_chat("c1").unwrap().last_event_type, "Stop");
    assert_eq!(s.get("t1").unwrap().unwrap().last_event_type, "Stop");
    assert_eq!(
        row(&s, "t1").unwrap().last_event_type,
        "Stop",
        "written through"
    );
    s.end_chat("c1");
    assert!(!s.has_chat("c1"));
}

fn hook(subagent: &str, kind: &str, hint: Hint, at: i64) -> SubagentHook {
    SubagentHook {
        terminal_id: "t1".into(),
        workspace_id: "w1".into(),
        event_type: kind.into(),
        subagent_id: subagent.into(),
        agent_type: Some("Explore".into()),
        hint: Hint {
            subagent_id: subagent.into(),
            ..hint
        },
        occurred_at: at,
    }
}

#[test]
fn subagents_live_under_their_parent_and_only_trusted_paths_are_kept() {
    let db = db();
    let s = store(&db);
    terminal(&s, "t1", Some("w1"), "active");
    let now = now();
    assert!(s.record_subagent_hook(hook("a", "SubagentStart", Hint::default(), now)));
    assert!(s.get_subagent("t1", "a").is_none(), "no parent, no roster");
    s.record_event(event("t1", "Start", Some("claude"), Some("s1"), now))
        .unwrap();
    let parent = Hint {
        session_id: Some("s1".into()),
        transcript_path: Some("/Users/me/.claude/projects/p/s1.jsonl".into()),
        ..Hint::default()
    };
    assert!(s.record_subagent_hook(hook("a", "PreToolUse", parent.clone(), now)));
    assert_eq!(
        s.get_subagent("t1", "a")
            .unwrap()
            .transcript_path
            .as_deref(),
        Some("/Users/me/.claude/projects/p/s1/subagents/agent-a.jsonl")
    );
    let other = Hint {
        session_id: Some("s9".into()),
        ..Hint::default()
    };
    assert!(
        !s.record_subagent_hook(hook("b", "PreToolUse", other, now)),
        "another session's child"
    );
    let outside = Hint {
        agent_transcript_path: Some("/etc/../tmp/x.jsonl".into()),
        ..Hint::default()
    };
    assert!(s.record_subagent_hook(hook("c", "PreToolUse", outside, now)));
    assert_eq!(
        s.get_subagent("t1", "c").unwrap().transcript_path,
        None,
        "not under home"
    );
    let live = s.get("t1").unwrap().unwrap().subagents.unwrap();
    assert_eq!(
        live.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
        vec!["a", "c"]
    );
    assert!(s.record_subagent_hook(hook("a", "SubagentStop", Hint::default(), now)));
    assert!(
        s.get_subagent("t1", "a").unwrap().ended_at.is_some(),
        "ended but addressable"
    );
    assert_eq!(s.get("t1").unwrap().unwrap().subagents.unwrap().len(), 1);
    for i in 0..70 {
        s.record_subagent_event(SubagentEvent {
            terminal_id: "t1".into(),
            workspace_id: "w1".into(),
            event_type: "PreToolUse".into(),
            subagent_id: format!("n{i}"),
            occurred_at: now,
            ..SubagentEvent::default()
        });
    }
    assert_eq!(
        s.lock().subagents["t1"].len(),
        MAX_SUBAGENTS_PER_TERMINAL,
        "the oldest made room"
    );
    s.record_subagent_event(SubagentEvent {
        terminal_id: "t1".into(),
        workspace_id: "w1".into(),
        event_type: "PreToolUse".into(),
        subagent_id: "stale".into(),
        occurred_at: now - SUBAGENT_STALE_MS - 1,
        ..SubagentEvent::default()
    });
    assert!(
        s.get_subagent("t1", "stale").is_none(),
        "a quiet child is pruned on read"
    );
    s.record_event(event("t1", "Start", Some("claude"), Some("s2"), now))
        .unwrap();
    assert!(
        s.get("t1").unwrap().unwrap().subagents.is_none(),
        "a new session orphans the roster"
    );
}

#[test]
fn only_a_jsonl_under_home_is_a_trusted_transcript() {
    for (path, trusted) in [
        ("/Users/me/.claude/x.jsonl", true),
        ("/Users/me/a/../b.jsonl", true),
        ("/Users/me/../other/x.jsonl", false),
        ("/Users/meow/x.jsonl", false),
        ("relative/x.jsonl", false),
        ("/Users/me/x.json", false),
    ] {
        assert_eq!(
            is_trusted_transcript_path(path, "/Users/me"),
            trusted,
            "{path}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn the_daemon_loss_sweep_marks_only_what_no_daemon_owns() {
    let db = db();
    let s = store(&db);
    for t in ["kept", "lost", "respawned", "unbound"] {
        terminal(&s, t, Some("w1"), "active");
    }
    for t in ["kept", "lost", "respawned"] {
        s.record_event(event(t, "Start", Some("claude"), Some(t), 100))
            .unwrap();
    }
    let terminals: Vec<String> = ["kept", "lost", "respawned", "unbound"]
        .map(String::from)
        .to_vec();
    let s = std::sync::Arc::new(s);
    let respawn = s.clone();
    let alive = move || -> futures_util::future::BoxFuture<'static, Option<HashSet<String>>> {
        // A new session starts in "respawned" while the sweep waits.
        respawn
            .record_event(event(
                "respawned",
                "Start",
                Some("claude"),
                Some("new"),
                200,
            ))
            .unwrap();
        Box::pin(async { Some(HashSet::from(["kept".to_owned()])) })
    };
    sweep::after_daemon_loss(&s, &terminals, alive, 3, Duration::from_millis(10)).await;
    assert_eq!(row(&s, "kept").unwrap().ended_at, None);
    assert_eq!(
        row(&s, "lost").unwrap().end_reason.as_deref(),
        Some("terminal-exited")
    );
    assert_eq!(
        row(&s, "respawned").unwrap().ended_at,
        None,
        "its new session is left alone"
    );
    // No daemon answers: every one with a session is marked.
    s.record_event(event("kept", "Start", Some("claude"), Some("k2"), 300))
        .unwrap();
    let none = || -> futures_util::future::BoxFuture<'static, Option<HashSet<String>>> {
        Box::pin(async { None })
    };
    sweep::after_daemon_loss(&s, &["kept".to_owned()], none, 3, Duration::from_millis(10)).await;
    assert_eq!(
        row(&s, "kept").unwrap().end_reason.as_deref(),
        Some("terminal-exited")
    );
}

#[test]
fn an_empty_parent_session_does_not_filter_children() {
    let db = db();
    let s = store(&db);
    terminal(&s, "t1", Some("w1"), "active");
    s.record_event(event("t1", "Start", Some("claude"), Some(""), now()))
        .unwrap();
    let other = Hint {
        session_id: Some("s9".into()),
        ..Hint::default()
    };
    assert!(s.record_subagent_hook(hook("a", "PreToolUse", other, now())));
    assert!(s.get_subagent("t1", "a").is_some());
}

// --- 6-4d-3c: the agent CLIs' session stores, subagent transcripts and the hook ---

use super::harness_sessions::{SessionRef, has_session, read_transcript, read_turns_from_tail};
use super::hook::{
    Effects, HookInput, Lifecycle, hook as run_hook, map_event_type, verify_attribution_token,
};
use std::sync::Mutex as StdMutex;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn the_parsers_match_host_service_s_recording() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/terminal_agents");
    let read = |name: &str| -> Value {
        serde_json::from_str(&std::fs::read_to_string(dir.join(name)).unwrap()).unwrap()
    };
    let (scenario, recording) = (read("scenario.json"), read("recording.json"));
    for (case, expected) in scenario["turns"]
        .as_array()
        .unwrap()
        .iter()
        .zip(recording["turns"].as_array().unwrap())
    {
        let turns = harness_sessions::turns_for_tests(
            case["agent"].as_str().unwrap(),
            case["raw"].as_str().unwrap(),
        );
        assert_eq!(
            serde_json::to_value(turns).unwrap(),
            *expected,
            "{}",
            case["agent"]
        );
    }
    for (i, (case, expected)) in scenario["subagents"]
        .as_array()
        .unwrap()
        .iter()
        .zip(recording["subagents"].as_array().unwrap())
        .enumerate()
    {
        let raw = case["raw"].as_str().unwrap();
        let (entries, description) = match case["parser"].as_str().unwrap() {
            "claude" => (subagent_transcript::parse_claude(raw), None),
            "codex" => subagent_transcript::parse_codex(raw),
            _ => subagent_transcript::parse_generic(raw),
        };
        let mut got = serde_json::json!({ "entries": entries });
        if let Some(d) = description {
            got["description"] = d.into();
        }
        assert_eq!(got, *expected, "subagent case {i}");
    }
    for (input, expected) in scenario["summaries"]
        .as_array()
        .unwrap()
        .iter()
        .zip(recording["summaries"].as_array().unwrap())
    {
        let input = (!input.is_null()).then_some(input);
        assert_eq!(
            subagent_transcript::summarize_tool_input(input),
            expected.as_str().unwrap(),
            "{input:?}"
        );
    }
    for (path, expected) in scenario["dirNames"]
        .as_array()
        .unwrap()
        .iter()
        .zip(recording["dirNames"].as_array().unwrap())
    {
        assert_eq!(
            harness_sessions::claude_project_dir_name(path.as_str().unwrap()),
            expected.as_str().unwrap()
        );
    }
    for (name, expected) in scenario["events"]
        .as_array()
        .unwrap()
        .iter()
        .zip(recording["events"].as_array().unwrap())
    {
        assert_eq!(
            map_event_type(name.as_str().unwrap()),
            expected.as_str(),
            "{name}"
        );
    }
}

fn claude_line(kind: &str, text: &str) -> String {
    serde_json::json!({"type": kind, "sessionId": "s1", "message": {"content": text}}).to_string()
}

#[test]
fn a_claude_session_is_found_under_its_account_then_the_default() {
    let home = tempfile::tempdir().unwrap();
    let home_s = text(home.path());
    let worktree = home.path().join("repo");
    std::fs::create_dir_all(&worktree).unwrap();
    let real = std::fs::canonicalize(&worktree).unwrap();
    let project = harness_sessions::claude_project_dir_name(&text(&real));
    let account = home.path().join("profiles/work");
    let mut r = SessionRef {
        agent_id: Some("claude".into()),
        session_id: Some("s1".into()),
        worktree_path: Some(text(&worktree)),
        env: [("CLAUDE_CONFIG_DIR".to_owned(), text(&account))].into(),
        ..SessionRef::default()
    };
    assert_eq!(
        has_session(&r, &home_s),
        None,
        "the account folder is not there"
    );
    std::fs::create_dir_all(account.join("projects").join(&project)).unwrap();
    assert_eq!(
        has_session(&r, &home_s),
        Some(false),
        "searched and the project is there"
    );
    // A session started before the account switched keeps writing in the default store.
    write(
        &home.path().join(".claude/projects/elsewhere/s1.jsonl"),
        &claude_line("user", "old store"),
    );
    assert_eq!(
        read_transcript(&r, 1000, &home_s).unwrap().text,
        "User: old store"
    );
    assert_eq!(
        has_session(&r, &home_s),
        Some(false),
        "a relaunch looks in the account only"
    );
    write(
        &account.join("projects").join(&project).join("s1.jsonl"),
        &claude_line("assistant", "here"),
    );
    assert_eq!(has_session(&r, &home_s), Some(true));
    assert_eq!(
        read_transcript(&r, 1000, &home_s).unwrap().text,
        "Assistant: here"
    );
    r.worktree_path = None;
    assert_eq!(
        read_transcript(&r, 1000, &home_s).unwrap().text,
        "Assistant: here",
        "by id alone"
    );
    r.session_id = Some("../s1".into());
    assert_eq!(read_transcript(&r, 1000, &home_s), None, "an unsafe id");
    assert_eq!(has_session(&r, &home_s), None);
}

#[test]
fn a_reported_path_is_read_only_when_it_names_the_session() {
    let home = tempfile::tempdir().unwrap();
    let home_s = text(home.path());
    let odd = home.path().join("odd/name.jsonl");
    write(&odd, &claude_line("user", "from the hook"));
    let mut r = SessionRef {
        agent_id: Some("claude".into()),
        session_id: Some("s1".into()),
        reported_path: Some(text(&odd)),
        ..SessionRef::default()
    };
    assert_eq!(
        read_transcript(&r, 1000, &home_s).unwrap().text,
        "User: from the hook"
    );
    r.session_id = Some("s2".into());
    assert_eq!(
        read_transcript(&r, 1000, &home_s),
        None,
        "the file names another session"
    );
    let outside = tempfile::tempdir().unwrap();
    let foreign = outside.path().join("s3.jsonl");
    write(
        &foreign,
        &claude_line("user", "outside").replace("s1", "s3"),
    );
    r.session_id = Some("s3".into());
    r.reported_path = Some(text(&foreign));
    assert_eq!(read_transcript(&r, 1000, &home_s), None, "not under home");
    r.agent_id = Some("opencode".into());
    assert_eq!(read_transcript(&r, 1000, &home_s), None, "no file store");
}

fn codex_line(role: &str, text: &str) -> String {
    serde_json::json!({"type": "response_item", "payload": {"type": "message", "role": role,
        "content": [{"type": "input_text", "text": text}]}})
    .to_string()
}

#[test]
fn a_codex_thread_reads_its_newest_rollout() {
    let home = tempfile::tempdir().unwrap();
    let home_s = text(home.path());
    let sessions = home.path().join(".codex/sessions");
    let r = SessionRef {
        agent_id: Some("codex".into()),
        session_id: Some("t-1".into()),
        ..SessionRef::default()
    };
    assert_eq!(has_session(&r, &home_s), None);
    std::fs::create_dir_all(sessions.join("2026/09/01")).unwrap();
    assert_eq!(has_session(&r, &home_s), Some(false));
    write(
        &sessions.join("2026/09/01/rollout-2026-09-01T10-00-00-t-1.jsonl"),
        &codex_line("user", "first"),
    );
    write(
        &sessions.join("2026/09/02/rollout-2026-09-02T10-00-00-t-1_r2.jsonl"),
        &codex_line("user", "reverted"),
    );
    write(
        &sessions.join("2026/09/02/rollout-2026-09-02T09-00-00-t-1.jsonl"),
        &codex_line("user", "older"),
    );
    write(
        &sessions.join("2026/09/03/rollout-2026-09-03T00-00-00-t-11.jsonl"),
        &codex_line("user", "other id"),
    );
    assert_eq!(
        read_transcript(&r, 1000, &home_s).unwrap().text,
        "User: reverted"
    );
    assert_eq!(has_session(&r, &home_s), Some(true));
    let zst = SessionRef {
        session_id: Some("t-2".into()),
        ..r.clone()
    };
    write(&sessions.join("2026/09/04/rollout-x-t-2.jsonl.zst"), "");
    assert_eq!(
        has_session(&zst, &home_s),
        Some(true),
        "a compressed rollout is the session"
    );
    assert_eq!(
        read_transcript(&zst, 1000, &home_s),
        None,
        "but cannot be read"
    );
}

#[test]
fn opencode_and_pi_sessions_are_looked_up_in_their_stores() {
    let home = tempfile::tempdir().unwrap();
    let home_s = text(home.path());
    let r = |agent: &str, session: &str| SessionRef {
        agent_id: Some(agent.into()),
        session_id: Some(session.into()),
        ..SessionRef::default()
    };
    assert_eq!(has_session(&r("opencode", "ses_1"), &home_s), None);
    let db = home.path().join(".local/share/opencode/opencode.db");
    std::fs::create_dir_all(db.parent().unwrap()).unwrap();
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch("create table session (id text); insert into session values ('ses_1');")
        .unwrap();
    assert_eq!(has_session(&r("opencode", "ses_1"), &home_s), Some(true));
    assert_eq!(has_session(&r("opencode", "ses_2"), &home_s), Some(false));
    assert_eq!(has_session(&r("pi", "p1"), &home_s), None);
    write(
        &home
            .path()
            .join(".pi/agent/sessions/--repo--/2026_p1.jsonl"),
        "",
    );
    assert_eq!(has_session(&r("pi", "p1"), &home_s), Some(true));
    assert_eq!(has_session(&r("pi", "p2"), &home_s), Some(false));
    assert_eq!(
        has_session(&r("grok", "g1"), &home_s),
        None,
        "kept server-side"
    );
}

#[test]
fn the_tail_read_widens_until_the_budget_is_met() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    let padding = serde_json::json!({"type": "progress", "data": "p".repeat(1000)}).to_string();
    let mut tail = String::new();
    while tail.len() < 4 * 1024 * 1024 - 60_000 {
        tail.push_str(&padding);
        tail.push('\n');
    }
    tail.push_str(&claude_line("assistant", "newest"));
    // This line straddles the first read's boundary, so it is completed by the second.
    let straddling = claude_line("user", &"s".repeat(100_000));
    let body = format!("{}\n{straddling}\n{tail}\n", claude_line("user", "oldest"));
    std::fs::write(&path, &body).unwrap();
    let parse = |raw: &str| harness_sessions::turns_for_tests("claude", raw);
    let path = text(&path);
    assert_eq!(
        read_turns_from_tail(&path, 5, parse).unwrap(),
        "Assistant: newest"
    );
    let all = read_turns_from_tail(&path, 1_000_000, parse).unwrap();
    assert!(
        all.starts_with("User: oldest\n\nUser: sss"),
        "{}",
        &all[..40]
    );
    assert!(all.ends_with("\n\nAssistant: newest"));
    assert_eq!(all.matches("User: ").count(), 2);
    assert_eq!(
        read_turns_from_tail(&text(&dir.path().join("none")), 5, parse),
        None
    );
}

#[test]
fn a_terminal_s_session_is_read_under_its_agent_s_account() {
    let home = tempfile::tempdir().unwrap();
    let home_s = text(home.path());
    let db = db();
    let s = Store::open(db.path.clone(), home_s.clone()).unwrap();
    let worktree = home.path().join("repo");
    std::fs::create_dir_all(&worktree).unwrap();
    s.db(|c| {
        c.execute(
            "update workspaces set worktree_path = ?1",
            [text(&worktree)],
        )
    })
    .unwrap();
    terminal(&s, "t1", Some("w1"), "active");
    let mut start = event("t1", "Start", Some("claude"), Some("s1"), now());
    start.definition_id = Some("work".into());
    s.record_event(start).unwrap();
    let account = home.path().join("work");
    agent_config(
        &s,
        "work",
        "custom",
        "Work",
        "[]",
        &serde_json::json!({"CLAUDE_CONFIG_DIR": text(&account)}).to_string(),
        0,
    );
    let (r, ended) = s.harness_session("t1", None).unwrap().unwrap();
    assert_eq!(
        (r.agent_id.as_deref(), r.session_id.as_deref(), ended),
        (Some("claude"), Some("s1"), None)
    );
    assert_eq!(r.worktree_path, Some(text(&worktree)));
    assert_eq!(
        r.env.get("CLAUDE_CONFIG_DIR"),
        Some(&text(&account)),
        "the agent's own env wins"
    );
    let project = harness_sessions::claude_project_dir_name(&text(
        &std::fs::canonicalize(&worktree).unwrap(),
    ));
    write(
        &account.join("projects").join(project).join("s1.jsonl"),
        &claude_line("user", "work talk"),
    );
    assert_eq!(
        s.live_harness_transcript("t1", None, 1000).as_deref(),
        Some("User: work talk")
    );
    let t = queries::transcript(&s, "w1", "t1", None).unwrap().unwrap();
    assert_eq!(
        (t.text.as_str(), t.harness.as_str()),
        ("User: work talk", "claude")
    );
    assert!(
        queries::transcript(&s, "w2", "t1", None).unwrap().is_none(),
        "another workspace"
    );
    s.mark_terminal_exited("t1").unwrap();
    assert_eq!(
        s.live_harness_transcript("t1", None, 1000),
        None,
        "a shell again"
    );
    assert!(
        queries::transcript(&s, "w1", "t1", None).unwrap().is_some(),
        "an ended one still reads"
    );
    assert!(s.harness_session("t9", None).unwrap().is_none());
}

#[test]
fn a_subagent_transcript_is_read_with_its_harness() {
    let home = tempfile::tempdir().unwrap();
    let home_s = text(home.path());
    let db = db();
    let s = Store::open(db.path.clone(), home_s.clone()).unwrap();
    terminal(&s, "t1", Some("w1"), "active");
    s.record_event(event("t1", "Start", Some("claude"), Some("s1"), now()))
        .unwrap();
    let parent = home.path().join(".claude/projects/p/s1.jsonl");
    let hint = Hint {
        session_id: Some("s1".into()),
        transcript_path: Some(text(&parent)),
        ..Hint::default()
    };
    assert!(s.record_subagent_hook(hook_event("a", hint)));
    let got = s.get_subagent_transcript("t1", "a").unwrap();
    assert_eq!(
        (got.subagent.id.as_str(), got.transcript),
        ("a", None),
        "not written yet"
    );
    let child = home
        .path()
        .join(".claude/projects/p/s1/subagents/agent-a.jsonl");
    write(
        &child,
        &format!(
            "{}\n",
            serde_json::json!({"type": "user", "uuid": "u", "message": {"content": "go"}})
        ),
    );
    write(
        &child.with_file_name("agent-a.meta.json"),
        r#"{"description":"Explore"}"#,
    );
    let t = s
        .get_subagent_transcript("t1", "a")
        .unwrap()
        .transcript
        .unwrap();
    assert_eq!(
        (t.entries.len(), t.description.as_deref(), t.size),
        (1, Some("Explore"), 54)
    );
    assert!(t.mtime_ms > 0.0);
    assert!(s.get_subagent_transcript("t1", "zz").is_none());
    let value = serde_json::to_value(s.get_subagent_transcript("t1", "a").unwrap()).unwrap();
    assert_eq!(
        value["transcript"]["mtimeMs"],
        serde_json::json!(t.mtime_ms)
    );
    assert_eq!(value["subagent"]["id"], "a");
}

fn hook_event(subagent: &str, hint: Hint) -> SubagentHook {
    SubagentHook {
        terminal_id: "t1".into(),
        workspace_id: "w1".into(),
        event_type: "PreToolUse".into(),
        subagent_id: subagent.into(),
        agent_type: None,
        hint: Hint {
            subagent_id: subagent.into(),
            ..hint
        },
        occurred_at: now(),
    }
}

#[derive(Default)]
struct Seen {
    calls: StdMutex<Vec<String>>,
}

impl Effects for Seen {
    fn capture_account(
        &self,
        agent: Option<&str>,
        profile: &str,
        api_key: bool,
    ) -> futures_util::future::BoxFuture<'static, Option<Value>> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("account {agent:?} {profile} {api_key}"));
        Box::pin(async { Some(serde_json::json!({"identity": "i"})) })
    }
    fn bindings_changed(&self, workspace: &str, _at: i64) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("bindings {workspace}"));
    }
    fn lifecycle(&self, event: Lifecycle) {
        self.calls.lock().unwrap().push(
            serde_json::to_string(&event)
                .unwrap()
                .replace(&event.occurred_at.to_string(), "AT"),
        );
    }
}

fn input(value: Value) -> HookInput {
    serde_json::from_value(value).unwrap()
}

#[tokio::test]
async fn the_hook_feeds_the_store_and_its_effects() {
    let home = tempfile::tempdir().unwrap();
    let home_s = text(home.path());
    let db = db();
    let s = Store::open(db.path.clone(), home_s.clone()).unwrap();
    terminal(&s, "t1", Some("w1"), "active");
    terminal(&s, "orphan", None, "active");
    let seen = Seen::default();
    let calls = || std::mem::take(&mut *seen.calls.lock().unwrap());
    let ignored = |v: Value| async { run_hook(&s, input(v), &seen).await.unwrap().ignored };
    use serde_json::json;
    assert!(ignored(json!({"terminalId": "t1"})).await, "no event");
    assert!(ignored(json!({"terminalId": "t1", "eventType": "Bogus"})).await);
    assert!(ignored(json!({"eventType": "Stop"})).await, "no terminal");
    assert!(
        ignored(json!({"terminalId": "orphan", "eventType": "Stop"})).await,
        "no workspace"
    );
    assert!(
        ignored(json!({"terminalId": "t9", "eventType": "Stop"})).await,
        "unknown terminal"
    );
    s.record_chat_event(event("chat", "Start", Some("claude"), None, 1), "c");
    assert!(
        ignored(json!({"terminalId": "chat", "eventType": "Stop"})).await,
        "a chat's"
    );
    assert!(calls().is_empty());

    let token = crate::terminal::launch::attribution_token("t1");
    let transcript = text(&home.path().join(".claude/p/s1.jsonl"));
    let attached = json!({"terminalId": "t1", "eventType": "SessionStart", "preview": "  hi  ",
        "agent": {"agentId": " claude ", "sessionId": "s1", "definitionId": ""},
        "accountProfile": "", "attributionToken": token, "transcriptPath": transcript});
    assert!(!ignored(attached.clone()).await);
    assert_eq!(calls(), [
        r#"account Some("claude")  false"#.to_owned(),
        r#"{"workspaceId":"w1","eventType":"Attached","terminalId":"t1","agent":{"agentId":"claude","sessionId":"s1"},"preview":"hi","occurredAt":AT}"#.to_owned(),
    ]);
    let b = s.get("t1").unwrap().unwrap();
    assert_eq!(
        (
            b.agent_id.as_str(),
            b.last_event_type.as_str(),
            b.account.is_some()
        ),
        ("claude", "Attached", true)
    );
    let path: Option<String> = s
        .db(|c| {
            c.query_row(
                "select transcript_path from terminal_agent_bindings",
                [],
                |r| r.get(0),
            )
        })
        .unwrap();
    assert_eq!(path, Some(transcript));
    // The same session attached again keeps its account; a forged token never captures one.
    assert!(!ignored(attached.clone()).await);
    assert!(!calls()[0].starts_with("account"));
    let mut forged = attached.clone();
    forged["attributionToken"] = json!("0".repeat(64));
    forged["agent"]["sessionId"] = json!("s2");
    assert!(!ignored(forged).await);
    assert!(!calls()[0].starts_with("account"));

    assert!(!ignored(json!({"terminalId": "t1", "eventType": "x", "subagent": {"id": " a ", "type": "Explore"}})).await);
    assert_eq!(calls(), ["bindings w1"]);
    assert_eq!(
        s.get_subagent("t1", "a").unwrap().agent_type.as_deref(),
        Some("Explore")
    );
    let untrusted = json!({"terminalId": "t1", "eventType": "Stop", "agent": {"agentId": "claude", "sessionId": "s3"}, "transcriptPath": "/etc/x.jsonl"});
    assert!(!ignored(untrusted).await);
    let path: Option<String> = s
        .db(|c| {
            c.query_row(
                "select transcript_path from terminal_agent_bindings",
                [],
                |r| r.get(0),
            )
        })
        .unwrap();
    assert_eq!(
        path, None,
        "a new session, and a path outside home is not kept"
    );
    calls();
    assert!(!ignored(json!({"terminalId": "t1", "eventType": "session_end"})).await);
    assert!(s.get("t1").unwrap().is_none(), "Detached ends it");
    assert_eq!(
        row(&s, "t1").unwrap().end_reason.as_deref(),
        Some("detached")
    );
}

#[test]
fn the_hook_s_input_limits_and_token_check() {
    let long = HookInput {
        launch_id: Some("x".repeat(129)),
        ..HookInput::default()
    };
    assert_eq!(
        long.check(),
        Err("launchId is longer than 128 characters".into())
    );
    assert!(
        HookInput {
            launch_id: Some("x".repeat(128)),
            ..HookInput::default()
        }
        .check()
        .is_ok()
    );
    let token = crate::terminal::launch::attribution_token("t1");
    assert!(verify_attribution_token("t1", Some(&token)));
    assert!(!verify_attribution_token("t2", Some(&token)));
    assert!(!verify_attribution_token("t1", Some(&token.to_uppercase())));
    assert!(!verify_attribution_token("t1", None));
    assert!(
        serde_json::from_value::<HookInput>(serde_json::json!({"subagent": {}})).is_err(),
        "a subagent needs its id"
    );
}
