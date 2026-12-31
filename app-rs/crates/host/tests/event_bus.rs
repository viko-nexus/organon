//! `/events`: what this host's parts publish on the bridge reaches every client once, in the
//! order sent (6-4e-5b).

use std::time::Duration;

use axum::Router;
use futures_util::StreamExt;
use organon_next_host::front_door::{FrontDoor, router};
use organon_next_host::procedures::Ctx;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite;

type Client =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn spawn(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await;
    let listener = listener.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(listener, app).await });
    addr.to_string()
}

async fn connect(addr: &str) -> Client {
    let url = format!("ws://{addr}/events?token=s3cret");
    let (socket, _) = tokio_tungstenite::connect_async(url)
        .await
        .expect("connected");
    socket
}

async fn next(socket: &mut Client) -> Value {
    let message = tokio::time::timeout(Duration::from_secs(5), socket.next()).await;
    match message.expect("in time") {
        Some(Ok(tungstenite::Message::Text(text))) => serde_json::from_str(&text).expect("json"),
        other => panic!("no event: {other:?}"),
    }
}

/// A host on the database `db`, and the bridge its own parts publish through.
async fn door(db: Option<String>) -> (String, organon_next_host::bridge::Bridge) {
    let ctx = Ctx::from_env(move |name| (name == "HOST_DB_PATH").then(|| db.clone()).flatten());
    let door = FrontDoor::new("s3cret".into(), ctx, vec![]);
    let bridge = door.bridge().expect("a bridge");
    (spawn(router(door)).await, bridge)
}

/// One of every message whose event the original sends every client, and two it sends none.
fn every_kind() -> Vec<organon_next_host::bridge::Message> {
    use organon_next_host::bridge::Message as M;
    let port = json!({
        "address": "127.0.0.1", "port": 3000, "pid": 7, "processName": "node",
        "terminalId": "t1", "workspaceId": "w-ports", "detectedAt": 5, "extra": 1,
    });
    vec![
        M::GitChanged {
            workspace_id: "w1".into(),
            paths: Some(vec!["a.ts".into()]),
        },
        M::GitChanged {
            workspace_id: "w2".into(),
            paths: None,
        },
        M::AgentLifecycle {
            event: json!({
                "occurredAt": 9, "terminalId": "t1", "eventType": "Stop", "workspaceId": "w1",
                "agent": { "sessionId": "s1", "agentId": "claude", "extra": 1 }, "extra": 1,
            }),
        },
        M::AgentBindingsChanged {
            workspace_id: "w1".into(),
            occurred_at: 9,
        },
        M::TerminalLifecycle {
            event: json!({
                "occurredAt": 9, "signal": 0, "exitCode": 0, "eventType": "exit",
                "terminalId": "t1", "workspaceId": "w1",
            }),
        },
        M::PortChanged {
            event_type: "add".into(),
            port: port.clone(),
            label: Some("web".into()),
        },
        M::PortChanged {
            event_type: "remove".into(),
            port,
            label: Some("web".into()),
        },
        // Without `terminal`: with no terminal layer here, a chat's terminal has nowhere to go.
        M::Chat {
            event: json!({ "workspaceId": "w1", "listingChanged": true }),
        },
        M::Chat {
            event: json!({ "workspaceId": "w1", "listingChanged": false }),
        },
    ]
}

/// `occurredAt` the client got, which this host stamps for ports and chats; then `null`.
fn stamped(event: &mut Value) -> i64 {
    let at = event["occurredAt"].as_i64().expect("a time");
    event["occurredAt"] = Value::Null;
    at
}

async fn quiet(client: &mut Client) {
    let more = tokio::time::timeout(Duration::from_millis(300), client.next()).await;
    assert!(more.is_err(), "nothing more, got {more:?}");
}

