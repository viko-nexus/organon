//! A connection to the daemon (host-service's `terminal/DaemonClient`): requests with their
//! replies, and each session's output, replay and exit for its subscribers. It does not
//! reconnect: after a disconnect the caller makes a new one.

use super::PROTOCOL;
use super::framing::encode;
use super::probe::{FrameReader, SessionInfo};
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;
use tokio::sync::{mpsc, oneshot, watch};

const CONNECT: Duration = Duration::from_secs(5);
const HANDSHAKE: Duration = Duration::from_secs(5);
const OPEN: Duration = Duration::from_secs(15);
const CLOSE: Duration = Duration::from_secs(5);
const LIST: Duration = Duration::from_secs(5);
/// The daemon writes a snapshot, starts its successor and waits for it before it answers.
const PREPARE_UPGRADE: Duration = Duration::from_secs(15);
const REPLAY: Duration = Duration::from_secs(5);

/// The daemon did not answer: a connect that failed or timed out, a request that timed out or
/// lost its connection, a write on a dead socket. The supervisor brings a daemon back, so these
/// are worth a retry; every other error is not.
#[derive(Debug)]
pub struct Unavailable(pub String);

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unavailable {}

fn unavailable(message: impl Into<String>) -> anyhow::Error {
    Unavailable(message.into()).into()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Output(Vec<u8>),
    /// The terminal's modes once the replay ended; only to subscribers that asked for them.
    ReplayComplete(Value),
    Exit {
        code: Option<i64>,
        signal: Option<i64>,
    },
}

#[derive(Clone, Debug, PartialEq)]
enum Replay {
    Pending,
    Ready,
    Failed { message: String, unavailable: bool },
}

struct Subscriber {
    id: u64,
    events: mpsc::UnboundedSender<Event>,
    modes: bool,
}

#[derive(Default)]
struct Session {
    subscribers: Vec<Subscriber>,
    replay: Option<watch::Sender<Replay>>,
}

struct Waiter {
    id: u64,
    wants: Box<dyn Fn(&Value) -> bool + Send>,
    reply: oneshot::Sender<Value>,
}

#[derive(Default)]
struct State {
    connected: bool,
    next: u64,
    waiters: Vec<Waiter>,
    sessions: HashMap<String, Session>,
}

struct Inner {
    out: mpsc::UnboundedSender<Vec<u8>>,
    state: Mutex<State>,
    closed: watch::Sender<bool>,
    writer: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

pub struct DaemonClient {
    inner: Arc<Inner>,
    pub version: String,
    pub protocol: u64,
    pub mode_snapshots: bool,
    pub color_queries: bool,
}

/// A subscription to one session. Dropping it unsubscribes.
pub struct Subscription {
    inner: Weak<Inner>,
    session: String,
    id: u64,
    pub events: mpsc::UnboundedReceiver<Event>,
}

fn fail_replay(session: &Session, message: &str, unavailable: bool) {
    if let Some(replay) = &session.replay {
        replay.send_if_modified(|state| {
            let pending = *state == Replay::Pending;
            if pending {
                *state = Replay::Failed {
                    message: message.to_owned(),
                    unavailable,
                };
            }
            pending
        });
    }
}

impl Inner {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn send(&self, message: &Value, payload: &[u8]) -> Result<()> {
        if !self.lock().connected {
            return Err(unavailable("DaemonClient: socket not connected"));
        }
        self.out
            .send(encode(message, payload))
            .map_err(|_| unavailable("DaemonClient: socket not connected"))
    }

    fn wait_for(
        &self,
        wants: impl Fn(&Value) -> bool + Send + 'static,
    ) -> (u64, oneshot::Receiver<Value>) {
        let (reply, answer) = oneshot::channel();
        let mut state = self.lock();
        state.next += 1;
        let id = state.next;
        state.waiters.push(Waiter {
            id,
            wants: Box::new(wants),
            reply,
        });
        (id, answer)
    }

    fn forget(&self, waiter: u64) {
        self.lock().waiters.retain(|w| w.id != waiter);
    }

