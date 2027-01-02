//! What the sidebar and notifications show of a chat this host runs: the agent in the chat's
//! terminal, its state, its queue and its background work (`createChatAgentBridge` for the chats
//! Node runs). host-service holds the event bus and the list the sidebar reads, so every change
//! goes to it over the bridge, and it shows what it is told.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::{
    sync::{broadcast, mpsc, oneshot},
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

/// The running chats that have a terminal, oldest first. A terminal shows its newest.
#[derive(Clone)]
pub(crate) struct Terminals {
    listed: Arc<Mutex<Vec<Listed>>>,
    /// Filled while `listed` is held, so host-service is told in the order things happened. One
    /// task sends it, so a slow host-service holds up no chat.
    outbox: mpsc::UnboundedSender<Told>,
}

/// A message for host-service, and who waits until it has it.
type Told = (Value, Option<oneshot::Sender<()>>);

struct Listed {
    session: String,
    terminal: String,
    chat: Value,
    /// The account its agent signs in with, which host-service reads.
    login: Value,
}

impl Terminals {
    pub(crate) fn new(bridge: Bridge) -> Self {
        let (outbox, mut waiting) = mpsc::unbounded_channel::<Told>();
        tokio::spawn(async move {
            while let Some((event, told)) = waiting.recv().await {
                // A lost message leaves an old state on screen until the next.
                if let Err(error) = bridge.publish(&[Message::Chat { event }]).await {
                    eprintln!("[chat-report] a chat could not be reported: {error:#}");
                }
                if let Some(told) = told {
                    let _ = told.send(());
                }
            }
        });
        Self {
            listed: Arc::default(),
            outbox,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Listed>> {
        self.listed.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The chat `listed` in its terminal, as host-service reads it.
fn shown(listed: &Listed) -> Value {
    json!({"id":listed.terminal,"chat":listed.chat,"login":listed.login})
}

/// A chat as the sidebar shows it.
pub(crate) struct Status {
    /// What host-service lists: `eventType` at `at`, the queue and the background work.
    chat: Value,
    /// The agent's last reply in this turn, shown when it ends.
    reply: Option<String>,
    /// How the last turn ended, when it did not complete.
    ended: Option<Ended>,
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
    pub(crate) terminals: Terminals,
    pub(crate) reviewer: Reviewer,
    pub(crate) session: String,
    pub(crate) workspace: String,
    /// `None` for a chat without a pane, which the sidebar lists under no terminal.
    pub(crate) terminal: Option<String>,
    pub(crate) status: Status,
    /// Prompts waiting in the chat's queue.
    pub(crate) queued: HashSet<String>,
    /// The chat, which writes the notice of a review. Weak, so a closed chat still ends.
    pub(crate) commands: mpsc::WeakSender<Work>,
}

impl Report {
    /// Shows the chat until it ends. `told` hears when host-service has it.
    pub(crate) async fn follow(
        mut self,
        login: Value,
        mut events: broadcast::Receiver<Value>,
        mut end: oneshot::Receiver<()>,
        told: oneshot::Sender<()>,
    ) {
        self.started(login, told);
        let mut detail: Option<Instant> = None;
        loop {
            tokio::select! {
                // The last events come before the end that follows them.
                biased;
                event = events.recv() => match event {
                    Ok(event) => match self.published(&event) {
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
                    self.changed(&Change::Listed, false);
                }
                _ = &mut end => break,
            }
        }
        self.stopped();
    }

    fn published(&mut self, envelope: &Value) -> Change {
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
        self.changed(&change, event["type"] == "session");
        change
    }

    /// Runs beside the chat: each question takes the agent up to 90 seconds.
    fn review(&self, envelope: &Value, prompt: &str) {
        let (reviewer, commands) = (self.reviewer.clone(), self.commands.clone());
        let (session, prompt) = (self.session.clone(), prompt.to_owned());
        let turn = envelope["event"]["turnId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let seq = envelope["cursor"]["seq"].as_i64().unwrap_or_default();
        tokio::spawn(async move {
            let tell = async |item: Value| {
                if let Some(chat) = commands.upgrade() {
                    let turn = turn.clone();
                    let _ = chat.send(Work::Notice { turn, item }).await;
                }
            };
            let session = match reviewer.due(&session, &prompt, seq).await {
                Ok(Some(session)) => session,
                Ok(None) => return,
                Err(error) => {
                    eprintln!("[memory] {session} could not be read: {error:#}");
                    return;
                }
            };
            match reviewer.review(&session).await {
                Ok(0) => {}
                Ok(updates) => tell(json!({"memoryUpdates":updates})).await,
                Err(error) => eprintln!("[memory] {session} could not be reviewed: {error:#}"),
            }
            match reviewer.learn(&session).await {
                Ok(None) => {}
                Ok(Some(skill)) => tell(skill).await,
                Err(error) => eprintln!("[skills] {session} could not be reviewed: {error:#}"),
            }
        });
    }

    fn started(&mut self, login: Value, told: oneshot::Sender<()>) {
        self.status.chat["queuedPrompts"] = json!(self.queued.len());
        let mut listed = self.terminals.lock();
        let message = self.terminal.as_ref().map(|terminal| {
            let own = Listed {
                session: self.session.clone(),
                terminal: terminal.clone(),
                chat: self.status.chat.clone(),
                login,
            };
            let mut message = shown(&own);
            message["started"] = json!(true);
            listed.push(own);
            message
        });
        self.send(true, message, Some(told));
    }

    fn changed(&self, change: &Change, listing: bool) {
        let lifecycle = match change {
            Change::None | Change::Detail => None,
            Change::Listed => Some(&Value::Null),
            Change::Lifecycle(event) => Some(event),
        };
        // Most events are pieces of text, which the sidebar does not show.
        if lifecycle.is_none() && !listing {
            return;
        }
        let mut listed = self.terminals.lock();
        let newest = listed
            .iter()
            .rfind(|c| Some(&c.terminal) == self.terminal.as_ref())
            .is_some_and(|c| c.session == self.session);
        let own = listed.iter_mut().find(|c| c.session == self.session);
        let message = own.zip(lifecycle).and_then(|(own, lifecycle)| {
            own.chat = self.status.chat.clone();
            let mut message = shown(own);
            message["lifecycle"] = lifecycle.clone();
            newest.then_some(message)
        });
        if listing || message.is_some() {
            self.send(listing, message, None);
        }
    }

    /// The terminal goes back to the chat before this one, when that still runs.
    fn stopped(&self) {
        let mut listed = self.terminals.lock();
        let own = listed.iter().position(|c| c.session == self.session);
        let message = own.map(|at| (at, listed.remove(at))).and_then(|(at, own)| {
            let here = |c: &&Listed| c.terminal == own.terminal;
            if listed[at..].iter().any(|c| here(&c)) {
                return None;
            }
            let before = listed.iter().rfind(here).map(shown);
            Some(before.unwrap_or_else(|| json!({"id":own.terminal,"chat":null})))
        });
        self.send(true, message, None);
    }

    fn send(&self, listing: bool, terminal: Option<Value>, told: Option<oneshot::Sender<()>>) {
        let event = json!({
            "workspaceId":self.workspace,"listingChanged":listing,"terminal":terminal
        });
        let _ = self.terminals.outbox.send((event, told));
    }
}

#[cfg(test)]
mod tests;
