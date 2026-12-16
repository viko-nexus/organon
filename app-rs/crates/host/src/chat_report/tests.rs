use axum::http::StatusCode;

use super::*;
use crate::bridge::testing::Seen;

const EVENTS: usize = 64;

/// One chat in terminal `t1`, and what its agent reports.
struct Chat {
    events: broadcast::Sender<Value>,
    end: oneshot::Sender<()>,
    done: tokio::task::JoinHandle<()>,
}

impl Chat {
    async fn start(url: &str, terminals: &Terminals, session: &str, queued: &[&str]) -> Self {
        let bridge = Bridge::new(url, "s3cret".into(), reqwest::Client::new());
        let report = Report {
            reviewer: Reviewer::new("host.db".into(), None, bridge, Default::default()),
            terminals: terminals.clone(),
            status: Status::new(session, "claude", "native", Some(7)),
            session: session.into(),
            workspace: "w1".into(),
            terminal: Some("t1".into()),
            queued: queued.iter().map(|id| (*id).to_owned()).collect(),
            commands: mpsc::channel(1).0.downgrade(),
        };
        let (events, seen) = broadcast::channel(EVENTS);
        let (end, ended) = oneshot::channel();
        let (told, heard) = oneshot::channel();
        let login = json!({"agent":"claude","profile":"","apiKey":false});
        let done = tokio::spawn(report.follow(login, seen, ended, told));
        heard.await.unwrap();
        Self { events, end, done }
    }

    fn says(&self, event: Value) {
        let envelope = json!({"v":1,"cursor":{"epoch":"e","seq":1},"ts":1,"event":event});
        self.events.send(envelope).unwrap();
    }

    fn status(&self, status: &str) {
        self.says(json!({"type":"session","session":{"status":status}}));
    }

    fn reply(&self, text: &str, parent: Option<&str>) {
        let mut item = json!({"id":"r","kind":"agent_message","text":text,"startedAtMs":1});
        if let Some(parent) = parent {
            item["parentItemId"] = json!(parent);
        }
        self.says(json!({"type":"item","turnId":"t","item":item}));
    }

    fn turn(&self, status: &str, kind: Option<&str>) {
        let error = kind.map(|kind| json!({"message":"no","kind":kind}));
        self.says(json!({"type":"turn","turn":{"id":"t","status":status,"error":error}}));
    }

    async fn stop(self) {
        self.end.send(()).unwrap();
        self.done.await.unwrap();
    }
}

fn terminals(url: &str) -> Terminals {
    Terminals::new(Bridge::new(url, "s3cret".into(), reqwest::Client::new()))
}

/// Everything told so far has arrived.
async fn arrived(terminals: &Terminals) {
    let (told, heard) = oneshot::channel();
    let nothing = json!({"workspaceId":"w1","listingChanged":true,"terminal":null});
    terminals.outbox.send((nothing, Some(told))).unwrap();
    heard.await.unwrap();
}

fn sent(seen: &Seen) -> Vec<Value> {
    let seen = seen.lock().unwrap();
    let messages = seen
        .iter()
        .flat_map(|(_, body)| body["messages"].as_array());
    messages.flatten().map(|m| m["event"].clone()).collect()
}

/// The chat after each change of it, and the notifications.
fn shown(sent: &[Value]) -> (Vec<&Value>, Vec<&Value>) {
    let terminals = sent.iter().map(|event| &event["terminal"]);
    let terminals = terminals.filter(|terminal| !terminal.is_null());
    let (chats, events): (Vec<_>, Vec<_>) =
        terminals.map(|t| (&t["chat"], &t["lifecycle"])).unzip();
    (
        chats,
        events.into_iter().filter(|e| e.is_object()).collect(),
    )
}

#[tokio::test]
async fn a_turn_shows_its_state_and_ends_with_the_agents_own_reply() {
    let (url, seen) = crate::bridge::testing::server(StatusCode::OK).await;
    let terminals = terminals(&url);
    let chat = Chat::start(&url, &terminals, "c1", &[]).await;
    chat.status("idle");
    chat.status("running");
    chat.reply("é".repeat(5000).as_str(), None);
    chat.reply("Child reply.", Some("subagent:child"));
    chat.reply("", None);
    chat.status("awaiting_input");
    chat.status("idle");
    chat.status("running");
    chat.status("idle");
    chat.stop().await;
    arrived(&terminals).await;

    let sent = sent(&seen);
    assert!(sent.iter().all(|event| event["workspaceId"] == "w1"));
    assert!(sent.iter().all(|event| event["listingChanged"] == true));
    let first = &sent[0]["terminal"];
    assert_eq!(
        (&first["id"], &first["started"]),
        (&json!("t1"), &json!(true))
    );
    assert_eq!(first["login"]["agent"], "claude");
    let chat = &first["chat"];
    assert_eq!(chat["eventType"], "Attached");
    assert_eq!(
        (&chat["sessionId"], &chat["agentSessionId"], &chat["pid"]),
        (&json!("c1"), &json!("native"), &json!(7))
    );
    let (chats, events) = shown(&sent);
    let preview = json!("é".repeat(PREVIEW));
    assert_eq!(
        events,
        [
            &json!({"eventType":"Start"}),
            &json!({"eventType":"PermissionRequest"}),
            &json!({"eventType":"Stop","preview":preview}),
            &json!({"eventType":"Start"}),
            &json!({"eventType":"Stop"}),
        ]
    );
    assert_eq!(chats.last().unwrap(), &&Value::Null);
}

