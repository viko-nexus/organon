//! Tells host-service what a chat this host runs does: started, asked, stopped, failed. Its
//! `createChatAgentBridge` then gives the chat the status, notification and account in the
//! sidebar that its own chats get. It goes when host-service retires.

use std::collections::HashSet;

use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc, oneshot};

use crate::{
    bridge::{Bridge, Message},
    native_chat::Work,
};

/// `MAX_PREVIEW_LENGTH`: how much of a reply a notification shows.
const PREVIEW: usize = 4000;

/// `REVIEW_EVERY_TURNS`: how often a chat is read for the owner's memory (D-89).
const REVIEW_EVERY: usize = 10;

pub(crate) struct Report {
    pub(crate) bridge: Bridge,
    pub(crate) session: String,
    pub(crate) workspace: String,
    /// Prompts waiting in the chat's queue.
    pub(crate) queued: HashSet<String>,
    /// The chat, which writes the notice of a memory review. Weak, so a closed chat still ends.
    pub(crate) commands: mpsc::WeakSender<Work>,
    /// Prompts delivered since the chat opened, as Node's `createTurnCounter` counts them.
    pub(crate) turns: usize,
}

impl Report {
    /// Sends the chat's events in order until it ends. A lost one leaves an old status on
    /// screen until the next, so a failure is logged and the chat goes on.
    pub(crate) async fn follow(
        mut self,
        started: Value,
        mut events: broadcast::Receiver<Value>,
        mut end: oneshot::Receiver<()>,
        told: oneshot::Sender<()>,
    ) {
        self.send(started).await;
        let _ = told.send(());
        if !self.queued.is_empty() {
            // A resumed chat's queue, which no event of its own announces.
            let envelope = json!({"v":1,"sessionId":self.session,"ts":crate::native_chat::now(),
                "cursor":{"epoch":"report","seq":0}});
            self.publish(envelope, queue_marker("queue")).await;
        }
        loop {
            tokio::select! {
                // The last events come before the end that follows them.
                biased;
                event = events.recv() => match event {
                    Ok(event) => self.published(&event).await,
                    // The oldest events went; the latest state is still to come.
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break,
                },
                _ = &mut end => break,
            }
        }
        let stopped = json!({"type":"stopped","sessionId":self.session});
        self.send(stopped).await;
    }

    async fn published(&mut self, envelope: &Value) {
        let event = &envelope["event"];
        let item = &event["item"];
        let kept = match item["id"].as_str() {
            Some(id) if item["kind"] == "user_message" => {
                let changed = if item["queued"] == true {
                    self.queued.insert(id.to_owned())
                } else {
                    self.queued.remove(id)
                };
                if item["queued"] != true && item["discarded"] != true {
                    self.turns += 1;
                    if self.turns.is_multiple_of(REVIEW_EVERY) {
                        self.review(event["turnId"].as_str().unwrap_or_default());
                    }
                }
                changed.then(|| queue_marker(id))
            }
            _ => kept(event),
        };
        if let Some(event) = kept {
            self.publish(envelope.clone(), event).await;
        }
    }

    /// Runs beside the chat: a review takes up to 90 seconds.
    fn review(&self, turn: &str) {
        let (bridge, commands) = (self.bridge.clone(), self.commands.clone());
        let (session, turn) = (self.session.clone(), turn.to_owned());
        tokio::spawn(async move {
            match bridge.review_memory(session.clone()).await {
                Ok(0) => {}
                Ok(updates) => {
                    if let Some(chat) = commands.upgrade() {
                        let _ = chat.send(Work::Memory { turn, updates }).await;
                    }
                }
                Err(error) => eprintln!("[memory] {session} could not be reviewed: {error:#}"),
            }
        });
    }

    async fn publish(&self, mut envelope: Value, event: Value) {
        envelope["event"] = event;
        let queued = self.queued.len();
        self.send(json!({"type":"published","queued":queued,"envelope":envelope}))
            .await;
    }

    async fn send(&self, mut event: Value) {
        event["workspaceId"] = json!(self.workspace);
        if let Err(error) = self.bridge.publish(&[Message::Chat { event }]).await {
            eprintln!(
                "[chat-report] {} could not be reported: {error:#}",
                self.session
            );
        }
    }
}

/// A prompt without its content: host-service reads only the queue's length beside it.
fn queue_marker(id: &str) -> Value {
    json!({"type":"item","turnId":id,"item":{
        "id":id,"kind":"user_message","clientId":id,"startedAtMs":0,"content":[]
    }})
}

fn preview(text: &Value) -> Option<String> {
    Some(text.as_str()?.chars().take(PREVIEW).collect())
}

