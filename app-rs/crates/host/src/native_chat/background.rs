//! Work that can outlive the turn it started in: sub-agents, background tasks, and the questions
//! they ask. Agents report it in JetBrains AIR's form, as to Node's `acpAdapter.ts`.

use super::{
    AcpStdio, Approval, TurnStream, asks_a_person, clipped, now, publish, record_patch,
    session_patch, write,
};
use crate::{acp_stdio::undecided, chat_journal::Session};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::broadcast;

/// A task's detail line changes at most this often on screen.
const DETAIL_MS: i64 = 1000;

pub(super) struct Background {
    pub(super) db: PathBuf,
    pub(super) session: Arc<Session>,
    pub(super) events: broadcast::Sender<Value>,
    pub(super) native_id: String,
    /// The chat's latest turn, which this work is shown under.
    turn: Option<LatestTurn>,
    /// Streams of turns before it whose tool calls still run.
    earlier: Vec<TurnStream>,
    /// `backgroundTasks` in the chat's state.
    tasks: Vec<Value>,
    /// When each task's detail was last sent.
    details: HashMap<String, i64>,
    /// When a task last ended.
    ended_at: Option<i64>,
    children: HashMap<String, Child>,
    finished: HashSet<String>,
    /// Several can wait together: Claude asks for parallel tool calls at the same time.
    pub(super) approvals: Vec<Approval>,
    /// Approval IDs already used: a second request for one tool call gets its own item.
    used: HashSet<String>,
}

struct LatestTurn {
    id: String,
    started: i64,
    completed: bool,
    /// What it streamed, between turns: late updates and a turn the agent reopens go on in it.
    stream: Option<TurnStream>,
}

impl LatestTurn {
    fn new(id: String, started: i64) -> Self {
        Self {
            id,
            started,
            completed: false,
            stream: None,
        }
    }
}

/// A sub-agent that still works.
struct Child {
    item: Value,
    /// The session that started it.
    parent: String,
    stream: TurnStream,
}

fn update<'a>(frame: &'a Value, kind: &str) -> Option<&'a Value> {
    let update = &frame["params"]["update"];
    (frame["method"] == "session/update" && update["sessionUpdate"] == kind).then_some(update)
}

pub(super) fn name(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.is_empty())
}

/// The state of work that has ended, as `isTerminalAirState` tells it.
pub(super) fn end_state(update: &Value) -> Option<&str> {
    update["state"]
        .as_str()
        .filter(|state| !matches!(*state, "running" | "pending" | "paused" | "stopping"))
}

pub(super) fn child_status(state: &str) -> &'static str {
    match state {
        "failed" | "disconnected" => "failed",
        "cancelled" | "stopped" => "canceled",
        _ => "completed",
    }
}

/// The item a sub-agent is shown as, with its own work under it.
pub(super) fn child_item(id: &str, update: &Value) -> Value {
    let task = clipped(update["task"].as_str(), 64 * 1024);
    let title = clipped(update["name"].as_str(), 1024).or(task);
    json!({
        "id":format!("subagent:{id}"),"kind":"tool_call","title":title.unwrap_or_default(),
        "toolKind":"think","toolName":"subagent","status":"running","subagent":true,
        "startedAtMs":now(),
        "content":task.map(|text| json!({"type":"text","text":text})).into_iter().collect::<Vec<_>>()
    })
}

/// The agent's task for a turn it starts without a prompt, such as its reply to finished
/// background work.
pub(super) fn own_turn(frame: &Value, native_id: &str) -> Option<String> {
    update(frame, "async_task_spawned")
        .filter(|update| update["taskType"] == "turn" && frame["params"]["sessionId"] == native_id)
        .and_then(|update| name(&update["asyncTaskId"]))
        .map(str::to_owned)
}

/// The state `task` ended in, when the frame says so.
pub(super) fn ended<'a>(frame: &'a Value, task: &str) -> Option<&'a str> {
    update(frame, "async_task_state_update")
        .filter(|update| update["asyncTaskId"] == task)
        .and_then(end_state)
}