#[tokio::test]
async fn rust_origin_events_reach_clients_once() {
    let (addr, bridge) = door(None).await;
    let mut client = connect(&addr).await;
    // The upgrade subscribes the client after it answers; give it a moment.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    // A hook's lifecycle also runs the naming job, which this host has not started: the bridge's
    // own tests cover its event.
    let messages: Vec<_> = every_kind()
        .into_iter()
        .filter(|m| !matches!(m, organon_next_host::bridge::Message::AgentLifecycle { .. }))
        .collect();
    bridge.publish(&messages).await.expect("sent");

    let expected = fixture()["events"].as_array().unwrap().clone();
    for want in expected
        .into_iter()
        .filter(|e| e["type"] != "agent:lifecycle")
    {
        let mut got = next(&mut client).await;
        if want.get("occurredAt") == Some(&Value::Null) {
            assert!(stamped(&mut got) >= before);
        }
        // The same keys in the same order as the original's bus writes them.
        assert_eq!(got.to_string(), want.to_string());
    }
    quiet(&mut client).await;
}

/// The messages and the events host-service's bridge test checks too.
fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/client_events.json")).expect("fixture")
}

/// A host database with a live project and its tag folders, a live workspace with tags, an
/// archived one, and a live one a `deleted` must not drop.
fn snapshot_db(dir: &std::path::Path) -> String {
    let db = dir.join("host.db");
    let migrations = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../app/packages/host-service/drizzle");
    organon_next_host::migrate::migrate(&db, &migrations, None, 1).unwrap();
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch(snapshot_fixture()["sql"].as_str().unwrap())
        .unwrap();
    db.display().to_string()
}

fn snapshot_kinds() -> Vec<organon_next_host::bridge::Message> {
    use organon_next_host::bridge::{Change, Message as M, WorkspaceChange};
    vec![
        M::Project {
            project_id: "p1".into(),
            change: Change::Updated,
        },
        // Not there: the original sends nothing and reports it missing.
        M::Project {
            project_id: "gone".into(),
            change: Change::Created,
        },
        M::Project {
            project_id: "p2".into(),
            change: Change::Deleted,
        },
        M::Workspace {
            workspace_id: "w1".into(),
            change: WorkspaceChange::Created,
        },
        M::Workspace {
            workspace_id: "w2".into(),
            change: WorkspaceChange::Deleted,
        },
        // Live, not archived: no list may drop it.
        M::Workspace {
            workspace_id: "w3".into(),
            change: WorkspaceChange::Deleted,
        },
        M::TagFolders {
            scope: "p1".into(),
            user_id: Some("u1".into()),
        },
    ]
}

#[tokio::test]
async fn snapshot_events_reach_clients_once() {
    let dir = tempfile::tempdir().unwrap();
    let (addr, bridge) = door(Some(snapshot_db(dir.path()))).await;
    let mut client = connect(&addr).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    bridge.publish(&snapshot_kinds()).await.expect("sent");

    for want in snapshot_fixture()["events"].as_array().unwrap() {
        let mut got = next(&mut client).await;
        assert!(stamped(&mut got) > 0);
        assert_eq!(got.to_string(), want.to_string());
    }
    quiet(&mut client).await;
}

/// The rows, messages and events host-service's bridge test checks too.
fn snapshot_fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/snapshot_events.json")).expect("fixture")
}

#[tokio::test]
async fn a_batch_not_told_in_full_here_fails_and_tells_no_one() {
    use organon_next_host::bridge::{Message as M, WorkspaceChange};
    let dir = tempfile::tempdir().unwrap();
    let db = snapshot_db(dir.path());
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute(
            "insert into workspace_tags (workspace_id, tag, created_by_user_id, created_at)
             values ('w1', 'été', '', 1)",
            [],
        )
        .unwrap();
    let (addr, bridge) = door(Some(db)).await;
    let mut client = connect(&addr).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let batch = [
        M::GitChanged {
            workspace_id: "w1".into(),
            paths: None,
        },
        M::Workspace {
            workspace_id: "w1".into(),
            change: WorkspaceChange::Updated,
        },
    ];
    assert!(bridge.publish(&batch).await.is_err());
    quiet(&mut client).await;

    // No database either.
    let (addr, bridge) = door(None).await;
    let mut client = connect(&addr).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(bridge.publish(&snapshot_kinds()).await.is_err());
    quiet(&mut client).await;
}