/// What host-service reads of an event, small enough for the bridge.
fn kept(event: &Value) -> Option<Value> {
    match event["type"].as_str()? {
        "item" if event["item"]["kind"] == "agent_message" => {
            let item = &event["item"];
            let text = preview(&item["text"])?;
            // An open reply is empty until it ends.
            (!text.is_empty()).then(|| {
                json!({"type":"item","turnId":event["turnId"],"item":{
                    "id":item["id"],"kind":"agent_message","text":text,
                    "startedAtMs":item["startedAtMs"]
                }})
            })
        }
        "turn" => {
            let turn = &event["turn"];
            let mut kept =
                json!({"id":turn["id"],"status":turn["status"],"startedAtMs":turn["startedAtMs"]});
            if let Some(error) = turn.get("error") {
                let message = preview(&error["message"]).unwrap_or_default();
                kept["error"] = json!({"message":message,"kind":error["kind"]});
            }
            Some(json!({"type":"turn","turn":kept}))
        }
        "session" => {
            let mut kept = serde_json::Map::new();
            for key in ["status", "harness", "harnessSessionId", "title"] {
                if let Some(value) = preview(&event["session"][key]) {
                    kept.insert(key.into(), json!(value));
                }
            }
            Some(json!({"type":"session","session":kept}))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;

    use super::*;

    #[tokio::test]
    async fn a_chat_reports_its_start_state_queue_and_end_in_order() {
        let (url, seen) = crate::bridge::testing::server(StatusCode::OK).await;
        let (events, receiver) = broadcast::channel(16);
        let (ended, end) = oneshot::channel();
        let report = Report {
            bridge: Bridge::new(&url, "s3cret".into(), reqwest::Client::new()),
            session: "rust:1".into(),
            workspace: "w1".into(),
            queued: HashSet::from(["kept".to_owned()]),
            commands: mpsc::channel(1).0.downgrade(),
            turns: 0,
        };
        let envelope = |event: Value| json!({"v":1,"sessionId":"rust:1","cursor":{"epoch":"e","seq":1},"ts":1,"event":event});
        for event in [
            json!({"type":"item","turnId":"t2","item":{"id":"q","kind":"user_message","queued":true,"content":["long"]}}),
            json!({"type":"item","turnId":"t","item":{"id":"r","kind":"agent_message","text":"é".repeat(5000),"startedAtMs":1}}),
            json!({"type":"turn","turn":{"id":"t","status":"failed","startedAtMs":1,"error":{"message":"no","kind":"usage_limit","detail":"secret"}}}),
            json!({"type":"session","session":{"status":"idle","harness":"agy-acp","configOptions":[1]}}),
        ] {
            events.send(envelope(event)).unwrap();
        }
        ended.send(()).unwrap();
        report
            .follow(
                json!({"type":"started","sessionId":"rust:1"}),
                receiver,
                end,
                oneshot::channel().0,
            )
            .await;
        let sent: Vec<Value> = seen
            .lock()
            .unwrap()
            .iter()
            .flat_map(|(_, body)| body["messages"].as_array().cloned().unwrap_or_default())
            .map(|message| message["event"].clone())
            .collect();
        let types: Vec<&str> = sent.iter().filter_map(|e| e["type"].as_str()).collect();
        assert_eq!(
            types,
            [
                "started",
                "published",
                "published",
                "published",
                "published",
                "published",
                "stopped"
            ]
        );
        assert!(sent.iter().all(|event| event["workspaceId"] == "w1"));
        // What already waits is told at the start, and each change as it happens, without its text.
        assert_eq!(
            (&sent[1]["queued"], &sent[2]["queued"]),
            (&json!(1), &json!(2))
        );
        assert_eq!(sent[2]["envelope"]["event"]["item"]["content"], json!([]));
        let reply = &sent[3]["envelope"]["event"]["item"]["text"];
        assert_eq!(reply.as_str().unwrap().chars().count(), PREVIEW);
        assert_eq!(
            sent[4]["envelope"]["event"]["turn"]["error"],
            json!({"message":"no","kind":"usage_limit"})
        );
        assert_eq!(
            sent[5]["envelope"]["event"]["session"],
            json!({"status":"idle","harness":"agy-acp"})
        );
    }

    #[tokio::test]
    async fn every_tenth_delivered_prompt_asks_for_one_memory_review() {
        let (url, seen) = crate::bridge::testing::server(StatusCode::OK).await;
        let (chat, mut work) = mpsc::channel(4);
        let mut report = Report {
            bridge: Bridge::new(&url, "s3cret".into(), reqwest::Client::new()),
            session: "rust:1".into(),
            workspace: "w1".into(),
            queued: HashSet::new(),
            commands: chat.downgrade(),
            turns: 0,
        };
        let prompt = |n: usize, field: &str| {
            let mut item = json!({"id":format!("p{n}"),"kind":"user_message","content":[]});
            item[field] = json!(true);
            json!({"event":{"type":"item","turnId":format!("t{n}"),"item":item}})
        };
        // A prompt that waited counts once, when it is delivered; a removed one never does.
        report.published(&prompt(1, "queued")).await;
        report.published(&prompt(99, "discarded")).await;
        for n in 1..=11 {
            report.published(&prompt(n, "sent")).await;
        }
        let Some(Work::Memory { turn, updates }) = work.recv().await else {
            panic!("no review came back");
        };
        assert_eq!((turn.as_str(), updates), ("t10", 2));
        let reviews: Vec<Value> = seen
            .lock()
            .unwrap()
            .iter()
            .flat_map(|(_, body)| body["messages"].as_array().cloned().unwrap_or_default())
            .filter(|message| message["kind"] == "memoryReview")
            .collect();
        assert_eq!(
            reviews,
            [json!({"kind":"memoryReview","sessionId":"rust:1"})]
        );
    }
}
