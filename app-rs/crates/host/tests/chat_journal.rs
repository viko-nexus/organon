use organon_next_host::chat_journal::{ChatJournal, SessionState, SessionStatus, TextTurnOutcome};
use organon_next_host::turn_failure::TurnError;
use rusqlite::Connection;
use serde_json::json;

fn fixture() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let connection = Connection::open(dir.path().join("chat.db")).unwrap();
    for sql in [
        include_str!(
            "../../../../app/packages/chat-runtime/src/db/drizzle/0000_natural_wolverine.sql"
        ),
        include_str!(
            "../../../../app/packages/chat-runtime/src/db/drizzle/0001_session_closed_at.sql"
        ),
        include_str!(
            "../../../../app/packages/chat-runtime/src/db/drizzle/0003_session_closed_by_user.sql"
        ),
        include_str!(
            "../../../../app/packages/chat-runtime/src/db/drizzle/0004_session_agent_config.sql"
        ),
        include_str!(
            "../../../../app/packages/chat-runtime/src/db/drizzle/0002_chat_selections.sql"
        ),
        include_str!(
            "../../../../app/packages/chat-runtime/src/db/drizzle/0005_chat_sync_state.sql"
        ),
        include_str!(
            "../../../../app/packages/chat-runtime/src/db/drizzle/0006_session_agent_profile.sql"
        ),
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
    assert_eq!(events[2]["event"]["session"]["status"], "dead");
    assert!(
        journal
            .begin_text_turn(&session, 5, "client-2", "retry")
            .is_err()
    );
}
