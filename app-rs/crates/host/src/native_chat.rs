//! Isolated native ACP acceptance path. The normal desktop router does not enable it.
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tokio::{
    process::Command,
    sync::{Mutex, broadcast, mpsc, oneshot},
};

use crate::{
    acp_stdio::AcpStdio,
    chat_journal::{ChatJournal, Session, SessionState, SessionStatus, TextTurnOutcome},
};

pub(crate) struct NativeChat {
    db: PathBuf,
    pub(crate) workspace: String,
    cwd: PathBuf,
    command: PathBuf,
    args: Vec<String>,
    creates: Mutex<HashMap<String, Value>>,
    sessions: Mutex<HashMap<String, Live>>,
}

#[derive(Clone)]
struct Live {
    commands: mpsc::Sender<Work>,
    events: broadcast::Sender<Value>,
}

type Reply = oneshot::Sender<Result<Value>>;

enum Work {
    Prompt {
        command: String,
        client: String,
        text: String,
        reply: Reply,
    },
    Cancel {
        turn: String,
        reply: Reply,
    },
    Close {
        user: bool,
        reply: Reply,
    },
}

const START: Duration = Duration::from_secs(15);
const TURN: Duration = Duration::from_secs(120);
const MAX_TEXT: usize = 1024 * 1024;
pub(crate) const MAX_SESSIONS: usize = 8;

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |t| i64::try_from(t.as_millis()).unwrap_or(i64::MAX))
}

async fn write<T: Send + 'static>(
    db: PathBuf,
    action: impl FnOnce(&mut ChatJournal) -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(move || action(&mut ChatJournal::open(&db)?)).await?
}

impl NativeChat {
    pub(crate) fn new(
        db: PathBuf,
        workspace: String,
        cwd: PathBuf,
        command: PathBuf,
        args: Vec<String>,
    ) -> Self {
        Self {
            db,
            workspace,
            cwd,
            command,
            args,
            creates: Mutex::default(),
            sessions: Mutex::default(),
        }
    }

    pub(crate) async fn create(self: Arc<Self>, command_id: String) -> Result<Value> {
        // A disconnected HTTP caller must not abandon ownership after SQLite commits.
        tokio::spawn(async move { self.create_once(command_id).await }).await?
    }

