//! What the sidebar and notifications show of a chat this host runs: the agent in the chat's
//! terminal, its state, its queue and its background work (`createChatAgentBridge` for the chats
//! Node runs). host-service holds the event bus and the list the sidebar reads, so every change
//! goes to it over the bridge, and it shows what it is told.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::{
    sync::{Mutex, broadcast, mpsc, oneshot},
    time::Instant,
};

use crate::{
    bridge::{Bridge, Message},
    memory::review::Reviewer,
    native_chat::{Work, now},
};

/// `MAX_PREVIEW_LENGTH`: how much of a reply a notification shows.
const PREVIEW: usize = 4000;
/// `DETAIL_BROADCAST_MS`: what a background task is at changes in the sidebar this often.
const DETAIL: Duration = Duration::from_secs(2);

/// The running chats that have a terminal, oldest first. A terminal shows one of them. Held while
/// host-service is told, so changes reach it in the order they happened.
#[derive(Clone, Default)]
pub(crate) struct Terminals(Arc<Mutex<Vec<Listed>>>);

struct Listed {
    session: String,
    terminal: String,
    shown: bool,
    status: Status,
}

/// A chat as the sidebar shows it.
#[derive(Clone)]
pub(crate) struct Status {
    /// What host-service lists: `eventType` at `at`, the queue and the background work.
    chat: Value,
    /// The agent's last reply in this turn, shown when it ends.
    reply: Option<String>,
    /// How the last turn ended, when it did not complete.
    ended: Option<Ended>,
    /// Its agent started.
    established: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Ended {
    Stopped,
    Failed,
}

/// What an event changes in the sidebar.
#[derive(Debug, PartialEq)]
enum Change {
    None,
    /// Only what a background task is at.
    Detail,
    Listed,
    /// With the event that notifies and names the workspace: `eventType` and `preview`.
    Lifecycle(Value),
}

impl Status {
    pub(crate) fn new(session: &str, agent: &str, native_id: &str, pid: Option<u32>) -> Self {
        Self {
            chat: json!({
                "sessionId":session,"agentId":agent,"agentSessionId":native_id,"pid":pid,
                "eventType":"Attached","at":now(),"queuedPrompts":0,"backgroundTasks":[]
            }),
            reply: None,
            ended: None,
            established: false,
        }
    }

    fn read(&mut self, envelope: &Value) -> Change {
        let delta = &envelope["delta"];
        if delta["type"] == "background" {
            let tasks = self.chat["backgroundTasks"].as_array_mut();
            let task = tasks.and_then(|all| all.iter_mut().find(|t| t["id"] == delta["itemId"]));
            return task.map_or(Change::None, |task| {
                task["detail"] = delta["append"].clone();
                Change::Detail
            });
        }
        let event = &envelope["event"];
        match event["type"].as_str() {
            Some("turn") => {
                let (turn, kind) = (&event["turn"], &event["turn"]["error"]["kind"]);
                self.ended = match turn["status"].as_str() {
                    Some("failed") if kind != "usage_limit" => Some(Ended::Failed),
                    Some("interrupted") if kind != "host_stopped" => Some(Ended::Stopped),
                    _ => None,
                };
                Change::None
            }
            // A sub-agent's reply has a parent. An open reply is empty until it ends.
            Some("item") if event["item"]["parentItemId"].is_null() => {
                let item = &event["item"];
                if item["kind"] == "agent_message"
                    && let Some(text) = item["text"].as_str().filter(|text| !text.is_empty())
                {
                    self.reply = Some(text.chars().take(PREVIEW).collect());
                }
                Change::None
            }
            Some("session") => self.session(&event["session"]),
            _ => Change::None,
        }
    }

    fn session(&mut self, session: &Value) -> Change {
        let mut change = Change::None;
        let tasks = &session["backgroundTasks"];
        if tasks.is_array() && *tasks != self.chat["backgroundTasks"] {
            let same = without_details(tasks) == without_details(&self.chat["backgroundTasks"]);
            change = if same { Change::Detail } else { Change::Listed };
            self.chat["backgroundTasks"] = tasks.clone();
        }
        let native_id = &session["harnessSessionId"];
        if native_id.is_string() && *native_id != self.chat["agentSessionId"] {
            self.chat["agentSessionId"] = native_id.clone();
            self.chat["at"] = json!(now());
            change = Change::Listed;
        }
        let status = session["status"].as_str().unwrap_or_default();
        self.established |= matches!(status, "running" | "awaiting_input" | "idle");
        let event = match status {
            "running" => "Start",
            "awaiting_input" => "PermissionRequest",
            "idle" if self.ended != Some(Ended::Failed) => "Stop",
            "idle" | "dead" => "Failed",
            _ => return change,
        };
        let last = self.chat["eventType"].as_str().unwrap_or_default();
        let in_turn = matches!(last, "Start" | "PermissionRequest");
        // An agent that rests without a turn has finished nothing.
        if event == last || (status == "idle" && !in_turn) {
            return change;
        }
        self.chat["eventType"] = json!(event);
        // A stop the owner made needs no review mark and no notification.
        if event == "Stop" && self.ended == Some(Ended::Stopped) {
            return Change::Listed;
        }
        self.chat["at"] = json!(now());
        let mut lifecycle = json!({"eventType":event});
        match event {
            "Start" => self.reply = None,
            "Stop" if self.reply.is_some() => lifecycle["preview"] = json!(self.reply),
            _ => {}
        }
        Change::Lifecycle(lifecycle)
    }
}

fn without_details(tasks: &Value) -> Vec<Value> {
    let mut tasks = tasks.as_array().cloned().unwrap_or_default();
    for task in tasks.iter_mut().filter_map(Value::as_object_mut) {
        task.remove("detail");
    }
    tasks
}

pub(crate) struct Report {
    pub(crate) bridge: Bridge,
    pub(crate) terminals: Terminals,
    pub(crate) reviewer: Reviewer,
    pub(crate) session: String,
    pub(crate) workspace: String,
    /// `None` for a chat without a pane, which the sidebar lists under no terminal.
    pub(crate) terminal: Option<String>,
    pub(crate) status: Status,
    /// Prompts waiting in the chat's queue.
    pub(crate) queued: HashSet<String>,
    /// The chat, which writes the notice of a memory review. Weak, so a closed chat still ends.
    pub(crate) commands: mpsc::WeakSender<Work>,
}

impl Report {
    /// Shows the chat until it ends. A lost message leaves an old state on screen until the next,
    /// so a failure is logged and the chat goes on. `login` is the account its agent signs in
    /// with, which host-service reads.
    pub(crate) async fn follow(
        mut self,
        login: Value,
        mut events: broadcast::Receiver<Value>,
        mut end: oneshot::Receiver<()>,
        told: oneshot::Sender<()>,
    ) {
        self.started(login).await;
        let _ = told.send(());
        let mut detail: Option<Instant> = None;
        loop {
            tokio::select! {
                // The last events come before the end that follows them.
                biased;
                event = events.recv() => match event {
                    Ok(event) => match self.published(&event).await {
                        Change::None => {}
                        Change::Detail => {
                            detail.get_or_insert_with(|| Instant::now() + DETAIL);
                        }
                        // It carried the details too.
                        Change::Listed | Change::Lifecycle(_) => detail = None,
                    },
                    // The oldest events went; the latest state is still to come.
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break,
                },
                () = tokio::time::sleep_until(detail.unwrap_or_else(Instant::now)),
                    if detail.is_some() =>
                {
                    detail = None;
                    self.changed(&Change::Listed, false).await;
                }
                _ = &mut end => break,
            }
        }
        self.stopped().await;
    }