/// Background work goes on when the journal misses a write of it.
fn logged<T>(result: Result<T>) -> Option<T> {
    result
        .inspect_err(|error| eprintln!("[native-chat] background work not written: {error:#}"))
        .ok()
}

impl Background {
    pub(super) fn new(
        db: &Path,
        session: &Arc<Session>,
        events: &broadcast::Sender<Value>,
        native_id: &str,
    ) -> Self {
        Self {
            db: db.to_owned(),
            session: session.clone(),
            events: events.clone(),
            native_id: native_id.to_owned(),
            turn: None,
            earlier: Vec::new(),
            tasks: Vec::new(),
            details: HashMap::new(),
            ended_at: None,
            children: HashMap::new(),
            finished: HashSet::new(),
            approvals: Vec::new(),
            used: HashSet::new(),
        }
    }

    /// A prompt's turn began.
    pub(super) async fn began(&mut self, turn: &str) {
        self.leave_turn().await;
        self.turn = Some(LatestTurn::new(turn.to_owned(), now()));
    }

    async fn leave_turn(&mut self) {
        if let Some(mut stream) = self.turn.take().and_then(|turn| turn.stream) {
            logged(stream.close().await);
            if stream.busy() {
                self.earlier.push(stream);
            }
        }
    }

    /// A turn the agent starts by itself. A reply to background work goes on in the turn that
    /// started the work. A stopped or failed turn keeps its ending, and a wakeup gets its own.
    pub(super) async fn begin_own(&mut self) -> Result<String> {
        let reopens = self.turn.as_ref().is_some_and(|turn| {
            let follows = self.ended_at.is_some_and(|ended| ended >= turn.started);
            turn.completed && (follows || !self.tasks.is_empty())
        });
        if !reopens {
            self.leave_turn().await;
        }
        let reopened = self.turn.take();
        let (session, id) = (
            self.session.clone(),
            reopened.as_ref().map(|turn| turn.id.clone()),
        );
        let (id, started, durable) = write(self.db.clone(), move |j| {
            j.begin_own_turn(&session, now(), id.as_deref())
        })
        .await?;
        publish(&self.events, durable);
        let turn = match reopened {
            Some(turn) => {
                self.ended_at = None;
                LatestTurn {
                    completed: false,
                    ..turn
                }
            }
            None => LatestTurn::new(id.clone(), started),
        };
        self.turn = Some(turn);
        Ok(id)
    }

    /// The running turn's stream. A reopened turn goes on in its own.
    pub(super) fn stream(&mut self, turn: &str) -> TurnStream {
        let kept = self.turn.as_mut().and_then(|turn| turn.stream.take());
        let mut stream = kept.unwrap_or_else(|| {
            TurnStream::new(&self.db, &self.session, &self.events, &self.native_id, turn)
        });
        stream.late = false;
        stream
    }

    /// Takes the stream back as its turn ends. The turn's end writes the open reply.
    pub(super) fn finished_turn(&mut self, mut stream: TurnStream, completed: bool) {
        stream.late = true;
        stream.open = false;
        stream.kind = "agent_message";
        stream.segment += 1;
        stream.says_limit = false;
        stream.quota = None;
        if let Some(turn) = &mut self.turn {
            turn.completed = completed;
            turn.stream = Some(stream);
        }
    }

    /// Takes the agent's word on its own session between turns, such as a command that ends.
    pub(super) async fn late(&mut self, frame: &Value) {
        if let Some(stream) = self.turn.as_mut().and_then(|turn| turn.stream.as_mut()) {
            logged(stream.update(frame).await);
        } else if let Some(patch) = session_patch(frame, &self.native_id) {
            logged(record_patch(&self.db, &self.session, &self.events, patch, None).await);
        }
    }

    /// A person must answer, or a sub-agent works.
    pub(super) fn busy(&self) -> bool {
        !self.approvals.is_empty() || !self.children.is_empty()
    }

    /// Nothing is lost when the agent stops now.
    pub(super) fn idle(&self) -> bool {
        self.tasks.is_empty() && !self.busy()
    }

    pub(super) fn knows(&self, session: &Value) -> bool {
        session
            .as_str()
            .is_some_and(|id| id == self.native_id || self.children.contains_key(id))
    }

