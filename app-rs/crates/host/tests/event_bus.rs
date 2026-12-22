//! `/events` with `ORGANON_NEXT_EVENTS=1`: the original's broadcasts come from this host's queue,
//! its per-client messages still from its own socket (6-4e-5a).

use std::time::Duration;

use axum::Router;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::extract::RawQuery;
use axum::extract::ws::{Message, WebSocketUpgrade};
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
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

/// A front door before an original whose `/events` answers each message as if it were a
/// client's own `fs:events`, and closes on `bye`. `?slow` answers the upgrade after a while.
async fn front_door(next_events: bool) -> String {
    let original = Router::new().route(
        "/events",
        get(|query: RawQuery, ws: WebSocketUpgrade| async move {
            if query.0.as_deref() == Some("slow") {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            ws.on_upgrade(|mut socket| async move {
                while let Some(Ok(Message::Text(text))) = socket.recv().await {
                    if text.as_str() == "bye" {
                        let _ = socket.send(Message::Close(None)).await;
                        return;
                    }
                    let fs = json!({ "type": "fs:events", "workspaceId": text.as_str() });
                    let _ = socket.send(Message::Text(fs.to_string().into())).await;
                }
            })
        }),
    );
    let upstream = spawn(original).await;
    let ctx = Ctx::from_env(|name| {
        (next_events && name == "ORGANON_NEXT_EVENTS").then(|| "1".to_owned())
    });
    let door = FrontDoor::new(format!("http://{upstream}"), "s3cret".into(), ctx, vec![]);
    spawn(router(door)).await
}

async fn connect(addr: &str) -> Client {
    let (socket, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/events"))
        .await
        .expect("connected");
    socket
}

static SEQ: AtomicU64 = AtomicU64::new(1);

/// Posts the events as the next batch of one original process.
async fn post(addr: &str, secret: Option<&str>, events: &[Value]) -> reqwest::StatusCode {
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let body = json!({ "epoch": "e1", "seq": seq, "events": events });
    post_body(addr, secret, body.to_string()).await
}

async fn post_body(addr: &str, secret: Option<&str>, body: String) -> reqwest::StatusCode {
    let request = reqwest::Client::new()
        .post(format!("http://{addr}/next/events"))
        .header("content-type", "application/json")
        .body(body);
    let request = match secret {
        Some(secret) => request.bearer_auth(secret),
        None => request,
    };
    request.send().await.expect("sent").status()
}

async fn next(socket: &mut Client) -> Value {
    let message = tokio::time::timeout(Duration::from_secs(5), socket.next()).await;
    match message.expect("in time") {
        Some(Ok(tungstenite::Message::Text(text))) => serde_json::from_str(&text).expect("json"),
        other => panic!("no event: {other:?}"),
    }
}

fn git(id: &str) -> Value {
    json!({ "type": "git:changed", "workspaceId": id })
}

#[tokio::test]
async fn flag_off_leaves_events_to_the_original() {
    let addr = front_door(false).await;
    assert_eq!(post(&addr, Some("s3cret"), &[git("a")]).await, 404);
    let mut client = connect(&addr).await;
    client.send(tungstenite::Message::text("w1")).await.unwrap();
    assert_eq!(next(&mut client).await["workspaceId"], "w1");
}

#[tokio::test]
async fn posted_events_reach_every_client_in_order_beside_their_own() {
    let addr = front_door(true).await;
    assert_eq!(post(&addr, None, &[git("x")]).await, 401);
    assert_eq!(post(&addr, Some("wrong!"), &[git("x")]).await, 401);

    let (mut one, mut two) = (connect(&addr).await, connect(&addr).await);
    assert_eq!(
        post(&addr, Some("s3cret"), &[git("a"), git("b")]).await,
        200
    );
    assert_eq!(post(&addr, Some("s3cret"), &[git("c")]).await, 200);
    for client in [&mut one, &mut two] {
        for id in ["a", "b", "c"] {
            assert_eq!(next(client).await, git(id));
        }
    }

    one.send(tungstenite::Message::text("w1")).await.unwrap();
    assert_eq!(next(&mut one).await["type"], "fs:events");

    // The original closes this client's socket: the client is closed too.
    one.send(tungstenite::Message::text("bye")).await.unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(message)) = one.next().await {
            if message.is_close() {
                return;
            }
        }
    });
    closed.await.expect("closed");
    assert_eq!(post(&addr, Some("s3cret"), &[git("d")]).await, 200);
    assert_eq!(next(&mut two).await, git("d"));
}