    async fn published(&mut self, envelope: &Value) -> Change {
        let event = &envelope["event"];
        let item = &event["item"];
        let mut change = self.status.read(envelope);
        if let Some(id) = item["id"].as_str()
            && item["kind"] == "user_message"
        {
            let moved = if item["queued"] == true {
                self.queued.insert(id.to_owned())
            } else {
                self.queued.remove(id)
            };
            // The owner's own prompt, delivered: a sub-agent's has no client ID.
            if item["clientId"].is_string() && item["queued"] != true {
                self.review(envelope, id);
            }
            if moved {
                self.status.chat["queuedPrompts"] = json!(self.queued.len());
                change = Change::Listed;
            }
        }
        // Lists of chats show a chat's title and state.
        self.changed(&change, event["type"] == "session").await;
        change
    }

    /// Runs beside the chat: a review takes up to 90 seconds.
    fn review(&self, envelope: &Value, prompt: &str) {
        let (reviewer, commands) = (self.reviewer.clone(), self.commands.clone());
        let (session, prompt) = (self.session.clone(), prompt.to_owned());
        let turn = envelope["event"]["turnId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let seq = envelope["cursor"]["seq"].as_i64().unwrap_or_default();
        tokio::spawn(async move {
            match reviewer.prompted(&session, &prompt, seq).await {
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

    async fn started(&mut self, login: Value) {
        self.status.chat["queuedPrompts"] = json!(self.queued.len());
        let mut listed = self.terminals.0.lock().await;
        let shown = self.terminal.as_ref().map(|terminal| {
            for other in listed.iter_mut().filter(|c| c.terminal == *terminal) {
                other.shown = false;
            }
            listed.push(Listed {
                session: self.session.clone(),
                terminal: terminal.clone(),
                shown: true,
                status: self.status.clone(),
            });
            json!({"id":terminal,"chat":self.status.chat,"started":true,"login":login})
        });
        self.send(true, shown).await;
    }

    async fn changed(&self, change: &Change, listing: bool) {
        // Most events are pieces of text, which the sidebar does not show.
        if *change == Change::None && !listing {
            return;
        }
        let mut listed = self.terminals.0.lock().await;
        let own = listed.iter_mut().find(|c| c.session == self.session);
        let shown = own.and_then(|own| {
            own.status = self.status.clone();
            let lifecycle = match change {
                Change::None | Change::Detail => return None,
                Change::Listed => Value::Null,
                Change::Lifecycle(event) => event.clone(),
            };
            own.shown
                .then(|| json!({"id":own.terminal,"chat":own.status.chat,"lifecycle":lifecycle}))
        });
        self.send(listing, shown).await;
    }

    /// The terminal lists no chat now, or again the one before it when this one never started.
    async fn stopped(&self) {
        let mut listed = self.terminals.0.lock().await;
        let own = listed.iter().position(|c| c.session == self.session);
        let own = own.map(|at| listed.remove(at)).filter(|own| own.shown);
        let shown = own.map(|own| {
            let before = listed
                .iter_mut()
                .rfind(|c| !own.status.established && c.terminal == own.terminal);
            let chat = before.map(|before| {
                before.shown = true;
                before.status.chat["at"] = json!(now());
                before.status.chat.clone()
            });
            json!({"id":own.terminal,"chat":chat})
        });
        self.send(true, shown).await;
    }

    async fn send(&self, listing: bool, terminal: Option<Value>) {
        if !listing && terminal.is_none() {
            return; // An old chat whose terminal shows another.
        }
        let event = json!({
            "workspaceId":self.workspace,"listingChanged":listing,"terminal":terminal
        });
        if let Err(error) = self.bridge.publish(&[Message::Chat { event }]).await {
            eprintln!(
                "[chat-report] {} could not be reported: {error:#}",
                self.session
            );
        }
    }
}

#[cfg(test)]
mod tests;