    /// Takes a notification about background work. `false` when it is the chat's own.
    pub(super) async fn take(&mut self, acp: &AcpStdio, frame: &Value) -> bool {
        let params = &frame["params"];
        let (Some(from), Some(kind)) = (
            params["sessionId"].as_str(),
            params["update"]["sessionUpdate"].as_str(),
        ) else {
            return false;
        };
        if frame["method"] != "session/update" {
            return false;
        }
        let update = &params["update"];
        match kind {
            "async_task_spawned" => self.task_started(from, update).await,
            "async_task_progress" => {
                if let (Some(task), Some(summary)) =
                    (name(&update["asyncTaskId"]), name(&update["summary"]))
                {
                    self.detail(task, summary);
                }
            }
            "async_task_state_update" => {
                if end_state(update).is_some() {
                    self.end_tasks(|task| task["id"] == update["asyncTaskId"])
                        .await;
                }
            }
            "subagent_spawned" => self.child_started(from, update).await,
            "subagent_state_update" => {
                if let (Some(child), Some(state)) =
                    (name(&update["subagentSessionId"]), end_state(update))
                {
                    self.child_ended(acp, child, child_status(state)).await;
                }
            }
            _ if from == self.native_id => {
                let tool = update["toolCallId"].as_str().unwrap_or_default();
                let Some(at) = self
                    .earlier
                    .iter()
                    .position(|stream| stream.tools.contains_key(tool))
                else {
                    return false;
                };
                logged(self.earlier[at].update(frame).await);
                if !self.earlier[at].busy() {
                    self.earlier.remove(at);
                }
            }
            _ => {
                let Some(child) = self.children.get_mut(from) else {
                    return true;
                };
                logged(child.stream.update(frame).await);
                if matches!(kind, "tool_call" | "tool_call_update")
                    && let Some(title) = name(&update["title"])
                {
                    let task = child.item["id"].as_str().unwrap_or_default().to_owned();
                    self.detail(&task, title);
                }
            }
        }
        true
    }

    async fn show_tasks(&self) {
        let patch = json!({"backgroundTasks":self.tasks});
        logged(record_patch(&self.db, &self.session, &self.events, patch, None).await);
    }

    async fn task_started(&mut self, from: &str, update: &Value) {
        let Some(id) = name(&update["asyncTaskId"]) else {
            return;
        };
        // A turn the agent starts while one runs is part of that one.
        if update["taskType"] == "turn" || self.finished.contains(from) {
            return;
        }
        let mut task = json!({
            "id":id,"kind":"process",
            "name":clipped(name(&update["name"]).or(name(&update["description"])), 1024).unwrap_or_default(),
            "canStop":update["canStop"] == true,"startedAtMs":now()
        });
        if let Some(owner) = self.children.get(from) {
            task["parentId"] = owner.item["id"].clone();
        }
        self.tasks.retain(|other| other["id"] != id);
        self.tasks.push(task);
        self.show_tasks().await;
    }

    async fn end_tasks(&mut self, ends: impl Fn(&Value) -> bool) {
        let before = self.tasks.len();
        self.tasks.retain(|task| !ends(task));
        if self.tasks.len() != before {
            self.ended_at = Some(now());
            self.show_tasks().await;
        }
    }

    /// shortcut: a detail that comes within a second of the last waits for the next one; send it
    /// on a timer if the last word of a quiet task matters.
    fn detail(&mut self, task: &str, detail: &str) {
        let Some(shown) = self.tasks.iter_mut().find(|other| other["id"] == task) else {
            return;
        };
        let detail = clipped(Some(detail), 1024).unwrap_or_default();
        if shown["detail"] == detail {
            return;
        }
        shown["detail"] = json!(detail);
        let at = now();
        let last = self.details.entry(task.to_owned()).or_default();
        if at - *last < DETAIL_MS {
            return;
        }
        *last = at;
        let _ = self
            .events
            .send(json!({"v":1,"sessionId":self.session.id,"ts":at,
            "delta":{"type":"background","itemId":task,"append":detail}}));
    }