#[tokio::test]
async fn a_stop_by_the_owner_is_quiet_and_a_failure_is_not() {
    let (url, seen) = crate::bridge::testing::server(StatusCode::OK).await;
    let terminals = terminals(&url);
    let chat = Chat::start(&url, &terminals, "c1", &[]).await;
    for (status, kind) in [
        ("interrupted", None),
        ("interrupted", Some("host_stopped")),
        ("failed", Some("crashed")),
        ("failed", Some("usage_limit")),
    ] {
        chat.status("running");
        chat.turn(status, kind);
        chat.status("idle");
    }
    chat.status("dead");
    chat.stop().await;
    arrived(&terminals).await;

    let sent = sent(&seen);
    let (chats, events) = shown(&sent);
    let events: Vec<_> = events.iter().map(|e| &e["eventType"]).collect();
    assert_eq!(
        events,
        [
            "Start", "Start", "Stop", "Start", "Failed", "Start", "Stop", "Failed"
        ]
    );
    // The stop keeps the time of the turn's start, so the sidebar does not mark it unseen.
    assert_eq!(chats[2]["eventType"], "Stop");
    assert_eq!(chats[2]["at"], chats[1]["at"]);
}

#[tokio::test]
async fn the_queue_and_background_work_are_listed() {
    let (url, seen) = crate::bridge::testing::server(StatusCode::OK).await;
    let terminals = terminals(&url);
    let chat = Chat::start(&url, &terminals, "c1", &["kept"]).await;
    let prompt = |id: &str, queued: bool| json!({"type":"item","turnId":id,"item":{"id":id,"kind":"user_message","queued":queued,"content":["long"]}});
    chat.says(prompt("next", true));
    chat.says(prompt("kept", false));
    let task = |detail: &str, status: &str| json!({"type":"session","session":{"status":"running","backgroundTasks":[{"id":"a","kind":"subagent","name":"Review","canStop":false,"startedAtMs":0,"detail":detail,"subagentStatus":status}]}});
    chat.status("running");
    chat.says(task("Reading", "running"));
    chat.says(task("Writing", "running"));
    let detail = json!({"type":"background","itemId":"a","append":"Testing"});
    chat.events
        .send(json!({"v":1,"ts":1,"delta":detail}))
        .unwrap();
    chat.says(task("Testing", "idle"));
    let detail = json!({"type":"background","itemId":"a","append":"Done"});
    chat.events
        .send(json!({"v":1,"ts":1,"delta":detail}))
        .unwrap();
    // What a task is at is told a little later, once.
    tokio::time::sleep(DETAIL + Duration::from_millis(300)).await;
    chat.stop().await;
    arrived(&terminals).await;

    let sent = sent(&seen);
    let (chats, _) = shown(&sent);
    let queued: Vec<_> = chats.iter().map(|chat| &chat["queuedPrompts"]).collect();
    assert_eq!(queued[..3], [&json!(1), &json!(2), &json!(1)]);
    let tasks = |at: usize| {
        let task = &chats[at]["backgroundTasks"][0];
        (&task["detail"], &task["subagentStatus"])
    };
    assert_eq!(chats.len(), 8);
    assert_eq!(tasks(4), (&json!("Reading"), &json!("running")));
    assert_eq!(tasks(5), (&json!("Testing"), &json!("idle")));
    assert_eq!(tasks(6), (&json!("Done"), &json!("idle")));
}

#[tokio::test]
async fn a_terminal_shows_its_newest_chat_and_goes_back_to_one_that_still_runs() {
    let (url, seen) = crate::bridge::testing::server(StatusCode::OK).await;
    let terminals = terminals(&url);
    let last = async || {
        arrived(&terminals).await;
        let sent = sent(&seen);
        let event = sent.iter().rfind(|e| !e["terminal"].is_null()).unwrap();
        event["terminal"].clone()
    };
    let first = Chat::start(&url, &terminals, "c1", &[]).await;
    first.status("running");
    let second = Chat::start(&url, &terminals, "c2", &[]).await;
    second.status("idle");
    second.stop().await;
    let back = last().await;
    assert_eq!(
        (&back["chat"]["sessionId"], &back["chat"]["eventType"]),
        (&json!("c1"), &json!("Start"))
    );
    assert_eq!(
        (&back["started"], &back["login"]["agent"]),
        (&Value::Null, &json!("claude")),
        "it takes the terminal from no chat of host-service"
    );

    let third = Chat::start(&url, &terminals, "c3", &[]).await;
    first.status("idle");
    first.stop().await;
    assert_eq!(last().await["chat"]["sessionId"], "c3");
    third.stop().await;
    assert_eq!(last().await["chat"], Value::Null);
    assert!(terminals.lock().is_empty());
}

#[tokio::test]
async fn a_host_service_that_does_not_answer_holds_up_no_chat() {
    let stuck = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", stuck.local_addr().unwrap());
    let report = Report {
        reviewer: Reviewer::new(
            "host.db".into(),
            None,
            Bridge::new(&url, "s3cret".into(), reqwest::Client::new()),
            Default::default(),
        ),
        terminals: terminals(&url),
        status: Status::new("c1", "claude", "native", None),
        session: "c1".into(),
        workspace: "w1".into(),
        terminal: Some("t1".into()),
        queued: HashSet::new(),
        commands: mpsc::channel(1).0.downgrade(),
    };
    let (events, seen) = broadcast::channel(EVENTS);
    let (end, ended) = oneshot::channel();
    let done = tokio::spawn(report.follow(Value::Null, seen, ended, oneshot::channel().0));
    for _ in 0..EVENTS {
        events
            .send(json!({"event":{"type":"session","session":{"status":"running"}}}))
            .unwrap();
    }
    end.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(1), done)
        .await
        .expect("the chat's events are read while host-service is stuck")
        .unwrap();
}