    fn dispatch(&self, message: Value, payload: Option<Vec<u8>>) {
        let mut state = self.lock();
        let kind = message["type"].as_str().unwrap_or_default();
        let id = message["id"].as_str().unwrap_or_default();
        if kind == "error"
            && let Some(session) = state.sessions.get(id)
        {
            fail_replay(
                session,
                message["message"].as_str().unwrap_or_default(),
                false,
            );
        }
        if let Some(session) = state.sessions.get(id) {
            match kind {
                "replay-complete" => {
                    if let Some(replay) = &session.replay
                        && *replay.borrow() == Replay::Pending
                    {
                        for sub in session.subscribers.iter().filter(|s| s.modes) {
                            let _ = sub
                                .events
                                .send(Event::ReplayComplete(message["modes"].clone()));
                        }
                        replay.send_replace(Replay::Ready);
                    }
                    return;
                }
                "output" => {
                    if let Some(bytes) = payload {
                        for sub in &session.subscribers {
                            let _ = sub.events.send(Event::Output(bytes.clone()));
                        }
                    }
                    return;
                }
                "exit" => {
                    let exit = Event::Exit {
                        code: message["code"].as_i64(),
                        signal: message["signal"].as_i64(),
                    };
                    for sub in &session.subscribers {
                        let _ = sub.events.send(exit.clone());
                    }
                    return;
                }
                _ => {}
            }
        } else if kind == "replay-complete" {
            return;
        }
        let (answered, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut state.waiters)
            .into_iter()
            .partition(|w| (w.wants)(&message));
        state.waiters = kept;
        for waiter in answered {
            let _ = waiter.reply.send(message.clone());
        }
    }

    /// The connection ended: replays fail, requests fail as unavailable, subscribers see the end.
    fn close(&self, reason: Option<String>) {
        let mut state = self.lock();
        if !state.connected {
            return;
        }
        state.connected = false;
        let message = reason.unwrap_or_else(|| "Disconnected during replay".to_owned());
        for session in state.sessions.values() {
            fail_replay(session, &message, true);
        }
        state.waiters.clear();
        state.sessions.clear();
        drop(state);
        self.closed.send_replace(true);
    }
}

impl DaemonClient {
    /// Connects and says hello. A refused or slow connect is `Unavailable`; a daemon that answers
    /// with an error is not.
    pub async fn connect(socket: &Path) -> Result<Self> {
        let stream = match tokio::time::timeout(CONNECT, UnixStream::connect(socket)).await {
            Ok(Ok(stream)) => stream,
            Ok(Err(error)) => {
                return Err(unavailable(format!(
                    "DaemonClient: connect failed: {error}"
                )));
            }
            Err(_) => {
                return Err(unavailable(format!(
                    "DaemonClient: connect timed out after {}ms",
                    CONNECT.as_millis()
                )));
            }
        };
        let (read, mut write) = stream.into_split();
        let (out, mut queue) = mpsc::unbounded_channel::<Vec<u8>>();
        let (closed, _) = watch::channel(false);
        let inner = Arc::new(Inner {
            out,
            state: Mutex::new(State {
                connected: true,
                ..State::default()
            }),
            closed,
            writer: Mutex::new(None),
        });
        let weak = Arc::downgrade(&inner);
        let writer = tokio::spawn(async move {
            // An empty write is `dispose`'s end mark: every frame has a header.
            while let Some(bytes) = queue.recv().await.filter(|bytes| !bytes.is_empty()) {
                if let Err(error) = write.write_all(&bytes).await {
                    if let Some(inner) = weak.upgrade() {
                        inner.close(Some(error.to_string()));
                    }
                    return;
                }
            }
            let _ = write.shutdown().await;
        });
        *inner
            .writer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(writer);
        let weak = Arc::downgrade(&inner);
        tokio::spawn(async move {
            let mut frames = FrameReader::new(read);
            while let Some(frame) = frames.next().await {
                let Some(inner) = weak.upgrade() else { return };
                inner.dispatch(frame.message, frame.payload);
            }
            if let Some(inner) = weak.upgrade() {
                inner.close(None);
                // Its write half goes too, so the daemon sees the connection end.
                let writer = inner
                    .writer
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take();
                if let Some(writer) = writer {
                    writer.abort();
                }
            }
        });
        let (waiter, ack) = inner.wait_for(|m| m["type"] == "hello-ack" || m["type"] == "error");
        let hello = inner.send(&json!({"type":"hello","protocols":[PROTOCOL]}), &[]);
        let ack = match (hello, tokio::time::timeout(HANDSHAKE, ack).await) {
            (Err(error), _) => Err(error),
            (_, Ok(Ok(ack))) => Ok(ack),
            (_, Ok(Err(_))) => Err(unavailable("daemon disconnected")),
            (_, Err(_)) => Err(unavailable(format!(
                "daemon: timed out after {}ms",
                HANDSHAKE.as_millis()
            ))),
        };
        inner.forget(waiter);
        let ack = match ack {
            Ok(ack) if ack["type"] == "hello-ack" => ack,
            failed => {
                inner.close(Some("handshake failed".into()));
                return Err(match failed {
                    Ok(error) => anyhow!(
                        "daemon handshake failed: {}",
                        error["message"].as_str().unwrap_or_default()
                    ),
                    Err(error) => error,
                });
            }
        };
        Ok(Self {
            inner,
            version: ack["daemonVersion"].as_str().unwrap_or_default().to_owned(),
            protocol: ack["protocol"].as_u64().unwrap_or(PROTOCOL),
            mode_snapshots: ack["supportsModeSnapshots"] == true,
            color_queries: ack["supportsColorQueries"] == true,
        })
    }