    async fn child_started(&mut self, from: &str, update: &Value) {
        let (Some(id), Some(turn)) = (name(&update["subagentSessionId"]), &self.turn) else {
            return;
        };
        if self.children.contains_key(id) || self.finished.contains(id) {
            return;
        }
        let turn = turn.id.clone();
        let mut item = child_item(id, update);
        let mut shown = json!({
            "id":item["id"],"kind":"subagent","name":clipped(item["title"].as_str(), 1024).unwrap_or_default(),
            "canStop":false,
            "startedAtMs":item["startedAtMs"]
        });
        if let Some(parent) = self.children.get_mut(from) {
            logged(parent.stream.close().await);
            item["parentItemId"] = parent.item["id"].clone();
            shown["parentId"] = parent.item["id"].clone();
        }
        let mut stream = TurnStream::new(&self.db, &self.session, &self.events, id, &turn);
        stream.belongs_to(id);
        self.record(&turn, item.clone()).await;
        let child = Child {
            item,
            parent: from.to_owned(),
            stream,
        };
        self.children.insert(id.to_owned(), child);
        self.tasks.push(shown);
        self.show_tasks().await;
    }

    async fn child_ended(&mut self, acp: &AcpStdio, id: &str, status: &str) {
        let Some(mut child) = self.children.remove(id) else {
            return;
        };
        self.finished.insert(id.to_owned());
        logged(child.stream.close().await);
        logged(child.stream.end_compactions().await);
        let mut under = HashSet::from([id.to_owned()]);
        while let Some(next) = self
            .children
            .iter()
            .find(|(id, child)| under.contains(&child.parent) && !under.contains(*id))
        {
            under.insert(next.0.clone());
        }
        self.drop_approvals(acp, |asked| {
            asked
                .child
                .as_ref()
                .is_some_and(|child| under.contains(child))
        })
        .await;
        child.item["status"] = json!(status);
        child.item["completedAtMs"] = json!(now());
        let item = child.item["id"].clone();
        self.record(&child.stream.turn, child.item).await;
        // The agent says nothing more of a task once the sub-agent that started it ends.
        self.end_tasks(|task| {
            task["id"] == item || (task["kind"] == "process" && task["parentId"] == item)
        })
        .await;
    }

    async fn record(&self, turn: &str, item: Value) {
        let (session, turn) = (self.session.clone(), turn.to_owned());
        let durable = write(self.db.clone(), move |j| {
            j.record_late(&session, &turn, item, now())
        })
        .await;
        if let Some(durable) = logged(durable) {
            publish(&self.events, durable);
        }
    }

    /// Shows an agent's question. `false` when it is not one a person can answer here.
    pub(super) async fn raise(&mut self, frame: &Value) -> Result<bool> {
        let from = frame["params"]["sessionId"].as_str().unwrap_or_default();
        let child = self.children.get(from);
        let native_id = child.map_or(self.native_id.as_str(), |_| from);
        let (Some(mut asked), Some(turn)) = (Approval::parse(frame, native_id), &self.turn) else {
            return Ok(false);
        };
        asked.turn = turn.id.clone();
        if let Some(child) = child {
            asked.turn = child.stream.turn.clone();
            asked.child = Some(from.to_owned());
            asked.item["parentItemId"] = child.item["id"].clone();
            if let Some(tool) = asked.item["targetItemId"].as_str() {
                let target = format!("{}{tool}", child.stream.prefix);
                if asked.item.get("form").is_none() {
                    asked.item["id"] = json!(format!("approval:{target}"));
                }
                asked.item["targetItemId"] = json!(target);
            }
        }
        let base = asked.item["id"].as_str().unwrap_or_default().to_owned();
        let mut id = base.clone();
        while self.used.contains(&id) {
            id = format!("{base}:{}", self.used.len());
        }
        self.used.insert(id.clone());
        asked.item["id"] = json!(id);
        self.write_approval(&asked, true).await?;
        self.approvals.push(asked);
        Ok(true)
    }

