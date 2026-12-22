//! `/events` with `ORGANON_NEXT_EVENTS=1`: the original's broadcasts come from this host's queue,
//! its per-client messages still from its own socket (6-4e-5a).

use std::time::Duration;

use axum::Router;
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
/// client's own `fs:events`, and closes on `bye`.
async fn front_door(next_events: bool) -> String {
    let original = Router::new().route(
        "/events",
        get(|ws: WebSocketUpgrade| async move {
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

async fn post(addr: &str, secret: Option<&str>, events: &[Value]) -> reqwest::StatusCode {
    let request = reqwest::Client::new()
        .post(format!("http://{addr}/next/events"))
        .header("content-type", "application/json")
        .body(json!({ "events": events }).to_string());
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