    pub fn is_connected(&self) -> bool {
        self.inner.lock().connected
    }

    /// Resolves once the connection has ended.
    pub async fn disconnected(&self) {
        let mut closed = self.inner.closed.subscribe();
        let _ = closed.wait_for(|closed| *closed).await;
    }

    async fn request(
        &self,
        message: Value,
        wants: impl Fn(&Value) -> bool + Send + 'static,
        timeout: Duration,
        what: String,
    ) -> Result<Value> {
        let (waiter, reply) = self.inner.wait_for(wants);
        if let Err(error) = self.inner.send(&message, &[]) {
            self.inner.forget(waiter);
            return Err(error);
        }
        let answer = tokio::time::timeout(timeout, reply).await;
        self.inner.forget(waiter);
        match answer {
            Ok(Ok(reply)) => Ok(reply),
            Ok(Err(_)) => Err(unavailable("daemon disconnected")),
            Err(_) => Err(unavailable(format!(
                "daemon {what}: timed out after {}ms",
                timeout.as_millis()
            ))),
        }
    }

    async fn session_request(
        &self,
        id: &str,
        message: Value,
        ok: &'static str,
        timeout: Duration,
    ) -> Result<Value> {
        let kind = message["type"].as_str().unwrap_or_default().to_owned();
        let owned = id.to_owned();
        let reply = self
            .request(
                message,
                move |m| m["id"] == owned.as_str() && (m["type"] == "error" || m["type"] == ok),
                timeout,
                format!("{kind} {id}"),
            )
            .await?;
        if reply["type"] == "error" {
            bail!(
                "{kind} {id}: {}",
                reply["message"].as_str().unwrap_or_default()
            );
        }
        Ok(reply)
    }

    /// `meta`: `{shell, argv, cwd?, env?, cols, rows, colors?}`. Returns the shell's pid.
    pub async fn open(&self, id: &str, meta: Value) -> Result<i64> {
        let reply = self
            .session_request(
                id,
                json!({"type":"open","id":id,"meta":meta}),
                "open-ok",
                OPEN,
            )
            .await?;
        Ok(reply["pid"].as_i64().unwrap_or_default())
    }

    pub async fn close(&self, id: &str, signal: &str) -> Result<()> {
        self.session_request(
            id,
            json!({"type":"close","id":id,"signal":signal}),
            "closed",
            CLOSE,
        )
        .await
        .map(|_| ())
    }

    /// An error without a session id answers the latest request that names none.
    async fn plain_request(
        &self,
        kind: &'static str,
        expect: &'static str,
        timeout: Duration,
    ) -> Result<Value> {
        let reply = self
            .request(
                json!({"type":kind}),
                move |m| {
                    m["type"] == expect
                        || (m["type"] == "error" && m.get("id").is_none_or(Value::is_null))
                },
                timeout,
                kind.to_owned(),
            )
            .await?;
        if reply["type"] == "error" {
            bail!("{kind}: {}", reply["message"].as_str().unwrap_or_default());
        }
        Ok(reply)
    }

    pub async fn list(&self) -> Result<Vec<SessionInfo>> {
        let reply = self.plain_request("list", "list-reply", LIST).await?;
        Ok(serde_json::from_value(reply["sessions"].clone())?)
    }

    /// Asks the daemon to hand its sessions to a successor. `{ok, successorPid}` or `{ok, reason}`.
    pub async fn prepare_upgrade(&self) -> Result<Value> {
        let reply = self
            .plain_request("prepare-upgrade", "upgrade-prepared", PREPARE_UPGRADE)
            .await?;
        Ok(reply["result"].clone())
    }

    pub fn input(&self, id: &str, bytes: &[u8]) -> Result<()> {
        self.inner.send(&json!({"type":"input","id":id}), bytes)
    }

    pub fn resize(&self, id: &str, cols: u32, rows: u32) -> Result<()> {
        self.inner.send(
            &json!({"type":"resize","id":id,"cols":cols,"rows":rows}),
            &[],
        )
    }