#[tokio::test]
async fn a_client_that_falls_behind_is_closed() {
    let addr = front_door(true).await;
    let mut slow = connect(&addr).await;
    let padding = "x".repeat(1024);
    let batch: Vec<Value> = (0..1500)
        .map(|n| json!({ "type": "git:changed", "workspaceId": n, "pad": padding }))
        .collect();
    for _ in 0..7 {
        assert_eq!(post(&addr, Some("s3cret"), &batch).await, 200);
    }
    let mut received = 0;
    let close = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match slow.next().await {
                Some(Ok(tungstenite::Message::Close(frame))) => return frame,
                Some(Ok(_)) => received += 1,
                other => panic!("no close frame: {other:?}"),
            }
        }
    })
    .await
    .expect("closed in time");
    assert_eq!(close.map(|f| u16::from(f.code)), Some(1013));
    assert!(received < 10_500, "{received}");
}

#[tokio::test]
async fn a_batch_posted_twice_is_sent_once() {
    let addr = front_door(true).await;
    let mut client = connect(&addr).await;
    let batch = |seq: u64, id: &str| json!({ "epoch": "e9", "seq": seq, "events": [git(id)] });
    for body in [batch(5, "a"), batch(5, "a"), batch(4, "old"), batch(6, "b")] {
        assert_eq!(
            post_body(&addr, Some("s3cret"), body.to_string()).await,
            200
        );
    }
    // Another process starts its own count.
    let other = json!({ "epoch": "e10", "seq": 1, "events": [git("c")] });
    assert_eq!(
        post_body(&addr, Some("s3cret"), other.to_string()).await,
        200
    );
    for id in ["a", "b", "c"] {
        assert_eq!(next(&mut client).await, git(id));
    }
}

#[tokio::test]
async fn a_body_that_is_not_a_batch_is_refused() {
    let addr = front_door(true).await;
    for body in [
        "[]",
        "1",
        "\"x\"",
        "{}",
        r#"{"epoch":"e","seq":1}"#,
        r#"{"epoch":"e","seq":1,"events":{}}"#,
    ] {
        assert_eq!(
            post_body(&addr, Some("s3cret"), body.into()).await,
            400,
            "{body}"
        );
    }
}

#[tokio::test]
async fn a_large_burst_arrives_complete() {
    let addr = front_door(true).await;
    let mut client = connect(&addr).await;
    let pad = "x".repeat(1 << 20);
    let events: Vec<Value> = (0..3)
        .map(|n| json!({ "type": "git:changed", "workspaceId": n, "pad": pad }))
        .collect();
    assert_eq!(post(&addr, Some("s3cret"), &events).await, 200);
    for n in 0..3 {
        assert_eq!(next(&mut client).await["workspaceId"], n);
    }
}

#[tokio::test]
async fn what_is_posted_while_the_original_answers_the_upgrade_is_kept() {
    let addr = front_door(true).await;
    let url = format!("ws://{addr}/events?slow");
    let connecting = tokio::spawn(tokio_tungstenite::connect_async(url));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!connecting.is_finished());
    assert_eq!(post(&addr, Some("s3cret"), &[git("early")]).await, 200);
    let (mut client, _) = connecting.await.unwrap().expect("connected");
    assert_eq!(next(&mut client).await, git("early"));
}

