use organon_next_host::chat_journal::{ChatJournal, SessionState, SessionStatus, TextTurnOutcome};
use organon_next_host::turn_failure::TurnError;
use rusqlite::Connection;
use serde_json::json;

fn fixture() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let connection = Connection::open(dir.path().join("chat.db")).unwrap();
    for sql in [
        include_str!("../chat-migrations/0000_natural_wolverine.sql"),
        include_str!("../chat-migrations/0001_session_closed_at.sql"),
        include_str!("../chat-migrations/0003_session_closed_by_user.sql"),
        include_str!("../chat-migrations/0004_session_agent_config.sql"),
        include_str!("../chat-migrations/0002_chat_selections.sql"),
        include_str!("../chat-migrations/0005_chat_sync_state.sql"),
        include_str!("../chat-migrations/0006_session_agent_profile.sql"),
    ] {
        connection.execute_batch(sql).unwrap();
    }
    (dir, connection)
}

#[test]
fn journal_reopens_with_the_same_owner_epoch_and_next_cursor() {
    let (dir, connection) = fixture();
    let host_db = dir.path().join("host.db");
    let mut journal = ChatJournal::open(&host_db).unwrap();
    let session = journal.create("workspace", "agy-acp", 1).unwrap();
    assert!(session.id.starts_with("rust:"));
    let first = journal
        .append(
            &session,
            2,
            &[SessionState {
                status: SessionStatus::Running,
                harness_session_id: Some("native-id".into()),
            }],
        )
        .unwrap();
    assert_eq!(first[0]["cursor"], json!({"epoch":session.epoch,"seq":1}));
    drop(journal);
    let mut journal = ChatJournal::open(&host_db).unwrap();
    let second = journal
        .append(
            &session,
            3,
            &[SessionState {
                status: SessionStatus::Idle,
                harness_session_id: None,
            }],
        )
        .unwrap();
    assert_eq!(second[0]["cursor"]["seq"], 2);
    journal.close(&session, 4, true).unwrap();
    let row: (String, String, i64, bool) = connection.query_row(
        "select status, harness_session_id, closed_at, closed_by_user from chat_sessions_local where session_id = ?",
        [&session.id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    ).unwrap();
    assert_eq!(row, ("idle".into(), "native-id".into(), 4, true));
    assert!(
        journal
            .append(
                &session,
                5,
                &[SessionState {
                    status: SessionStatus::Running,
                    harness_session_id: None
                }]
            )
            .is_err()
    );
}

#[test]
fn journal_never_creates_the_database_or_writes_a_node_session() {
    let (dir, connection) = fixture();
    assert!(ChatJournal::open(&dir.path().join("missing/host.db")).is_err());
    assert!(!dir.path().join("missing").exists());
    connection.execute("insert into chat_sessions_local (session_id, scope_id, harness, epoch, status, updated_at) values ('node', 'w', 'agy-acp', 'epoch', 'idle', 1)", []).unwrap();
    let journal = ChatJournal::open(&dir.path().join("host.db")).unwrap();
    assert!(journal.session("node").unwrap().is_none());
    assert_eq!(
        connection
            .query_row("select count(*) from chat_journal", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn invalid_event_rolls_back_the_whole_append() {
    let (dir, connection) = fixture();
    let mut journal = ChatJournal::open(&dir.path().join("host.db")).unwrap();
    let session = journal.create("workspace", "agy-acp", 1).unwrap();
    let running = SessionState {
        status: SessionStatus::Running,
        harness_session_id: None,
    };
    assert!(
        journal
            .append(
                &session,
                2,
                &[
                    running.clone(),
                    SessionState {
                        status: SessionStatus::Idle,
                        harness_session_id: Some(String::new())
                    }
                ]
            )
            .is_err()
    );
    let status: String = connection
        .query_row(
            "select status from chat_sessions_local where session_id = ?",
            [&session.id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(status, "starting");
    let events = journal.append(&session, 3, &[running]).unwrap();
    assert_eq!(events[0]["cursor"]["seq"], 1);
}

#[test]
fn text_turns_keep_cursor_order_across_reopen_and_reject_double_settlement() {
    let (dir, connection) = fixture();
    let database = dir.path().join("host.db");
    let mut journal = ChatJournal::open(&database).unwrap();
    let session = journal.create("workspace", "agy-acp", 1).unwrap();
    let state = SessionState {
        status: SessionStatus::Idle,
        harness_session_id: Some("native".into()),
    };
    journal.append(&session, 2, &[state]).unwrap();
    let (first, start) = journal
        .begin_text_turn(&session, 3, "client-one", "first")
        .unwrap();
    assert_eq!(
        start[0]["event"]["item"]["content"],
        json!([{"type":"text","text":"first"}])
    );
    assert_eq!(start[0]["event"]["item"]["clientId"], "client-one");
    assert_eq!(start[1]["event"]["turn"]["status"], "running");
    assert_eq!(start[2]["event"]["session"]["status"], "running");
    let mut reopened = ChatJournal::open(&database).unwrap();
    assert!(
        reopened
            .append(
                &session,
                4,
                &[SessionState {
                    status: SessionStatus::Idle,
                    harness_session_id: None
                }]
            )
            .is_err()
    );
    assert!(
        reopened
            .begin_text_turn(&session, 4, "client-two", "second")
            .is_err()
    );
    assert!(journal.close(&session, 4, true).is_err());
    let complete = reopened
        .finish_text_turn(
            &session,
            &first,
            5,
            &format!("reply:{first}"),
            "reply",
            TextTurnOutcome::Completed,
        )
        .unwrap();
    assert_eq!(complete[0]["cursor"]["seq"], 5);
    assert_eq!(complete[0]["event"]["item"]["text"], "reply");
    assert_eq!(complete[1]["event"]["turn"]["status"], "completed");
    assert_eq!(
        complete[2]["event"]["session"]["harnessSessionId"],
        "native"
    );
    assert!(
        journal
            .finish_text_turn(
                &session,
                &first,
                6,
                &format!("reply:{first}"),
                "duplicate",
                TextTurnOutcome::Completed
            )
            .is_err()
    );
    let (second, _) = journal
        .begin_text_turn(&session, 7, "client-two", "second")
        .unwrap();
    let cancelled = journal
        .finish_text_turn(
            &session,
            &second,
            8,
            &format!("reply:{second}"),
            "",
            TextTurnOutcome::Interrupted,
        )
        .unwrap();
    assert_eq!(cancelled[0]["event"]["turn"]["status"], "interrupted");
    assert_eq!(cancelled[1]["event"]["session"]["status"], "idle");
    assert_eq!(cancelled[1]["cursor"]["seq"], 12);
    journal.close(&session, 9, true).unwrap();
    let count: i64 = connection
        .query_row("select count(*) from chat_journal", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 12);
}

#[test]
fn failed_turn_keeps_partial_reply_and_failure_in_the_transcript() {
    let (dir, _) = fixture();
    let mut journal = ChatJournal::open(&dir.path().join("host.db")).unwrap();
    let session = journal.create("workspace", "agy-acp", 1).unwrap();
    journal
        .append(
            &session,
            2,
            &[SessionState {
                status: SessionStatus::Idle,
                harness_session_id: None,
            }],
        )
        .unwrap();
    let (turn, _) = journal
        .begin_text_turn(&session, 3, "client", "prompt")
        .unwrap();
    let events = journal
        .finish_text_turn(
            &session,
            &turn,
            4,
            &format!("reply:{turn}"),
            "partial",
            TextTurnOutcome::Failed(TurnError::new(
                "acp agent closed".into(),
                true,
                None,
                Some("panic: out of memory".into()),
            )),
        )
        .unwrap();
    assert_eq!(events[0]["event"]["item"]["text"], "partial");
    assert_eq!(
        events[1]["event"]["turn"]["error"],
        json!({"message":"acp agent closed","kind":"crashed","detail":"panic: out of memory"})
    );
    assert_eq!(events[2]["event"]["item"]["noticeKind"], "error");
    assert_eq!(events[3]["event"]["session"]["status"], "dead");
    assert!(
        journal
            .begin_text_turn(&session, 5, "client-2", "retry")
            .is_err()
    );
}

#[test]
fn a_chat_the_host_left_running_is_settled_at_start() {
    let (dir, connection) = fixture();
    let database = dir.path().join("host.db");
    let mut journal = ChatJournal::open(&database).unwrap();
    let session = journal.create("workspace", "agy-acp", 1).unwrap();
    let state = SessionState {
        status: SessionStatus::Idle,
        harness_session_id: Some("native".into()),
    };
    journal.append(&session, 2, &[state]).unwrap();
    let (turn, _) = journal
        .begin_text_turn(&session, 3, "client", "prompt")
        .unwrap();
    let left = [
        json!({"type":"item","turnId":turn,"item":{"id":"tool","kind":"tool_call","status":"running","startedAtMs":4}}),
        json!({"type":"item","turnId":turn,"item":{"id":"done","kind":"tool_call","status":"completed","startedAtMs":4}}),
        json!({"type":"item","turnId":turn,"item":{"id":"approval:tool","kind":"approval_request","status":"pending","startedAtMs":5}}),
        json!({"type":"item","turnId":"next","item":{"id":"queued","kind":"user_message","queued":true,"startedAtMs":6}}),
    ];
    let left: Vec<String> = left.iter().map(ToString::to_string).collect();
    for (offset, event) in left.iter().enumerate() {
        connection
            .execute(
                "insert into chat_journal (session_id, epoch, seq, ts, event_json)
                 values (?1, ?2, (select max(seq) + 1 from chat_journal where session_id = ?1), ?3, ?4)",
                rusqlite::params![session.id, session.epoch, 4 + offset as i64, event],
            )
            .unwrap();
    }
    // A Node chat is Node's to settle.
    connection
        .execute(
            "insert into chat_sessions_local (session_id, scope_id, harness, epoch, status, updated_at)
             values ('node-chat', 'workspace', 'claude-acp', 'epoch', 'running', 1)",
            [],
        )
        .unwrap();

    assert_eq!(
        journal.settle_stranded(10).unwrap(),
        vec![session.id.clone()]
    );
    let events: Vec<serde_json::Value> = connection
        .prepare(
            "select event_json from chat_journal where session_id = ?1 and ts = 10 order by seq",
        )
        .unwrap()
        .query_map([&session.id], |row| row.get::<_, String>(0))
        .unwrap()
        .map(|text| serde_json::from_str(&text.unwrap()).unwrap())
        .collect();
    // The prompt still queued stays queued, for the chat that resumes this one.
    assert_eq!(events.len(), 4);
    assert_eq!(events[0]["item"]["status"], "canceled");
    assert_eq!(events[0]["item"]["completedAtMs"], 10);
    assert_eq!(events[1]["item"]["status"], "stale");
    assert_eq!(events[2]["turn"]["status"], "interrupted");
    assert_eq!(
        events[2]["turn"]["error"],
        json!({"message":"Commands the agent was running were stopped.","kind":"host_stopped"})
    );
    assert_eq!(events[3]["session"]["status"], "idle");
    assert_eq!(events[3]["session"]["harnessSessionId"], "native");
    let status = |id: &str| -> String {
        connection
            .query_row(
                "select status from chat_sessions_local where session_id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(status(&session.id), "idle");
    assert_eq!(status("node-chat"), "running");
    // Settled once: a second start writes nothing.
    assert!(journal.settle_stranded(11).unwrap().is_empty());
    // The chat takes a new turn after it.
    assert!(
        journal
            .begin_text_turn(&session, 12, "client-2", "again")
            .is_ok()
    );
}

#[test]
fn a_chat_whose_journal_cannot_be_read_still_goes_idle() {
    let (dir, connection) = fixture();
    let mut journal = ChatJournal::open(&dir.path().join("host.db")).unwrap();
    let session = journal.create("workspace", "agy-acp", 1).unwrap();
    connection
        .execute(
            "insert into chat_journal (session_id, epoch, seq, ts, event_json) values (?1, ?2, 1, 2, 'not json')",
            rusqlite::params![session.id, session.epoch],
        )
        .unwrap();
    assert!(journal.settle_stranded(10).unwrap().is_empty());
    let status: String = connection
        .query_row(
            "select status from chat_sessions_local where session_id = ?1",
            [&session.id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(status, "idle");
}

#[test]
fn retention_deletes_only_stopped_rust_chats_past_the_cutoff() {
    let (dir, connection) = fixture();
    let mut journal = ChatJournal::open(&dir.path().join("host.db")).unwrap();
    let mut chat = |at: i64| {
        let session = journal.create("workspace", "agy-acp", at).unwrap();
        let state = SessionState {
            status: SessionStatus::Idle,
            harness_session_id: None,
        };
        journal.append(&session, at, &[state]).unwrap();
        session.id
    };
    let (old, kept, recent) = (chat(10), chat(10), chat(100));
    connection
        .execute(
            "insert into chat_sessions_local (session_id, scope_id, harness, epoch, status, updated_at)
             values ('node-chat', 'workspace', 'claude-acp', 'epoch', 'idle', 1)",
            [],
        )
        .unwrap();
    assert_eq!(
        journal
            .purge_inactive(50, std::slice::from_ref(&kept))
            .unwrap(),
        1
    );
    let ids = |table: &str| -> Vec<String> {
        connection
            .prepare(&format!("select distinct session_id from {table}"))
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    for id in [&kept, &recent] {
        assert!(ids("chat_sessions_local").contains(id) && ids("chat_journal").contains(id));
    }
    assert!(!ids("chat_sessions_local").contains(&old) && !ids("chat_journal").contains(&old));
    assert!(ids("chat_sessions_local").contains(&"node-chat".to_owned()));
}

/// 7-r4 (D-128): Node runs no chats, so a closed chat it made goes by the same rule; an open
/// one stays until its pane opens it here.
#[test]
fn retention_deletes_closed_node_chats_past_the_cutoff_when_node_runs_none() {
    let (dir, connection) = fixture();
    let mut journal = ChatJournal::open(&dir.path().join("host.db")).unwrap();
    for (id, at, closed) in [
        ("node-closed", 10, Some(20)),
        ("node-open", 10, None),
        ("node-recent", 100, Some(100)),
        ("node-kept", 10, Some(20)),
    ] {
        connection
            .execute(
                "insert into chat_sessions_local (session_id, scope_id, harness, epoch, status, updated_at, closed_at)
                 values (?1, 'workspace', 'claude-acp', 'epoch', 'idle', ?2, ?3)",
                rusqlite::params![id, at, closed],
            )
            .unwrap();
        connection
            .execute(
                "insert into chat_journal values (?1, 'epoch', 1, ?2, '{}')",
                rusqlite::params![id, at],
            )
            .unwrap();
    }
    let ids = |table: &str| -> Vec<String> {
        connection
            .prepare(&format!(
                "select distinct session_id from {table} order by session_id"
            ))
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let kept = ["node-kept".to_owned()];
    assert_eq!(journal.purge_inactive(50, &kept).unwrap(), 1);
    for table in ["chat_sessions_local", "chat_journal"] {
        assert_eq!(
            ids(table),
            ["node-kept", "node-open", "node-recent"],
            "{table}"
        );
    }
}

/// Phase 13 R2: a workspace delete closes the chats Node made there, which no host runs.
#[test]
fn a_workspace_close_closes_the_open_chats_node_made_there() {
    let (dir, connection) = fixture();
    let mut journal = ChatJournal::open(&dir.path().join("host.db")).unwrap();
    let own = journal.create("w", "agy-acp", 1).unwrap();
    connection
        .execute_batch(
            "insert into chat_sessions_local (session_id, scope_id, harness, epoch, status, updated_at, closed_at)
             values ('node-open', 'w', 'claude-acp', 'e', 'idle', 1, null),
                    ('node-closed', 'w', 'claude-acp', 'e', 'idle', 1, 5),
                    ('node-elsewhere', 'x', 'claude-acp', 'e', 'idle', 1, null)",
        )
        .unwrap();
    journal.close_node_scope("w", 9).unwrap();
    let closed = |id: &str| -> (Option<i64>, bool) {
        connection
            .query_row(
                "select closed_at, coalesce(closed_by_user, 0) = 1 from chat_sessions_local where session_id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    };
    assert_eq!(closed("node-open"), (Some(9), false));
    assert_eq!(closed("node-closed"), (Some(5), false));
    assert_eq!(closed("node-elsewhere").0, None);
    assert_eq!(
        closed(&own.id).0,
        None,
        "a Rust chat closes through its agent"
    );
}