    /// Sent only to a daemon that answers color queries itself.
    pub fn set_colors(&self, id: &str, colors: &Value, reset_overrides: bool) -> Result<()> {
        if !self.color_queries {
            return Ok(());
        }
        self.inner.send(
            &json!({"type":"colors","id":id,"colors":colors,"resetOverrides":reset_overrides}),
            &[],
        )
    }

    /// Only the first subscriber of a session gets the daemon's replay; a later one joins the live
    /// stream. With `modes`, it also gets the terminal's modes when a replay ends.
    pub fn subscribe(&self, id: &str, replay: bool, modes: bool) -> Result<Subscription> {
        let (events, receiver) = mpsc::unbounded_channel();
        let mut state = self.inner.lock();
        state.next += 1;
        let sub = state.next;
        let first = !state.sessions.contains_key(id);
        let session = state.sessions.entry(id.to_owned()).or_default();
        session.subscribers.push(Subscriber {
            id: sub,
            events,
            modes,
        });
        if !first && replay {
            eprintln!(
                "[daemon-client] subscribe({id}): ring replay unavailable on a repeat subscribe; joining live stream only"
            );
        }
        let ready = session
            .replay
            .as_ref()
            .is_some_and(|r| *r.borrow() == Replay::Ready);
        if first || (self.mode_snapshots && modes && ready) {
            if self.mode_snapshots {
                let (tx, _) = watch::channel(Replay::Pending);
                let timer = tx.subscribe();
                session.replay = Some(tx);
                let weak = Arc::downgrade(&self.inner);
                let owned = id.to_owned();
                tokio::spawn(async move {
                    let mut timer = timer;
                    let ended =
                        tokio::time::timeout(REPLAY, timer.wait_for(|r| *r != Replay::Pending))
                            .await;
                    if ended.is_err()
                        && let Some(inner) = weak.upgrade()
                        && let Some(session) = inner.lock().sessions.get(&owned)
                    {
                        fail_replay(session, &format!("Replay timed out for {owned}"), true);
                    }
                });
            }
            let mut message = json!({"type":"subscribe","id":id,"replay":first && replay});
            if self.mode_snapshots {
                message["modeSnapshot"] = true.into();
            }
            drop(state);
            if let Err(error) = self.inner.send(&message, &[]) {
                let mut state = self.inner.lock();
                if let Some(session) = state.sessions.remove(id) {
                    fail_replay(&session, &error.to_string(), true);
                }
                return Err(error);
            }
        }
        Ok(Subscription {
            inner: Arc::downgrade(&self.inner),
            session: id.to_owned(),
            id: sub,
            events: receiver,
        })
    }

    /// Resolves when the session's replay ended; at once when none is under way.
    pub async fn wait_for_replay(&self, id: &str) -> Result<()> {
        let Some(mut replay) = self
            .inner
            .lock()
            .sessions
            .get(id)
            .and_then(|s| s.replay.as_ref().map(watch::Sender::subscribe))
        else {
            return Ok(());
        };
        let state = replay
            .wait_for(|r| *r != Replay::Pending)
            .await
            .map(|r| r.clone())
            .unwrap_or(Replay::Failed {
                message: "Disconnected during replay".into(),
                unavailable: true,
            });
        match state {
            Replay::Failed {
                message,
                unavailable: true,
            } => Err(unavailable(message)),
            Replay::Failed { message, .. } => Err(anyhow!(message)),
            _ => Ok(()),
        }
    }

    /// Ends the connection; the daemon keeps its sessions.
    pub async fn dispose(&self) {
        self.inner.close(Some("Disposed during replay".into()));
        let _ = self.inner.out.send(Vec::new());
        let writer = self
            .inner
            .writer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(mut writer) = writer
            && tokio::time::timeout(Duration::from_millis(200), &mut writer)
                .await
                .is_err()
        {
            writer.abort();
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let Some(inner) = self.inner.upgrade() else {
            return;
        };
        let mut state = inner.lock();
        let Some(session) = state.sessions.get_mut(&self.session) else {
            return;
        };
        session.subscribers.retain(|s| s.id != self.id);
        if !session.subscribers.is_empty() {
            return;
        }
        if let Some(session) = state.sessions.remove(&self.session) {
            fail_replay(
                &session,
                &format!("Unsubscribed during replay for {}", self.session),
                true,
            );
        }
        drop(state);
        let _ = inner.send(&json!({"type":"unsubscribe","id":self.session}), &[]);
    }
}