/// A front door before an original whose `/events` stays quiet and whose bridge keeps every body
/// it is sent; the door's bridge is what this host's own parts send through (6-4e-5b).
async fn door_with_bridge(
    next_events: bool,
    db: Option<String>,
) -> (
    String,
    organon_next_host::bridge::Bridge,
    std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
) {
    let bodies = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = bodies.clone();
    let original = Router::new()
        .route(
            "/events",
            get(|ws: WebSocketUpgrade| async move {
                ws.on_upgrade(|mut socket| async move { while socket.recv().await.is_some() {} })
            }),
        )
        .route(
            "/front-door/bridge",
            axum::routing::post(move |axum::Json(body): axum::Json<Value>| async move {
                kept.lock().unwrap().push(body);
                axum::Json(json!({ "applied": 0, "missing": [] }))
            }),
        );
    let upstream = spawn(original).await;
    let ctx = Ctx::from_env(move |name| match name {
        "ORGANON_NEXT_EVENTS" => next_events.then(|| "1".to_owned()),
        "HOST_DB_PATH" => db.clone(),
        _ => None,
    });
    let door = FrontDoor::new(format!("http://{upstream}"), "s3cret".into(), ctx, vec![]);
    let bridge = door.bridge().expect("a bridge");
    (spawn(router(door)).await, bridge, bodies)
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
        M::Chat {
            event: json!({ "workspaceId": "w1", "listingChanged": true, "terminal": null }),
        },
        M::Chat {
            event: json!({ "workspaceId": "w1", "listingChanged": false, "terminal": null }),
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
async fn rust_origin_events_reach_clients_once_with_the_flag() {
    let (addr, bridge, bodies) = door_with_bridge(true, None).await;
    let mut client = connect(&addr).await;
    // The upgrade subscribes the client after it answers; give it a moment.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    bridge.publish(&every_kind()).await.expect("sent");

    let expected = fixture()["events"].as_array().unwrap().clone();
    for want in expected {
        let mut got = next(&mut client).await;
        if want.get("occurredAt") == Some(&Value::Null) {
            assert!(stamped(&mut got) >= before);
        }
        // The same keys in the same order as the original's bus writes them.
        assert_eq!(got.to_string(), want.to_string());
    }
    quiet(&mut client).await;

    let bodies = bodies.lock().unwrap();
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0]["published"], true);
    assert_eq!(bodies[0]["messages"], fixture()["messages"]);
}

/// The messages and the events host-service's bridge test checks too.
fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/client_events.json")).expect("fixture")
}

#[tokio::test]
async fn rust_origin_events_go_through_the_original_without_the_flag() {
    let (addr, bridge, bodies) = door_with_bridge(false, None).await;
    let mut client = connect(&addr).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    bridge.publish(&every_kind()).await.expect("sent");
    quiet(&mut client).await;

    let bodies = bodies.lock().unwrap();
    assert_eq!(bodies.len(), 1);
    let keys: Vec<&String> = bodies[0].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["messages"]);
    assert_eq!(bodies[0]["messages"].as_array().unwrap().len(), 9);
    // The label stays this host's: the original labels the port it is told of.
    assert_eq!(
        bodies[0]["messages"][5],
        json!({ "kind": "portChanged", "eventType": "add", "port": every_kind_port() })
    );
}

fn every_kind_port() -> Value {
    match &every_kind()[5] {
        organon_next_host::bridge::Message::PortChanged { port, .. } => port.clone(),
        _ => unreachable!(),
    }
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
async fn snapshot_events_reach_clients_once_with_the_flag() {
    let dir = tempfile::tempdir().unwrap();
    let (addr, bridge, bodies) = door_with_bridge(true, Some(snapshot_db(dir.path()))).await;
    let mut client = connect(&addr).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    bridge.publish(&snapshot_kinds()).await.expect("sent");

    for want in snapshot_fixture()["events"].as_array().unwrap() {
        let mut got = next(&mut client).await;
        assert!(stamped(&mut got) > 0);
        assert_eq!(got.to_string(), want.to_string());
    }
    quiet(&mut client).await;
    let bodies = bodies.lock().unwrap();
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0]["published"], true);
    assert_eq!(bodies[0]["messages"], snapshot_fixture()["messages"]);
}

/// The rows, messages and events host-service's bridge test checks too.
fn snapshot_fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/snapshot_events.json")).expect("fixture")
}

#[tokio::test]
async fn a_batch_not_told_in_full_here_is_left_to_the_original() {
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
    let (addr, bridge, bodies) = door_with_bridge(true, Some(db.clone())).await;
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
    bridge.publish(&batch).await.expect("sent");
    quiet(&mut client).await;
    assert!(bodies.lock().unwrap()[0].get("published").is_none());

    // No database either: the original tells them.
    let (addr, bridge, bodies) = door_with_bridge(true, None).await;
    let mut client = connect(&addr).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    bridge.publish(&snapshot_kinds()).await.expect("sent");
    quiet(&mut client).await;
    assert!(bodies.lock().unwrap()[0].get("published").is_none());

    // Flag off: the bridge body as before.
    let (addr, bridge, bodies) = door_with_bridge(false, Some(db)).await;
    let mut client = connect(&addr).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    bridge.publish(&snapshot_kinds()).await.expect("sent");
    quiet(&mut client).await;
    let keys: Vec<String> = bodies.lock().unwrap()[0]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(keys, ["messages"]);
}