    async fn create_once(&self, command_id: String) -> Result<Value> {
        let mut creates = self.creates.lock().await;
        if let Some(result) = creates.get(&command_id) {
            return Ok(result.clone());
        }
        ensure!(
            creates.len() < 512
                && self
                    .sessions
                    .lock()
                    .await
                    .values()
                    .filter(|s| !s.commands.is_closed())
                    .count()
                    < MAX_SESSIONS,
            "Native chat acceptance limit reached"
        );
        let mut cmd = Command::new(&self.command);
        cmd.args(&self.args).current_dir(&self.cwd);
        let acp = AcpStdio::spawn(&mut cmd)?;
        let init = acp.request("initialize", json!({"protocolVersion":1,"clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false}}), START).await?;
        ensure!(
            init["protocolVersion"] == 1,
            "Unsupported native ACP version"
        );
        let result = acp
            .request(
                "session/new",
                json!({"cwd":self.cwd,"mcpServers":[]}),
                START,
            )
            .await?;
        let agent_id = result["sessionId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("Native agent returned no session ID")?
            .to_owned();
        let workspace = self.workspace.clone();
        let id = agent_id.clone();
        let session = write(self.db.clone(), move |journal| {
            journal.create_ready(&workspace, "agy-acp", now(), id)
        })
        .await?;
        let result = json!({"sessionId":session.id,"epoch":session.epoch});
        let (send, recv) = mpsc::channel(16);
        let (events, _) = broadcast::channel(128);
        self.sessions.lock().await.insert(
            session.id.clone(),
            Live {
                commands: send,
                events: events.clone(),
            },
        );
        creates.insert(command_id, result.clone());
        tokio::spawn(run(self.db.clone(), session, acp, agent_id, recv, events));
        Ok(result)
    }

    pub(crate) async fn subscribe(&self, id: &str) -> Option<broadcast::Receiver<Value>> {
        self.sessions
            .lock()
            .await
            .get(id)
            .filter(|s| !s.commands.is_closed())
            .map(|s| s.events.subscribe())
    }

    pub(crate) async fn live_ids(&self) -> Vec<String> {
        self.sessions
            .lock()
            .await
            .iter()
            .filter(|(_, s)| !s.commands.is_closed())
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub(crate) async fn command(&self, id: &str, name: &str, input: &Value) -> Result<Value> {
        let (tx, rx) = oneshot::channel();
        let work = match name {
            "prompt" => {
                let content = input["content"]
                    .as_array()
                    .context("Expected one text part")?;
                ensure!(
                    content.len() == 1
                        && content[0]["type"] == "text"
                        && content[0].as_object().is_some_and(|p| p.len() == 2)
                        && input.get("steer").is_none()
                        && input.get("snapshotWorktree").is_none_or(|v| v == false),
                    "Only plain text without a checkpoint is supported in native acceptance"
                );
                let text = content[0]["text"]
                    .as_str()
                    .filter(|s| s.len() <= MAX_TEXT)
                    .context("Invalid prompt text")?
                    .to_owned();
                Work::Prompt {
                    command: command_id(input)?.to_owned(),
                    client: string(input, "clientId")?.to_owned(),
                    text,
                    reply: tx,
                }
            }
            "cancelTurn" => {
                command_id(input)?;
                ensure!(
                    input.get("pauseQueue").is_none_or(|v| v == false),
                    "Native acceptance has no prompt queue"
                );
                Work::Cancel {
                    turn: string(input, "turnId")?.to_owned(),
                    reply: tx,
                }
            }
            "closeSession" => Work::Close {
                user: match input.get("userClosed") {
                    Some(v) => v.as_bool().context("Invalid userClosed")?,
                    None => false,
                },
                reply: tx,
            },
            _ => bail!("Command is not supported for a Rust-owned session"),
        };
        let live = self.sessions.lock().await.get(id).cloned();
        if let Some(live) = live
            && !live.commands.is_closed()
        {
            match live.commands.try_send(work) {
                Ok(()) => return rx.await.context("Native session stopped")?,
                Err(mpsc::error::TrySendError::Full(_)) => bail!("Native session is busy"),
                Err(mpsc::error::TrySendError::Closed(_)) if name != "closeSession" => {
                    bail!("Native session is no longer live")
                }
                Err(mpsc::error::TrySendError::Closed(_)) => {}
            }
        }
        if name == "closeSession" {
            let id = id.to_owned();
            let user = input["userClosed"] == true;
            return write(self.db.clone(), move |j| {
                let session = j.session(&id)?.context("Native session not found")?;
                j.close(&session, now(), user)?;
                Ok(Value::Null)
            })
            .await;
        }
        bail!("Native session is no longer live")
    }
}

pub(crate) fn string<'a>(input: &'a Value, key: &str) -> Result<&'a str> {
    input[key]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256)
        .with_context(|| format!("Invalid {key}"))
}

pub(crate) fn command_id(input: &Value) -> Result<&str> {
    let id = string(input, "commandId")?;
    ensure!(crate::chat_journal::uuid_shape(id), "Invalid commandId");
    Ok(id)
}

fn publish(events: &broadcast::Sender<Value>, values: Vec<Value>) {
    for value in values {
        let _ = events.send(value);
    }
}

async fn run(
    db: PathBuf,
    session: Session,
    mut acp: AcpStdio,
    native_id: String,
    mut commands: mpsc::Receiver<Work>,
    events: broadcast::Sender<Value>,
) {
    let session = Arc::new(session);
    let mut notifications = acp.subscribe();
    let mut accepted = HashMap::new();
    let mut failed = false;
    loop {
        let work = tokio::select! {
            work = commands.recv() => work,
            event = notifications.recv() => {
                if matches!(event, Err(broadcast::error::RecvError::Closed)) { failed = true; break; }
                continue;
            }
        };
        match work {
            Some(Work::Prompt {
                command,
                client,
                text,
                reply,
            }) => {
                if let Some(result) = accepted.get(&command).cloned() {
                    let _ = reply.send(Ok(result));
                    continue;
                }
                if accepted.len() >= 2048 {
                    let _ = reply.send(Err(anyhow::anyhow!(
                        "Native command acceptance limit reached"
                    )));
                    continue;
                }
                let handle = session.clone();
                let prompt = text.clone();
                let started = write(db.clone(), move |j| {
                    j.begin_text_turn(&handle, now(), &client, &prompt)
                })
                .await;
                let (turn, durable) = match started {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = reply.send(Err(e));
                        continue;
                    }
                };
                let item = durable[0]["event"]["item"]["id"].clone();
                let result = json!({"itemId":item,"queued":false});
                accepted.insert(command, result.clone());
                publish(&events, durable);
                let _ = reply.send(Ok(result));
                let handle = session.clone();
                let opening = turn.clone();
                match write(db.clone(), move |j| j.begin_reply(&handle, &opening, now())).await {
                    Ok(v) => publish(&events, v),
                    Err(_) => {
                        let handle = session.clone();
                        if let Ok(v) = write(db.clone(), move |j| {
                            j.finish_text_turn(
                                &handle,
                                &turn,
                                now(),
                                "",
                                TextTurnOutcome::Failed("Native reply could not be opened".into()),
                            )
                        })
                        .await
                        {
                            publish(&events, v);
                        }
                        failed = true;
                        break;
                    }
                }
                let result = drive_turn(
                    &acp,
                    &native_id,
                    &session.id,
                    &turn,
                    text,
                    &mut notifications,
                    &mut commands,
                    &events,
                )
                .await;
                failed = matches!(result.outcome, TextTurnOutcome::Failed(_));
                let handle = session.clone();
                let turn_to_finish = turn.clone();
                let finished = write(db.clone(), move |j| {
                    j.finish_text_turn(
                        &handle,
                        &turn_to_finish,
                        now(),
                        &result.text,
                        result.outcome,
                    )
                })
                .await;
                match finished {
                    Ok(v) => publish(&events, v),
                    Err(_) => {
                        failed = true;
                    }
                }
                if let Some((user, reply)) = result.close {
                    let handle = session.clone();
                    let stopped = acp.close().await;
                    let closed = write(db.clone(), move |j| j.close(&handle, now(), user)).await;
                    let _ = reply.send(stopped.and(closed).map(|()| Value::Null));
                    return;
                }
                if failed {
                    break;
                }
            }
            Some(Work::Cancel { reply, .. }) => {
                let _ = reply.send(Ok(Value::Null));
            }
            Some(Work::Close { user, reply }) => {
                let stopped = acp.close().await;
                let handle = session.clone();
                let closed = write(db.clone(), move |j| j.close(&handle, now(), user)).await;
                let _ = reply.send(stopped.and(closed).map(|()| Value::Null));
                return;
            }
            None => break,
        }
    }
    let _ = acp.close().await;
    if failed {
        let _ = write(db, move |j| {
            j.append(
                &session,
                now(),
                &[SessionState {
                    status: SessionStatus::Dead,
                    harness_session_id: None,
                }],
            )
        })
        .await
        .map(|v| publish(&events, v));
    }
}

struct TurnResult {
    text: String,
    outcome: TextTurnOutcome,
    close: Option<(bool, Reply)>,
}

#[expect(
    clippy::too_many_arguments,
    reason = "One native turn uses the actor's command and event channels"
)]
async fn drive_turn(
    acp: &AcpStdio,
    native_id: &str,
    session: &str,
    turn: &str,
    text: String,
    notifications: &mut broadcast::Receiver<Arc<Value>>,
    commands: &mut mpsc::Receiver<Work>,
    events: &broadcast::Sender<Value>,
) -> TurnResult {
    let mut reply = String::new();
    let request = acp.request(
        "session/prompt",
        json!({"sessionId":native_id,"prompt":[{"type":"text","text":text}]}),
        TURN,
    );
    tokio::pin!(request);
    let mut close = None;
    let mut cancel = false;
    let mut deadline = Box::pin(tokio::time::sleep(TURN));
    let mut chunk = |frame: &Value| -> Result<()> {
        let input = &frame["params"];
        if frame["method"] != "session/update" || input["sessionId"] != native_id {
            return Ok(());
        }
        let update = &input["update"];
        if update["sessionUpdate"] == "agent_message_chunk"
            && update["content"]["type"] == "text"
            && let Some(text) = update["content"]["text"].as_str()
        {
            ensure!(
                reply.len() + text.len() <= MAX_TEXT,
                "Native response exceeded size limit"
            );
            reply.push_str(text);
            let _=events.send(json!({"v":1,"sessionId":session,"ts":now(),"delta":{"type":"text","itemId":format!("reply:{turn}"),"append":text}}));
        }
        Ok(())
    };
    let outcome = loop {
        tokio::select! {
            answer = &mut request => {
                let mut drained = Ok(());
                loop {
                    match notifications.try_recv() {
                        Ok(frame) => if let Err(e)=chunk(&frame) {drained=Err(e);break},
                        Err(broadcast::error::TryRecvError::Lagged(_)) => {
                            drained=Err(anyhow::anyhow!("Native ACP update stream lagged"));break;
                        }
                        Err(_) => break,
                    }
                }
                break match answer.and_then(|v| drained.map(|()|v)) {
                    Ok(v) if v["stopReason"]=="end_turn" || v["stopReason"]=="max_tokens" => TextTurnOutcome::Completed,
                    Ok(v) if v["stopReason"]=="cancelled" => TextTurnOutcome::Interrupted,
                    Ok(_) => TextTurnOutcome::Failed("Native agent did not complete the turn".into()),
                    Err(_) => TextTurnOutcome::Failed("Native ACP turn failed".into()),
                };
            }
            frame=notifications.recv()=>{
                match frame {Ok(v)=>if let Err(e)=chunk(&v){break TextTurnOutcome::Failed(e.to_string());},Err(_)=>break TextTurnOutcome::Failed("Native ACP update stream interrupted".into())}
            }
            work=commands.recv()=>{
                let (send_cancel,response) = match work {
                    Some(Work::Prompt{reply,..})=>{let _=reply.send(Err(anyhow::anyhow!("Native turn is already running")));continue;}
                    Some(Work::Cancel{turn:expected,reply}) if expected==turn=>(!cancel,Some(reply)),
                    Some(Work::Cancel{reply,..})=>{let _=reply.send(Err(anyhow::anyhow!("Turn is not active")));continue;}
                    Some(Work::Close{user,reply}) if close.is_none()=>{close=Some((user,reply));(!cancel,None)}
                    Some(Work::Close{reply,..})=>{let _=reply.send(Err(anyhow::anyhow!("Close already requested")));continue;}
                    None=>break TextTurnOutcome::Interrupted,
                };
                let result=if send_cancel {
                    cancel=true;
                    deadline.as_mut().reset(tokio::time::Instant::now()+Duration::from_secs(5));
                    acp.notify("session/cancel",json!({"sessionId":native_id})).await
                } else {Ok(())};
                let ok=result.is_ok();
                if let Some(response)=response {let _=response.send(result.map(|()|Value::Null));}
                if !ok {break TextTurnOutcome::Failed("Native ACP cancellation failed".into());}
            }
            _=&mut deadline=>break TextTurnOutcome::Failed("Native ACP turn timed out".into()),
        }
    };
    TurnResult {
        text: reply,
        outcome,
        close,
    }
}