    /// Takes what came as a turn ended. Only background work can still use an answer.
    pub(super) async fn take_at_end(&mut self, acp: &AcpStdio, frame: &Value) -> bool {
        if frame["method"] == "$/cancel_request" {
            self.withdraw(&frame["params"]["requestId"]).await;
            return true;
        }
        if frame["method"].as_str().is_some_and(asks_a_person) {
            let from = frame["params"]["sessionId"].as_str().unwrap_or_default();
            return self.children.contains_key(from) && self.raise(frame).await.unwrap_or(false);
        }
        self.take(acp, frame).await
    }

    async fn write_approval(&self, asked: &Approval, waiting: bool) -> Result<()> {
        let (session, turn, item) = (self.session.clone(), asked.turn.clone(), asked.item.clone());
        let durable = write(self.db.clone(), move |j| {
            j.record_approval(&session, &turn, item, now(), waiting)
        })
        .await?;
        publish(&self.events, durable);
        Ok(())
    }

    async fn mark_stale(&self, asked: &mut Approval) {
        asked.item["status"] = json!("stale");
        asked.item["completedAtMs"] = json!(now());
        logged(self.write_approval(asked, !self.approvals.is_empty()).await);
    }

    /// Answers an agent's question. `true` beside the result when the agent cannot be reached.
    pub(super) async fn answer(
        &mut self,
        acp: &AcpStdio,
        id: &str,
        decision: Value,
    ) -> (Result<Value>, bool) {
        let Some(at) = self
            .approvals
            .iter()
            .position(|asked| asked.item["id"] == id)
        else {
            return (Err(anyhow::anyhow!("Approval is no longer pending")), false);
        };
        let outcome = match self.approvals[at].outcome(&decision) {
            Ok(outcome) => outcome,
            Err(error) => return (Err(error), false),
        };
        let mut asked = self.approvals.remove(at);
        let answered = async {
            acp.respond(&asked.request, outcome).await?;
            asked.item["status"] = json!("answered");
            asked.item["decision"] = decision;
            asked.item["completedAtMs"] = json!(now());
            self.write_approval(&asked, !self.approvals.is_empty())
                .await
                .context("The answer could not be recorded")
        }
        .await;
        match answered {
            Ok(()) => (Ok(Value::Null), false),
            Err(error) => {
                if let Some(item) = asked.item.as_object_mut() {
                    item.remove("decision");
                }
                self.mark_stale(&mut asked).await;
                (Err(error), true)
            }
        }
    }

    /// The agent no longer needs an answer (`$/cancel_request`).
    pub(super) async fn withdraw(&mut self, request: &Value) {
        if let Some(at) = self
            .approvals
            .iter()
            .position(|asked| asked.request == *request)
        {
            let mut asked = self.approvals.remove(at);
            self.mark_stale(&mut asked).await;
        }
    }

    async fn drop_approvals(&mut self, acp: &AcpStdio, drops: impl Fn(&Approval) -> bool) {
        while let Some(at) = self.approvals.iter().position(&drops) {
            let mut asked = self.approvals.remove(at);
            self.mark_stale(&mut asked).await;
            let method = if asked.item.get("form").is_some() {
                "elicitation/create"
            } else {
                "session/request_permission"
            };
            let _ = acp.respond(&asked.request, undecided(method)).await;
        }
    }

    /// The turn's own questions have no one to answer them. A working sub-agent's stay.
    pub(super) async fn drop_turn_approvals(&mut self, acp: &AcpStdio) {
        self.drop_approvals(acp, |asked| asked.child.is_none())
            .await;
    }

    /// The agent is gone: everything it still ran ends as `status`, `stopped` or `failed`.
    pub(super) async fn end(&mut self, acp: &AcpStdio, status: &str) {
        self.drop_approvals(acp, |_| true).await;
        let status = if status == "failed" {
            "failed"
        } else {
            "canceled"
        };
        let latest = self.turn.as_mut().and_then(|turn| turn.stream.as_mut());
        for stream in self.earlier.iter_mut().chain(latest) {
            logged(stream.close().await);
            stream.settle_tools(status).await;
        }
        self.earlier.clear();
        let children: Vec<String> = self.children.keys().cloned().collect();
        for child in children {
            self.child_ended(acp, &child, status).await;
        }
        self.end_tasks(|_| true).await;
    }
}
