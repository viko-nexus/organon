use organon_next_host::chat_journal::{ChatJournal, SessionState, SessionStatus};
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
