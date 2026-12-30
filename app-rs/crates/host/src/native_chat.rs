//! Isolated native ACP acceptance path. The normal desktop router does not enable it.
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use rusqlite::OptionalExtension as _;
use serde_json::{Value, json};
use tokio::{
    process::Command,
    sync::{Mutex, broadcast, mpsc, oneshot},
};

use crate::{
    acp_stdio::{AcpCaller, AcpStdio, RpcError, asks_a_person, undecided},
    chat_db::ChatSessionRow,
    chat_journal::{
        ChatJournal, CreateReceipt, QueuedPrompt, Session, SessionState, SessionStatus,
        TextTurnOutcome, TurnEnding,
    },
    checkpoints::Checkpoints,
    procedures::{
        agent_configs,
        agent_profiles::{self, Rules},
        agent_skills,
        provider_keys::KEY_ENV,
    },
    turn_failure::TurnError,
};

mod background;
mod branch;
mod gateway;
mod import;
mod moves;
mod pools;
mod start_option;
mod stopped;

use background::Background;
pub(crate) use moves::{Leaving, at_limit, newest};
use moves::{Mover, Why};
use pools::Accounts;
pub(crate) use pools::Pool;
use start_option::start_option_id;
pub(crate) use stopped::{CutOff, offered, reopening};

pub(crate) struct NativeChat {
    db: PathBuf,
    agents: Vec<NativeAgent>,
    /// Agents whose new chats Node runs, but whose Rust chats still open here.
    resume_only: Vec<NativeAgent>,
    gemini_api_key: Option<std::ffi::OsString>,
    app_home: Option<String>,
    attachments: Option<String>,
    /// Where a chat's status is reported for the sidebar and notifications.
    bridge: Option<crate::bridge::Bridge>,
    /// What the sidebar shows in each terminal. `None` without a host-service to tell.
    terminals: Option<crate::chat_report::Terminals>,
    /// Held while a memory review runs, of any chat.
    reviewing: Arc<crate::memory::review::Slots>,
    creates: Mutex<()>,
    /// `ORGANON_NEXT_PARALLEL_START=1`: `creates` is held only to take a slot, not while the agent
    /// starts.
    pub(crate) parallel_start: bool,
    /// The chats that hold a slot of the cap while their agent starts, by command.
    starting: Arc<std::sync::Mutex<HashSet<String>>>,
    /// Numbers each slot, so that two starts of one command hold two places.
    slots: std::sync::atomic::AtomicU64,
    /// With `parallel_start`: one create per command at a time, so that a retry sent meanwhile
    /// waits for the first one's receipt instead of finding it pending.
    commands: std::sync::Mutex<HashMap<String, std::sync::Weak<Mutex<()>>>>,
    /// `ORGANON_NEXT_CHAT_EVICT=1`: a start at the cap stops the chat that rested longest.
    pub(crate) evict: bool,
    /// `ORGANON_NEXT_FORK_IMPORT_EVICT=1`: with `evict`, forks and imports stop one too.
    pub(crate) fork_import_evict: bool,
    /// `ORGANON_NEXT_NO_NODE_FALLBACK=1`: nothing goes to Node; what would is refused (D-128).
    pub(crate) no_node_fallback: bool,
    /// `ORGANON_NEXT_NODE_CHATLESS=1`: Node runs no chats, so it is not asked to let go of one,
    /// and its rows are closed and purged here (7-r4).
    pub(crate) node_chatless: bool,
    /// The chats a start is stopping for its room, which no other start may pick.
    stopping: std::sync::Mutex<HashSet<String>>,
    /// One chat is resumed at a time, so two windows cannot start two agents on one session.
    resumes: Mutex<()>,
    sessions: Mutex<HashMap<String, Live>>,
    /// The chats that went on after a restart cut them off. Held meanwhile, so a second answer
    /// does not send them on again.
    continued: Arc<Mutex<HashSet<String>>>,
    /// Running chats no pane shows, and since when.
    unwatched: Mutex<HashMap<String, i64>>,
    /// Chats that leave their provider, for `move_chats`.
    moves: mpsc::UnboundedSender<Leaving>,
    /// The logins chats run on, and the pools that share them.
    accounts: Arc<Accounts>,
}

#[derive(Clone)]
struct Live {
    commands: mpsc::Sender<Work>,
    events: broadcast::Sender<Value>,
    /// The pane's terminal, which the desktop finds a running chat by.
    terminal: Option<String>,
    agent: AcpCaller,
    native_id: String,
    forks: Option<Forks>,
}

/// How to copy a running agent's conversation (`session/fork`), when the agent can.
#[derive(Clone)]
struct Forks {
    cwd: PathBuf,
    /// The agent can also cut the copy at a message.
    at_message: bool,
}

pub(crate) type Reply = oneshot::Sender<Result<Value>>;

/// A change to the prompt queue, as Node's live session offers it.
pub(crate) enum QueueOp {
    Remove(String),
    Update(String, Vec<Value>),
    /// Runs this prompt next, stopping the running turn for it.
    Steer(String),
    Resume,
}

/// Prompts sent while a turn runs, in order, as Node's live session queues them, and the
/// prompt command IDs already taken.
#[derive(Default)]
struct Prompts {
    queue: std::collections::VecDeque<QueuedPrompt>,
    paused: bool,
    accepted: HashMap<String, Value>,
    /// The provider refused the last turn for the account's usage, as `usageLimit` in the state.
    limit: Option<Value>,
    /// `sessionUsage`, kept between turns: an agent does not report it in each one.
    context: serde_json::Map<String, Value>,
    /// The agent states a spent quota in its reply (`usage_limit::quota_notice`).
    quota_notices: bool,
    /// The agent takes a message into its running turn (`_session/steering`).
    steers: bool,
    /// The host looks for another provider, so nothing runs until it has one or gives up.
    moving: bool,
    /// Providers that already failed the message being worked on.
    tried: Vec<String>,
    /// The provider this chat left, which it goes back to (`moves::Home`).
    home: Option<Value>,
}

/// A prompt handed to the running turn and not yet taken by the agent.
struct Steer {
    prompt: QueuedPrompt,
    /// Picked from the queue, so it goes ahead of what waits.
    selected: bool,
}

/// Node keeps no limit; this bounds what one chat holds in memory.
const MAX_QUEUED: usize = 64;

impl Prompts {
    /// Work that waits on the agent: a queued prompt (paused or not), a usage limit or a move to
    /// another provider. A chat with any of it does not rest.
    fn waiting(&self) -> bool {
        !self.queue.is_empty() || self.limit.is_some() || self.moving
    }

    async fn enqueue(
        &mut self,
        db: &std::path::Path,
        session: &Arc<Session>,
        events: &broadcast::Sender<Value>,
        command: String,
        prompt: QueuedPrompt,
    ) -> Result<Value> {
        if let Some(result) = self.accepted.get(&command) {
            return Ok(result.clone());
        }
        self.check_room(0)?;
        Self::rewrite(db, session, events, prompt.clone(), true).await?;
        let result = json!({"itemId":prompt.item,"queued":true});
        self.accepted.insert(command, result.clone());
        self.queue.push_back(prompt);
        Ok(result)
    }

    fn check_room(&self, steering: usize) -> Result<()> {
        ensure!(
            self.accepted.len() < 2048,
            "Native command acceptance limit reached"
        );
        ensure!(
            self.queue.len() + steering < MAX_QUEUED,
            "Too many queued prompts"
        );
        Ok(())
    }

    /// Node's `fallBack`: a message the running turn did not take waits again. One picked from the
    /// queue goes first; another goes before every prompt sent after it.
    async fn fall_back(
        &mut self,
        steer: Steer,
        ahead: &mut HashSet<String>,
        db: &Path,
        session: &Arc<Session>,
        events: &broadcast::Sender<Value>,
    ) {
        let Steer { prompt, selected } = steer;
        let after = self.queue.iter().rposition(|q| ahead.contains(&q.item));
        let at = after.filter(|_| !selected).map_or(0, |at| at + 1);
        ahead.insert(prompt.item.clone());
        // It runs from the queue below even when this write fails.
        let _ = Self::rewrite(db, session, events, prompt.clone(), true).await;
        self.queue.insert(at, prompt);
    }

    async fn rewrite(
        db: &std::path::Path,
        session: &Arc<Session>,
        events: &broadcast::Sender<Value>,
        prompt: QueuedPrompt,
        queued: bool,
    ) -> Result<()> {
        let handle = session.clone();
        publish(
            events,
            write(db.to_path_buf(), move |j| {
                j.write_queued(&handle, now(), &prompt, queued)
            })
            .await?,
        );
        Ok(())
    }

    /// `limitReached`: what waits stays until someone chooses to go on. Returns the state's fields.
    fn limited(&mut self, limit: Value) -> serde_json::Map<String, Value> {
        let pausing = !self.queue.is_empty() && !self.paused;
        self.paused |= pausing;
        let mut state = json!({"queuePaused":self.paused,"usageLimit":limit});
        if pausing {
            state["queuePausedByLimit"] = json!(true);
            state["queuePausedByShutdown"] = json!(false);
        }
        self.limit = Some(limit);
        state.as_object().cloned().unwrap_or_default()
    }

    /// `resumeQueue`: both a pause and a limit end.
    async fn go_on(
        &mut self,
        db: &Path,
        session: &Arc<Session>,
        events: &broadcast::Sender<Value>,
    ) -> Result<()> {
        if !self.paused && self.limit.is_none() {
            return Ok(());
        }
        let patch = json!({"queuePaused":false,"usageLimit":null});
        record_patch(db, session, events, patch, None).await?;
        self.paused = false;
        self.limit = None;
        Ok(())
    }

    /// `respondToUsageLimit`. `true` when the chat goes on now.
    async fn answer_limit(
        &mut self,
        action: &str,
        db: &Path,
        session: &Arc<Session>,
        events: &broadcast::Sender<Value>,
    ) -> Result<bool> {
        let Some(mut limit) = self.limit.clone() else {
            return Ok(false);
        };
        match action {
            "resume" => {
                self.go_on(db, session, events).await?;
                return Ok(true);
            }
            "dismiss" => limit = Value::Null,
            "resume_at_reset" => {
                let Some(reset) = limit["resetsAtMs"].as_i64() else {
                    return Ok(false);
                };
                limit["resumeAtReset"] = json!(true);
                limit["resumesAtMs"] = json!(reset + crate::usage_limit::GRACE_MS);
            }
            "cancel_resume_at_reset" => {
                limit["resumeAtReset"] = json!(false);
                if let Some(fields) = limit.as_object_mut() {
                    fields.remove("resumesAtMs");
                }
            }
            _ => bail!("Unknown usage limit action"),
        }
        let patch = json!({"usageLimit":limit});
        record_patch(db, session, events, patch, None).await?;
        self.limit = Some(limit).filter(|limit| !limit.is_null());
        Ok(false)
    }

    /// When a resume promised for the reset is due.
    fn resumes_at(&self) -> Option<i64> {
        self.limit.as_ref()?["resumesAtMs"].as_i64()
    }

    async fn set_paused(
        &mut self,
        paused: bool,
        db: &std::path::Path,
        session: &Arc<Session>,
        events: &broadcast::Sender<Value>,
    ) -> Result<()> {
        if self.paused == paused {
            return Ok(());
        }
        self.paused = paused;
        let patch = if paused {
            json!({"queuePaused":true,"queuePausedByLimit":false,"queuePausedByShutdown":false})
        } else {
            json!({"queuePaused":false})
        };
        record_patch(db, session, events, patch, None).await
    }

    async fn apply(
        &mut self,
        op: QueueOp,
        db: &std::path::Path,
        session: &Arc<Session>,
        events: &broadcast::Sender<Value>,
    ) -> Result<Value> {
        let index = |queue: &std::collections::VecDeque<QueuedPrompt>, id: &str| {
            queue
                .iter()
                .position(|p| p.item == id)
                .with_context(|| format!("prompt {id} is not queued"))
        };
        match op {
            QueueOp::Remove(id) => {
                let at = index(&self.queue, &id)?;
                if let Some(removed) = self.queue.remove(at) {
                    Self::rewrite(db, session, events, removed, false).await?;
                }
                if self.queue.is_empty() {
                    self.set_paused(false, db, session, events).await?;
                }
            }
            QueueOp::Update(id, content) => {
                let at = index(&self.queue, &id)?;
                let prompt = &mut self.queue[at];
                prompt.content = content;
                Self::rewrite(db, session, events, prompt.clone(), true).await?;
            }
            QueueOp::Steer(id) => {
                let at = index(&self.queue, &id)?;
                if let Some(steered) = self.queue.remove(at) {
                    self.queue.push_front(steered);
                }
                self.set_paused(false, db, session, events).await?;
            }
            QueueOp::Resume => self.go_on(db, session, events).await?,
        }
        Ok(Value::Null)
    }

    /// Prompts that will never run, as Node's `discardPending`, when the chat stops.
    async fn discard_all(
        &mut self,
        db: &std::path::Path,
        session: &Arc<Session>,
        events: &broadcast::Sender<Value>,
    ) {
        for prompt in std::mem::take(&mut self.queue) {
            let _ = Self::rewrite(db, session, events, prompt, false).await;
        }
    }
}

pub(crate) enum Work {
    Prompt {
        command: String,
        prompt: QueuedPrompt,
        /// The running turn this message is meant for (`steer.expectedTurnId`).
        steer: Option<String>,
        reply: Reply,
    },
    Cancel {
        turn: String,
        /// `pauseQueue`: the queued prompts wait instead of running next.
        pause: bool,
        reply: Reply,
    },
    Queue {
        op: QueueOp,
        reply: Reply,
    },
    Approval {
        id: String,
        decision: Value,
        reply: Reply,
    },
    /// `respondToUsageLimit`.
    Limit {
        action: String,
        reply: Reply,
    },
    Close {
        user: bool,
        reply: Reply,
    },
    /// This host is stopping.
    HostStop {
        reply: Reply,
    },
    /// No pane shows the chat. Answered with whether it rests: nothing runs and nothing waits.
    /// `stop`: its agent then ends, and the chat stays open without one.
    Rest {
        stop: bool,
        reply: oneshot::Sender<bool>,
    },
    /// `setConfigOption` names an option; `setMode` names none and sets the mode.
    Config {
        option: Option<String>,
        value: String,
        reply: Reply,
    },
    /// What a review that started with `turn` did, for the chat to show.
    Notice {
        turn: String,
        item: Value,
    },
    /// The next provider is ready. Answered with what waits here; the chat then holds still until
    /// `moved` says where it went on, or is dropped and the chat stays.
    HandOver {
        reply: oneshot::Sender<Vec<QueuedPrompt>>,
        moved: oneshot::Receiver<Value>,
    },
    /// No other provider took the chat. `retry`: when to try the way back again.
    Stay {
        retry: Option<i64>,
    },
}

const START: Duration = Duration::from_secs(15);
const TRANSLATED_START: Duration = Duration::from_secs(60);
/// Short, since Node tries again and the saved chats can wait in the same request.
const LIST: Duration = Duration::from_secs(10);
/// A turn fails after this long with no word from the agent. A turn that keeps streaming runs on,
/// and a wait for a person's approval does not count.
const IDLE: Duration = Duration::from_secs(120);
/// The prompt request itself is bounded only by the idle timer.
const PROMPT: Duration = Duration::from_secs(24 * 60 * 60);
/// Opening a conversation replays all of it, so it gets Node's whole startup time.
const LOAD: Duration = Duration::from_secs(120);
/// How long a stopped turn may still run.
const CANCELLED: Duration = Duration::from_secs(5);
/// How long the chats get to settle when the host stops.
const HOST_STOP: Duration = Duration::from_secs(3);
/// A stopped agent that says nothing for this long has nothing more to say.
const QUIET: Duration = Duration::from_millis(500);
const STOP_TASK: &str = "_session/async_task/stop";
const MAX_TEXT: usize = 1024 * 1024;
/// An ACP agent this router may start, and how: Node's `ACP_HARNESSES` entry for its harness.
#[derive(Clone, Debug)]
pub struct NativeAgent {
    pub harness: String,
    /// Whether its new chats on a gateway (`ChatEnv::gateway`) start here too.
    pub gateways: bool,
    /// The agent's CLI: a bare name is looked up as Node does, a path runs as is.
    pub command: PathBuf,
    pub args: Vec<String>,
    /// For an agent whose CLI does not speak ACP itself.
    pub translator: Option<Translator>,
}

/// An npm package that speaks ACP for a CLI: `node entry`, with the CLI's path in its env.
#[derive(Clone, Debug)]
pub struct Translator {
    pub node: PathBuf,
    pub entry: PathBuf,
}

impl NativeAgent {
    /// The agent of `preset` (`agy`, `opencode`, `claude`, `codex`). `translators` is the
    /// Node to run them with and the `node_modules` they are in.
    pub fn for_preset(preset: &str, translators: Option<(&Path, &Path)>) -> Option<Self> {
        let (harness, args, package) = match preset {
            "agy" => ("agy-acp", vec!["acp".to_owned()], None),
            "opencode" => ("opencode-acp", vec!["acp".to_owned()], None),
            "claude" => (
                "claude-acp",
                vec![],
                Some("@agentclientprotocol/claude-agent-acp"),
            ),
            "codex" => ("codex-acp", vec![], Some("@agentclientprotocol/codex-acp")),
            _ => return None,
        };
        let translator = match (package, translators) {
            (None, _) => None,
            (Some(package), Some((node, modules))) => Some(Translator {
                node: node.to_owned(),
                entry: modules.join(package).join("dist/index.js"),
            }),
            (Some(_), None) => return None,
        };
        Some(Self {
            harness: harness.into(),
            gateways: false,
            command: preset.into(),
            args,
            translator,
        })
    }
}

/// How an agent takes the owner's memory and instructions when a chat starts.
#[derive(Clone, Copy, PartialEq)]
enum Briefing {
    /// `agyMemoryMeta`: memory in `_meta.antigravity.systemPrompt.append`.
    Antigravity,
    /// `claudeInstructionsMeta`: instructions and memory in `_meta.systemPrompt.append`.
    Claude,
    /// `codexMemoryEnv`: memory in `CODEX_CONFIG`.
    Codex,
    None,
}

/// How an agent's rules (`agent_profiles.rs`) bind its chats on a provider.
#[derive(Clone, Copy)]
enum RulesBy {
    /// Its own permission rules, which hold in every mode (checked 2026-12-16, CLI 2.1.326).
    Claude,
    /// It takes no rules, so the chat starts in this mode, which asks the owner.
    Asking(&'static str),
    /// It has no mode that asks: an agent with rules does not run on it.
    None,
}

/// What differs between the native agents, as Node's harness entries and launch read them.
struct Profile {
    /// The preset whose CLI and version floor it runs (`providers.rs`, `ACP_HARNESSES`).
    preset: &'static str,
    /// `fullAccessModeId` or `startModeId`: the mode a chat that asks for none starts in.
    start_mode: Option<&'static str>,
    /// What signs the agent in again (`agentLogin.ts`) and the folder that login is kept in,
    /// given with an `auth` failure.
    login: Option<(&'static str, Option<&'static str>)>,
    context: Briefing,
    rules: RulesBy,
    /// `executableEnv`: where the translator reads the CLI's path.
    executable_env: Option<&'static str>,
    /// `adapterEnv`: variables the translator itself reads.
    adapter_env: &'static [(&'static str, &'static str)],
    /// `forkAtMessage`.
    fork_at_message: bool,
}

/// The agent a chat's harness runs.
pub(crate) fn preset(harness: &str) -> Option<&'static str> {
    Some(profile(harness)?.preset)
}

fn profile(harness: &str) -> Option<Profile> {
    let native = Profile {
        preset: "",
        start_mode: None,
        login: None,
        context: Briefing::None,
        rules: RulesBy::None,
        executable_env: None,
        adapter_env: &[],
        fork_at_message: false,
    };
    Some(match harness {
        "agy-acp" => Profile {
            preset: "agy",
            start_mode: Some(START_MODE),
            login: Some(("agy", None)),
            context: Briefing::Antigravity,
            rules: RulesBy::Asking("default"),
            ..native
        },
        "opencode-acp" => Profile {
            preset: "opencode",
            login: Some(("opencode auth login", None)),
            ..native
        },
        "claude-acp" => Profile {
            preset: "claude",
            start_mode: Some("bypassPermissions"),
            login: Some(("claude auth login", Some("CLAUDE_CONFIG_DIR"))),
            context: Briefing::Claude,
            rules: RulesBy::Claude,
            executable_env: Some("CLAUDE_CODE_EXECUTABLE"),
            adapter_env: &[("CLAUDE_AGENT_ACP_PROTOCOL", "v1")],
            fork_at_message: true,
        },
        "codex-acp" => Profile {
            preset: "codex",
            start_mode: Some("agent-full-access"),
            login: Some(("codex login", Some("CODEX_HOME"))),
            context: Briefing::Codex,
            rules: RulesBy::Asking("read-only"),
            executable_env: Some("CODEX_PATH"),
            fork_at_message: true,
            ..native
        },
        _ => return None,
    })
}

/// `session/new`, with the instructions, memory, rules and skills where the agent reads them.
fn session_new(
    cwd: &Path,
    context: Briefing,
    text: &str,
    rules: Option<&Rules>,
    plugin: Option<&Path>,
) -> Value {
    let mut params = json!({"cwd":cwd,"mcpServers":[]});
    match context {
        Briefing::Antigravity if !text.is_empty() => {
            params["_meta"] = json!({"antigravity":{"systemPrompt":{"append":text}}});
        }
        Briefing::Claude if !text.is_empty() => {
            params["_meta"] = json!({"systemPrompt":{"append":text}});
        }
        _ => {}
    }
    if let (Briefing::Claude, Some(rules)) = (context, rules) {
        params["_meta"]["claudeCode"]["options"]["settings"] =
            json!({"permissions":rules.claude_permissions()});
    }
    if let (Briefing::Claude, Some(plugin)) = (context, plugin) {
        params["_meta"]["claudeCode"]["options"]["plugins"] =
            json!([{"type":"local","path":plugin}]);
    }
    params
}

/// `getClaudeInstructions`: the owner's text, or the default when none was saved.
pub(crate) fn claude_instructions(host: &rusqlite::Connection) -> Result<String> {
    let saved: Option<String> = host
        .query_row(
            "select claude_instructions from host_settings where id = 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .context("Claude instructions could not be read")?
        .flatten();
    Ok(crate::js::trim(
        saved
            .as_deref()
            .unwrap_or(crate::procedures::settings::DEFAULT_CLAUDE_INSTRUCTIONS),
    )
    .to_owned())
}

/// Opens a stored conversation. The agent replays it as notifications first; the journal already
/// has it, so only options the answer leaves out are kept from them, unless `replay` takes them.
async fn load_session(
    acp: &AcpStdio,
    native_id: &str,
    params: Value,
    updates: &mut broadcast::Receiver<Arc<Value>>,
    mut replay: Option<&mut Vec<Arc<Value>>>,
) -> Result<Value> {
    let request = acp.request("session/load", params, LOAD);
    tokio::pin!(request);
    let mut options = None;
    let mut keep = |frame: &Value| {
        let params = &frame["params"];
        if frame["method"] == "session/update"
            && params["sessionId"] == native_id
            && params["update"]["sessionUpdate"] == "config_option_update"
        {
            options = Some(params["update"]["configOptions"].clone());
        }
    };
    let answer = loop {
        tokio::select! {
            biased;
            frame = updates.recv() => match frame {
                Ok(frame) => {
                    keep(&frame);
                    if let Some(replay) = &mut replay {
                        replay.push(frame);
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    ensure!(replay.is_none(), "The agent replayed its history too fast");
                }
                Err(broadcast::error::RecvError::Closed) => break request.await,
            },
            answer = &mut request => break answer,
        }
    }?;
    // The last frames can arrive together with the answer.
    while replay.is_some()
        && let Ok(frame) = updates.try_recv()
    {
        keep(&frame);
        if let Some(replay) = &mut replay {
            replay.push(frame);
        }
    }
    // Some agents answer `null` once the history is replayed.
    let mut result = if answer.is_object() {
        answer
    } else {
        json!({})
    };
    if result.get("configOptions").is_none()
        && let Some(options) = options
    {
        result["configOptions"] = options;
    }
    Ok(result)
}

/// Node's `sessionMissing`.
fn session_lost(error: &anyhow::Error) -> bool {
    error.downcast_ref::<RpcError>().is_some_and(|rpc| {
        crate::turn_failure::classify(&rpc.detail, false, rpc.code) == "session_lost"
    })
}

/// What this client serves, in Node's protocol-1 shape (`clientCapabilitiesFor`) without what the
/// Rust chat cannot answer yet: boolean config options (only `select` options are read). Files and
/// terminals stay with the agent, as in Node. `_meta` is `AIR_CLIENT_META`: agents report
/// sub-agents and background tasks only to a client that asks for them.
fn client_capabilities() -> Value {
    json!({
        "fs": {"readTextFile": false, "writeTextFile": false},
        "terminal": false,
        "elicitation": {"form": {}},
        "plan": {},
        "session": {"notices": {}, "compaction": {}},
        "_meta": {"jetbrains": {"air": {
            "version": 1,
            "capabilities": ["asyncTasks", "nativeSubagentSessions", "backgroundSubagents"],
        }}},
    })
}
pub(crate) const MAX_SESSIONS: usize = 8;
pub(crate) const ROOM_FULL: &str = "Too many chats are open. Close one and try again.";

/// [`ROOM_FULL`] as an error a caller can tell apart from others.
#[derive(Debug)]
pub(crate) struct RoomFull;

impl std::fmt::Display for RoomFull {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(ROOM_FULL)
    }
}

impl std::error::Error for RoomFull {}

/// A create that started no chat and, with `no_node_fallback`, has nowhere else to go: the pane
/// shows it as a failed launch, with Start new.
#[derive(Debug)]
pub(crate) struct NotStarted(pub(crate) String);

impl std::fmt::Display for NotStarted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NotStarted {}

/// What a resume answers that no chat of this host can open, with nowhere else to go.
pub(crate) const CANNOT_OPEN_HERE: &str = "This conversation cannot be opened here";

/// A start's place under the cap, and on its login, until the chat is live or the start fails.
struct Slot {
    command: String,
    starting: Arc<std::sync::Mutex<HashSet<String>>>,
    accounts: Arc<Accounts>,
}

impl Slot {
    /// The chat is live: it counts among the sessions from now on, so its place under the cap
    /// goes. The login stays held until the slot is dropped.
    fn live(&self) {
        lock_starting(&self.starting).remove(&self.command);
    }

    /// Who sits on the login meanwhile: not a session ID, which a start does not have yet.
    fn holder(&self) -> String {
        format!("starting:{}", self.command)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        lock_starting(&self.starting).remove(&self.command);
        self.accounts.leaves(&self.holder());
    }
}

fn lock_starting(
    starting: &std::sync::Mutex<HashSet<String>>,
) -> std::sync::MutexGuard<'_, HashSet<String>> {
    starting.lock().unwrap_or_else(|held| held.into_inner())
}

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

/// Whether a key of the login shell's environment reaches a chat agent. host-service strips its
/// own runtime keys and auth secrets (`stripTerminalRuntimeEnv`) and ambient Anthropic keys
/// (`withoutAmbientKeys`); this host also keeps ambient Gemini and Google keys away, since a
/// Gemini key reaches Antigravity only when one is configured for the launch.
fn inherited(key: &str) -> bool {
    const DROPPED: &[&str] = &[
        "BROWSER_BRIDGE_SECRET",
        "AUTH_TOKEN",
        "ORGANON_AUTH_CONFIG_PATH",
        "ORGANON_API_URL",
        "DESKTOP_VITE_PORT",
        "HOST_CLIENT_ID",
        "HOST_NAME",
        "KEEP_ALIVE_AFTER_PARENT",
        "ORGANIZATION_ID",
        "OAUTH_REFRESH_TOKEN",
        "NODE_ENV",
        "NODE_OPTIONS",
        "NODE_PATH",
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "GEMINI_API_KEY",
        "GOOGLE_API_KEY",
        "TEST_AGY_GEMINI_API_KEY",
        "TERM_PROGRAM",
        "TERM_PROGRAM_VERSION",
        "PWD",
    ];
    const PREFIXES: &[&str] = &[
        "npm_",
        "ELECTRON_",
        "VITE_",
        "NEXT_PUBLIC_",
        "TURBO_",
        "HOST_",
    ];
    !DROPPED.contains(&key)
        && !PREFIXES.iter().any(|prefix| key.starts_with(prefix))
        && (!key.starts_with("ORGANON_") || key == "ORGANON_HOME_DIR")
}

/// What an agent gets of the login shell's environment.
pub(crate) fn agent_env(base: crate::git_env::Env) -> crate::git_env::Env {
    let mut env: crate::git_env::Env = base.into_iter().filter(|(key, _)| inherited(key)).collect();
    // A GUI app's children cannot reach the Keychain for TLS, so Go tools need the file bundle.
    if cfg!(target_os = "macos")
        && !env.contains_key("SSL_CERT_FILE")
        && std::path::Path::new("/etc/ssl/cert.pem").is_file()
    {
        env.insert("SSL_CERT_FILE".into(), "/etc/ssl/cert.pem".into());
    }
    env
}

/// The workspace a chat runs in, as its launch environment names it.
struct LaunchPaths<'a> {
    workspace: &'a str,
    cwd: &'a std::path::Path,
    /// The project's repository, empty for a plain folder.
    root: &'a str,
    /// `resolveAppHomeDir()`, whose `bin` leads `PATH`.
    app_home: Option<&'a str>,
    /// The terminal the desktop opened the chat in.
    terminal: Option<&'a str>,
    /// The agent the chat runs as, for `organon skills library`.
    agent_profile: Option<&'a str>,
    /// This host's `ORGANIZATION_ID` and `NODE_ENV`, as host-service reads its own.
    organization: Option<&'a str>,
    node_env: Option<&'a str>,
    /// `resolveDefaultAccountTerminalEnv`.
    accounts: crate::git_env::Env,
}

/// `buildChatAgentEnv` for a chat that has no terminal yet: the login shell's environment, the
/// terminal settings and workspace paths a terminal gets (`buildV2TerminalEnv`), the agent
/// config's env on top except `PWD` and Organon's own variables, and `~/.organon/bin` first on `PATH`, since
/// a spawned agent never runs the shell bootstrap.
// shortcut: no zsh ZDOTDIR bootstrap; add it if an agent's shell commands need Organon's zsh setup.
fn set_launch_env(
    cmd: &mut Command,
    base: crate::git_env::Env,
    paths: &LaunchPaths<'_>,
    overlay: crate::git_env::Env,
) -> crate::git_env::Env {
    let mut env = agent_env(base);
    let utf8 = |key: &str| {
        env.get(key)
            .filter(|value| value.to_ascii_lowercase().replace('-', "").contains("utf8"))
            .cloned()
    };
    let lang = utf8("LC_ALL")
        .or_else(|| utf8("LANG"))
        .unwrap_or_else(|| "en_US.UTF-8".into());
    let cwd = paths.cwd.display().to_string();
    let run_mode = if paths.node_env == Some("development") {
        "development"
    } else {
        "production"
    };
    for (key, value) in [
        ("TERM", "xterm-256color"),
        ("COLORTERM", "truecolor"),
        ("COLORFGBG", "15;0"),
        ("TERM_THEME", "dark"),
        ("LANG", &lang),
        ("PWD", &cwd),
        ("ORGANON_TERMINAL_ID", paths.terminal.unwrap_or_default()),
        (
            "ORGANON_AGENT_PROFILE_ID",
            paths.agent_profile.unwrap_or_default(),
        ),
        ("ORGANON_WORKSPACE_ID", paths.workspace),
        ("ORGANON_WORKSPACE_PATH", &cwd),
        ("ORGANON_ROOT_PATH", paths.root),
        ("ORGANON_ENV", run_mode),
    ] {
        env.insert(key.into(), value.into());
    }
    if let Some(organization) = paths.organization.filter(|id| !id.is_empty()) {
        env.insert("ORGANON_ORGANIZATION_ID".into(), organization.into());
    }
    env.extend(paths.accounts.clone());
    env.extend(
        overlay
            .into_iter()
            // The claude wrapper reads the provider's Keychain item from the one it keeps.
            .filter(|(key, _)| key != "PWD" && (!key.starts_with("ORGANON_") || key == KEY_ENV)),
    );
    if let Some(home) = paths.app_home {
        env.insert("ORGANON_HOME_DIR".into(), home.into());
        let bin = crate::node_path::join(&[home, "bin"]);
        let rest = env.get("PATH").cloned().unwrap_or_default();
        let path = std::iter::once(bin.as_str())
            .chain(
                rest.split(':')
                    .filter(|entry| !entry.is_empty() && *entry != bin),
            )
            .collect::<Vec<_>>()
            .join(":");
        env.insert("PATH".into(), path);
    }
    cmd.env_clear().envs(&env);
    env
}

/// What a create asks of a new chat besides its workspace: the desktop's create fields.
#[derive(Clone, Default)]
pub(crate) struct Start {
    pub(crate) harness: String,
    /// The registered workspace the chat runs in; one this host does not know goes to Node.
    pub(crate) workspace: String,
    pub(crate) agent_config_id: Option<String>,
    /// `agentConfigId: null`: the default account, with no configuration from the resumed chat.
    pub(crate) default_config: bool,
    pub(crate) agent_profile_id: Option<String>,
    pub(crate) terminal_id: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<String>,
    /// Carried over from the chat this one goes on from; a create names none.
    pub(crate) fast: Option<String>,
    pub(crate) mode: Option<String>,
    /// `rememberSelections`: later chats on this agent start on these picks.
    pub(crate) remember: bool,
    pub(crate) resume: Option<Resume>,
    /// This chat's own login: a profile folder, or empty for the system login. Without one it runs
    /// on the default login.
    pub(crate) account: Option<String>,
    /// The person put the chat on its login, so its pool leaves it there.
    pub(crate) pinned: bool,
    /// Carried over as `Prompts` keeps them.
    pub(crate) home: Option<Value>,
    pub(crate) tried: Vec<String>,
    /// The agent's replay is this chat's only history, so the launch keeps it.
    pub(crate) keep_replay: bool,
}

/// A create's `resume`: the agent session to open again, and the stopped chat it takes over.
#[derive(Clone)]
pub(crate) struct Resume {
    native_id: String,
    replaces: Option<String>,
    /// A person picked the login, which is now the default: the chat drops its own and its way back.
    default_account: bool,
}

impl Resume {
    fn parse(input: &Value) -> Option<Self> {
        let known = input.as_object()?.keys().all(|key| {
            matches!(
                key.as_str(),
                "harnessSessionId" | "replacesSessionId" | "defaultAccount"
            )
        });
        let replaces = match input.get("replacesSessionId") {
            None => None,
            Some(_) => Some(string(input, "replacesSessionId").ok()?.to_owned()),
        };
        known.then_some(())?;
        Some(Self {
            native_id: string(input, "harnessSessionId").ok()?.to_owned(),
            replaces,
            default_account: match input.get("defaultAccount") {
                None => false,
                Some(value) => value.as_bool()?,
            },
        })
    }
}

impl Start {
    /// The create fields this path handles. Any other field, or a malformed value, leaves the
    /// create to Node.
    pub(crate) fn parse(input: &Value) -> Option<Self> {
        let fields = input.as_object()?;
        let text = |key: &str| match fields.get(key) {
            None => Some(None),
            Some(value) => value
                .as_str()
                .filter(|v| !v.is_empty() && v.len() <= 256)
                .map(|v| Some(v.to_owned())),
        };
        let known = fields.keys().all(|key| {
            matches!(
                key.as_str(),
                "commandId"
                    | "workspaceId"
                    | "harness"
                    | "agentConfigId"
                    | "agentProfileId"
                    | "terminalId"
                    | "modelId"
                    | "effortId"
                    | "modeId"
                    | "rememberSelections"
                    | "resume"
            )
        });
        let profile = text("agentProfileId")?;
        let profile_shape = profile.as_deref().is_none_or(|id| {
            id.len() <= 64
                && id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        });
        let remember = fields
            .get("rememberSelections")
            .is_none_or(Value::is_boolean);
        (known && profile_shape && remember).then_some(())?;
        let default_config = fields.get("agentConfigId") == Some(&Value::Null);
        Some(Self {
            harness: text("harness")??,
            workspace: text("workspaceId")??,
            agent_config_id: if default_config {
                None
            } else {
                text("agentConfigId")?
            },
            default_config,
            agent_profile_id: profile,
            terminal_id: text("terminalId")?,
            model: text("modelId")?,
            effort: text("effortId")?,
            fast: None,
            mode: text("modeId")?,
            remember: fields.get("rememberSelections") == Some(&Value::Bool(true)),
            resume: match fields.get("resume") {
                None => None,
                Some(resume) => Some(Resume::parse(resume)?),
            },
            account: None,
            pinned: false,
            home: None,
            tried: Vec::new(),
            keep_replay: false,
        })
    }

    /// The picks to remember, as Node's `rememberTaken`: a mode only when a chat may start in it.
    pub(crate) fn remembered_picks(&self) -> Vec<(&'static str, &str)> {
        [
            ("model", &self.model),
            ("thought_level", &self.effort),
            ("mode", &self.mode),
        ]
        .into_iter()
        .filter(|_| self.remember)
        .filter_map(|(category, value)| Some((category, value.as_deref()?)))
        .filter(|(category, value)| {
            *category != "mode" || !matches!(*value, AGENT_DEFAULT_MODE | "plan")
        })
        .collect()
    }
}

/// An agent that is up, and what its launch settled before any conversation.
struct Connected<'a> {
    acp: AcpStdio,
    startup_updates: broadcast::Receiver<Arc<Value>>,
    init: Value,
    agent: &'a NativeAgent,
    profile: Profile,
    cwd: PathBuf,
    text: String,
    rules: Option<Rules>,
    /// The agent's skills, as a Claude Code plugin.
    plugin: Option<PathBuf>,
    /// The mode rules are kept in, for an agent that asks before each tool.
    asking: Option<&'static str>,
    on_gateway: bool,
    silent: bool,
    scope: String,
    login: Option<String>,
    account: Option<(&'static str, String, bool)>,
    key: String,
    own_login: bool,
    api_key: bool,
}

/// What a launch settled besides the process: where its picks are remembered, and the mode,
/// model and options the chat starts with, for its first session event.
pub(crate) struct Launched {
    /// The start's place under the cap, let go in the same look that makes the chat live.
    slot: Option<Slot>,
    /// The agent whose login this is, its profile folder, and whether a key is used instead.
    account: Option<(&'static str, String, bool)>,
    terminal: Option<String>,
    /// The agent's notifications since it started: its commands can arrive before the chat runs.
    updates: broadcast::Receiver<Arc<Value>>,
    /// What signs this agent in again, on the account it runs on.
    login: Option<String>,
    /// The agent had no conversation left to open, so it started an empty one.
    pub(crate) lost: bool,
    /// What the agent replayed, for a chat that has no history of its own.
    replay: Vec<Arc<Value>>,
    pub(crate) sending: Sending,
    steers: bool,
    forks: Option<Forks>,
    /// The provider and login it runs on, as the backup orders name it (`claude:<folder>`), or a
    /// custom provider's configuration.
    key: String,
    /// Another login of the provider can take it: none is fixed by its configuration.
    own_login: bool,
    pinned: bool,
    home: Option<Value>,
    tried: Vec<String>,
    pub(crate) harness: String,
    /// Which of the model, effort and fast picks the agent took: only those are remembered.
    pub(crate) taken: Vec<&'static str>,
    /// It runs on 9Router, which gave no model list.
    silent: bool,
    pub(crate) selection_scope: String,
    pub(crate) session: Value,
}

impl NativeChat {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        db: PathBuf,
        agents: Vec<NativeAgent>,
        resume_only: Vec<NativeAgent>,
        gemini_api_key: Option<std::ffi::OsString>,
        app_home: Option<String>,
        attachments: Option<String>,
        bridge: Option<crate::bridge::Bridge>,
        quota: Option<crate::procedures::Ctx>,
    ) -> (Self, mpsc::UnboundedReceiver<Leaving>) {
        let (moves, leaving) = mpsc::unbounded_channel();
        let accounts = Accounts::new(bridge.clone(), quota, app_home.as_deref());
        let native = Self {
            db,
            agents,
            resume_only,
            gemini_api_key,
            app_home,
            attachments,
            terminals: bridge.clone().map(crate::chat_report::Terminals::new),
            bridge,
            reviewing: Arc::default(),
            creates: Mutex::default(),
            parallel_start: false,
            starting: Arc::default(),
            slots: Default::default(),
            commands: Default::default(),
            evict: false,
            fork_import_evict: false,
            no_node_fallback: false,
            node_chatless: false,
            stopping: std::sync::Mutex::default(),
            resumes: Mutex::default(),
            sessions: Mutex::default(),
            continued: Arc::default(),
            unwatched: Mutex::default(),
            moves,
            accounts,
        };
        (native, leaving)
    }

    /// The workspace a Rust chat runs in, for a call that names one.
    pub(crate) async fn workspace_of(&self, id: &str) -> Option<String> {
        let id = id.to_owned();
        write(self.db.clone(), move |journal| journal.scope(&id))
            .await
            .ok()
            .flatten()
    }

    /// Node's `closeScope` for the chats this host runs: each live chat in `workspace` stops as
    /// the host closes it, not the user, as the original's workspace delete does. The first
    /// failure is the answer; the other chats are still closed.
    pub(crate) async fn close_workspace(self: &Arc<Self>, workspace: &str) -> Result<()> {
        let mut failed = None;
        for id in self.live_ids().await {
            if self.workspace_of(&id).await.as_deref() != Some(workspace) {
                continue;
            }
            let close = json!({ "sessionId": id });
            if let Err(error) = self.command(&id, "closeSession", &close).await {
                failed.get_or_insert(error);
            }
        }
        failed.map_or(Ok(()), Err)
    }

    /// Whether new Claude chats on a gateway start here.
    fn takes_gateways(&self) -> bool {
        self.agents.iter().any(|agent| agent.gateways)
    }

    /// Whether a new chat is on a gateway this host does not take yet. A configuration that cannot
    /// be read is the launch's to refuse.
    async fn leaves_to_node(&self, start: &Start) -> bool {
        if self.no_node_fallback {
            return false;
        }
        let (Some(config), Some(agent), false) = (
            start.agent_config_id.clone(),
            profile(&start.harness),
            self.takes_gateways(),
        ) else {
            return false;
        };
        let db = self.db.clone();
        tokio::task::spawn_blocking(move || {
            let host = crate::db::open_read_only(&db).ok()?;
            agent_configs::chat_env(&host, &config, agent.preset)
                .ok()?
                .gateway
        })
        .await
        .is_ok_and(|gateway| gateway.is_some())
    }

    /// Whether this router starts chats for `harness`, or opens its Rust chats again.
    pub(crate) fn serves(&self, harness: &Value, resuming: bool) -> bool {
        harness.as_str().is_some_and(|harness| {
            profile(harness).is_some()
                && (self.agents.iter().any(|a| a.harness == harness)
                    || resuming && self.resume_only.iter().any(|a| a.harness == harness))
        })
    }

    /// Ends every chat as Node's `disposeAll` does when the host stops: what the agent said so far
    /// is kept, a running turn is marked stopped by the host, and queued prompts stay queued. The
    /// desktop kills a host that takes longer than 5 s.
    pub(crate) async fn stop_all(&self) {
        let chats: Vec<_> = {
            let sessions = self.sessions.lock().await;
            sessions
                .values()
                .map(|live| live.commands.clone())
                .collect()
        };
        let stops = chats.into_iter().map(|commands| async move {
            let (reply, done) = oneshot::channel();
            if commands.send(Work::HostStop { reply }).await.is_ok()
                && let Ok(Err(error)) = done.await
            {
                eprintln!("[native-chat] could not settle a chat as the host stops: {error:#}");
            }
        });
        let all = futures_util::future::join_all(stops);
        if tokio::time::timeout(HOST_STOP, all).await.is_err() {
            eprintln!("[native-chat] some chats did not stop in time; the next start settles them");
        }
    }

    pub(crate) async fn reserve_node_creates(&self, command_ids: Vec<String>) -> Result<()> {
        // Not behind `creates`: one transaction settles the receipts, and a Rust agent may take a
        // minute to start while a chat bound for Node waits.
        write(self.db.clone(), move |journal| {
            journal.reserve_node_creates(&command_ids, now())
        })
        .await
    }

    pub(crate) async fn keep_node_create(
        &self,
        command_id: String,
        session: Session,
    ) -> Result<()> {
        write(self.db.clone(), move |journal| {
            journal.keep_node_create(&command_id, &session)
        })
        .await
    }

    pub(crate) async fn node_create_answers(
        &self,
        command_ids: Vec<String>,
    ) -> Result<Vec<Option<Session>>> {
        write(self.db.clone(), move |journal| {
            journal.node_create_answers(&command_ids)
        })
        .await
    }

    pub(crate) async fn create(
        self: Arc<Self>,
        command_id: String,
        start: Start,
    ) -> Result<Option<Value>> {
        // A disconnected HTTP caller must not abandon ownership after SQLite commits.
        tokio::spawn(async move { self.create_once(command_id, start).await }).await?
    }

    /// `create` for a caller without a pane: with the terminal the chat is in, which a retried
    /// create, or a chat that already ran, has from before. `fast` is a create's checked Fast mode
    /// pick, behind the live launch flag. `None` leaves it to Node.
    pub(crate) async fn create_for_host(
        self: Arc<Self>,
        input: &Value,
        fast: Option<String>,
    ) -> Result<Option<Value>> {
        let start = Start::parse(input)
            .filter(|start| self.serves(&input["harness"], start.resume.is_some()));
        let (Some(mut start), Ok(id)) = (start, command_id(input)) else {
            return Ok(None);
        };
        start.fast = fast;
        let Some(mut chat) = self.clone().create(id.to_owned(), start).await? else {
            return Ok(None);
        };
        let terminal = self
            .live_terminals()
            .await
            .into_iter()
            .find(|(id, _)| chat["sessionId"] == id.as_str())
            .and_then(|(_, terminal)| terminal);
        chat["terminalId"] = json!(terminal);
        Ok(Some(chat))
    }

    async fn create_once(&self, command_id: String, mut start: Start) -> Result<Option<Value>> {
        let one = self.parallel_start.then(|| self.command_lock(&command_id));
        let _one = match &one {
            Some(one) => Some(one.lock().await),
            None => None,
        };
        let mut serial = Some(self.creates.lock().await);
        let lookup = command_id.clone();
        match write(self.db.clone(), move |journal| {
            journal.claim_create(&lookup, now())
        })
        .await?
        {
            CreateReceipt::Node => return Ok(None),
            CreateReceipt::Rust(session) => {
                return Ok(Some(json!({"sessionId":session.id,"epoch":session.epoch})));
            }
            CreateReceipt::Claimed => {}
        }
        if start.resume.is_some() {
            // Opening a long conversation takes a while; the receipt already guards this create.
            serial.take();
            return match self.resume_once(&command_id, start).await {
                Ok(Some(chat)) => Ok(Some(chat)),
                Ok(None) if self.no_node_fallback => {
                    write(self.db.clone(), move |journal| {
                        journal.drop_create(&command_id)
                    })
                    .await?;
                    Err(NotStarted(CANNOT_OPEN_HERE.into()).into())
                }
                // Not a Rust chat's agent session, so it is Node's to resume.
                Ok(None) => {
                    write(self.db.clone(), move |journal| {
                        journal.send_create_to_node(&command_id)
                    })
                    .await?;
                    Ok(None)
                }
                Err(error) => {
                    write(self.db.clone(), move |journal| {
                        journal.drop_create(&command_id)
                    })
                    .await?;
                    Err(error)
                }
            };
        }
        let room = match self.room_for(&command_id).await {
            // Node has no cap, and goes when host-service retires (D-119).
            Err(full) if self.evict => {
                write(self.db.clone(), move |journal| {
                    journal.drop_create(&command_id)
                })
                .await?;
                return Err(full);
            }
            room => room,
        };
        let launched = match room {
            Ok(_) if self.leaves_to_node(&start).await => Err(anyhow!("Node runs this gateway")),
            Ok(slot) => {
                let holder = slot.as_ref().map(Slot::holder);
                start.account = self.pool_login(&start, holder.as_deref()).await;
                if self.parallel_start {
                    // The slot holds the room and the login; the agent starts beside others.
                    serial.take();
                }
                let launched = self.launch(&start, false).await;
                launched.map(|launched| (launched, slot))
            }
            Err(full) => Err(full),
        };
        // The slot is let go once the chat is live, or as the start fails.
        let ((acp, agent_id, mut launched), slot) = match launched {
            Ok(launched) => launched,
            Err(error) if self.no_node_fallback => {
                eprintln!("[native-chat] {} create failed: {error:#}", start.harness);
                write(self.db.clone(), move |journal| {
                    journal.drop_create(&command_id)
                })
                .await?;
                return Err(if error.is::<RoomFull>() {
                    error
                } else {
                    NotStarted(format!("{error:#}")).into()
                });
            }
            Err(error) => {
                eprintln!(
                    "[native-chat] {} create goes to Node: {error:#}",
                    start.harness
                );
                write(self.db.clone(), move |journal| {
                    journal.send_create_to_node(&command_id)
                })
                .await?;
                return Ok(None);
            }
        };
        launched.slot = slot;
        let live_in = start.workspace.clone();
        let id = agent_id.clone();
        let (session, launched) = write(self.db.clone(), move |journal| {
            journal
                .create_ready(&command_id, now(), id, start, &launched, Vec::new())
                .map(|session| (session, launched))
        })
        .await?;
        Ok(Some(
            self.go_live(
                session,
                acp,
                agent_id,
                live_in,
                launched,
                Prompts::default(),
            )
            .await,
        ))
    }

    /// The login its provider's pool gives a new chat, unless its configuration names one.
    async fn pool_login(&self, start: &Start, holder: Option<&str>) -> Option<String> {
        let preset = preset(&start.harness)?;
        if !self.accounts.pools(preset) {
            return None;
        }
        if let Some(config) = start.agent_config_id.clone() {
            let db = self.db.clone();
            let config = tokio::task::spawn_blocking(move || {
                let host = crate::db::open_read_only(&db).ok()?;
                agent_configs::chat_env(&host, &config, preset).ok()
            });
            let config = config.await.ok()??;
            let names_one = [
                "CLAUDE_CONFIG_DIR",
                "CODEX_HOME",
                "ANTHROPIC_API_KEY",
                "ANTHROPIC_AUTH_TOKEN",
                "OPENAI_API_KEY",
            ];
            if config.gateway.is_some() || names_one.iter().any(|k| config.env.contains_key(*k)) {
                return None;
            }
        }
        self.accounts.for_new_chat(preset, holder).await
    }

    /// `accountPools.get`.
    pub(crate) async fn pools(&self) -> Value {
        let runs = |provider: &str| self.serves(&json!(format!("{provider}-acp")), false);
        self.accounts.shown(runs).await
    }

    pub(crate) async fn set_pool(&self, provider: String, pool: Pool) -> Result<Value> {
        let accounts = self.accounts.clone();
        tokio::task::spawn_blocking(move || accounts.save(&provider, &pool)).await??;
        Ok(self.pools().await)
    }

    fn reviewer(&self, bridge: crate::bridge::Bridge) -> crate::memory::review::Reviewer {
        let slots = self.reviewing.clone();
        crate::memory::review::Reviewer::new(self.db.clone(), self.app_home.clone(), bridge, slots)
            .with_quota(self.accounts.quota().cloned())
    }

    /// The owner's yes to a skill that a review offered in the notice `item`. Returns the notice's
    /// `skill` as it is now.
    pub(crate) async fn save_skill(&self, id: &str, item: &str) -> Result<Value> {
        let bridge = self.bridge.clone().context("Organon is not ready yet")?;
        let (turn, item) = self.reviewer(bridge).save_offered(id, item).await?;
        let skill = item["skill"].clone();
        let live = self.sessions.lock().await.get(id).cloned();
        let told = match live {
            Some(live) => {
                let (turn, item) = (turn.clone(), item.clone());
                let notice = Work::Notice { turn, item };
                live.commands.send(notice).await.is_ok()
            }
            None => false,
        };
        if !told {
            let id = id.to_owned();
            let noted = write(self.db.clone(), move |j| {
                let session = j.session(&id)?.context("Native session not found")?;
                j.note_review(&session, &turn, now(), &item)
            });
            if let Err(error) = noted.await {
                eprintln!("[review] the notice of a saved skill could not be written: {error:#}");
            }
        }
        Ok(skill)
    }

    async fn go_live(
        &self,
        session: Session,
        acp: AcpStdio,
        agent_id: String,
        workspace: String,
        launched: Launched,
        mut prompts: Prompts,
    ) -> Value {
        prompts.quota_notices = launched.harness == "agy-acp";
        prompts.steers = launched.steers;
        prompts.home = launched.home;
        prompts.tried = launched.tried;
        let result = json!({"sessionId":session.id,"epoch":session.epoch});
        let (send, recv) = mpsc::channel(16);
        let commands = send.downgrade();
        let mover = Mover {
            moves: self.moves.clone(),
            commands: commands.clone(),
            session: session.id.clone(),
            key: launched.key,
            own_login: launched.own_login,
            pinned: launched.pinned,
            accounts: self.accounts.clone(),
        };
        self.accounts.sits(&session.id, &mover.key);
        let (accounts, sitting) = (self.accounts.clone(), session.id.clone());
        let (events, seen) = broadcast::channel(128);
        let checkpoints = Checkpoints::new(
            self.db.clone(),
            self.bridge.clone(),
            session.id.clone(),
            workspace.clone(),
        );
        let report = self
            .bridge
            .clone()
            .zip(self.terminals.clone())
            .map(|(bridge, terminals)| crate::chat_report::Report {
                reviewer: self.reviewer(bridge),
                terminals,
                // `agentIdForHarness`: an agent is known by its CLI.
                status: crate::chat_report::Status::new(
                    &session.id,
                    preset(&launched.harness).unwrap_or_default(),
                    &agent_id,
                    acp.pid(),
                ),
                session: session.id.clone(),
                workspace,
                terminal: launched.terminal.clone(),
                queued: prompts.queue.iter().map(|p| p.item.clone()).collect(),
                commands,
            });
        let login = launched
            .account
            .as_ref()
            .map(|(agent, profile, key)| json!({"agent":agent,"profile":profile,"apiKey":key}));
        let mut sessions = self.sessions.lock().await;
        // `room` counts the sessions and the slots under this lock, so the chat is never
        // counted twice, which made a start at the cap stop one resting chat too many.
        if let Some(slot) = &launched.slot {
            slot.live();
        }
        sessions.insert(
            session.id.clone(),
            Live {
                commands: send,
                events: events.clone(),
                terminal: launched.terminal,
                agent: acp.caller(),
                native_id: agent_id.clone(),
                forks: launched.forks,
            },
        );
        drop(sessions);
        let (ended, end) = oneshot::channel();
        let chat = run(
            self.db.clone(),
            session,
            acp,
            agent_id,
            recv,
            events,
            launched.selection_scope,
            launched.login,
            launched.updates,
            launched.sending,
            prompts,
            checkpoints,
            mover,
        );
        tokio::spawn(async move {
            chat.await;
            accounts.leaves(&sitting);
            let _ = ended.send(());
        });
        if let Some(report) = report {
            let (told, heard) = oneshot::channel();
            tokio::spawn(report.follow(json!(login), seen, end, told));
            // host-service finds the chat by this report, so a caller's next call must not beat it.
            let _ = tokio::time::timeout(Duration::from_secs(1), heard).await;
        }
        result
    }

    /// Node's chats on the agent session `start` opens, when this host takes them over: its agent's
    /// new chats run here, and Node lets go of them. Empty leaves the chat to Node.
    async fn stopped_in_node(&self, start: &Start) -> Result<Vec<ChatSessionRow>> {
        let Some(resume) = &start.resume else {
            return Ok(Vec::new());
        };
        if !self.serves(&json!(start.harness), false) {
            return Ok(Vec::new());
        }
        let (scope, harness, native_id) = (
            start.workspace.clone(),
            start.harness.clone(),
            resume.native_id.clone(),
        );
        let rows = write(self.db.clone(), move |journal| {
            journal.any_on_agent_session(&scope, &harness, &native_id)
        })
        .await?;
        Ok(if !rows.is_empty() && self.node_lets_go(start).await {
            rows
        } else {
            Vec::new()
        })
    }

    /// Whether Node runs no agent on the agent session `start` opens and holds no prompts for it.
    /// Only Node knows: a chat it is starting has no agent session on its row yet. No answer is a no.
    async fn node_lets_go(&self, start: &Start) -> bool {
        if self.node_chatless {
            return true;
        }
        let (Some(bridge), Some(resume)) = (&self.bridge, &start.resume) else {
            return false;
        };
        let chat = json!({
            "scopeId":start.workspace,"harness":start.harness,
            "harnessSessionId":resume.native_id,"terminalId":start.terminal_id
        });
        bridge
            .call("/front-door/chat-release", &chat, Duration::from_secs(2))
            .await
            .is_ok_and(|answer| answer["released"] == true)
    }

    /// Opens a stopped chat's agent session again, as Node's `createSession` with `resume`: a Rust
    /// chat's, or one Node made before this host took its agent. `None` leaves it to Node. A
    /// Rust chat's failure is the caller's to show: Node must never drive its agent session.
    async fn resume_once(&self, command_id: &str, mut start: Start) -> Result<Option<Value>> {
        let Some(resume) = &start.resume else {
            return Ok(None);
        };
        let held = async || {
            let (scope, harness, native_id) = (
                start.workspace.clone(),
                start.harness.clone(),
                resume.native_id.clone(),
            );
            write(self.db.clone(), move |journal| {
                journal.on_agent_session(&scope, &harness, &native_id)
            })
            .await
        };
        let replaced = resume.replaces.as_deref();
        // Ahead of the lock: Node's chats must not wait for a Rust chat that opens.
        let ours = !held().await?.is_empty();
        if !ours {
            ensure!(
                !replaced.is_some_and(crate::chat_journal::rust_owned),
                "This chat is not bound to that agent session"
            );
            if self.stopped_in_node(&start).await?.is_empty() {
                return self.import(command_id, start).await;
            }
        }
        let _serial = self.resumes.lock().await;
        let mut rows = held().await?;
        if rows.is_empty() && !ours {
            rows = self.stopped_in_node(&start).await?;
            if rows.is_empty() {
                return Ok(None);
            }
        }
        let first = rows
            .first()
            .context("This chat was deleted while it opened")?;
        let from_node = !crate::chat_journal::rust_owned(&first.session_id);
        let live = self.live_ids().await;
        if let Some(running) = rows
            .iter()
            .find(|row| row.status != "dead" && !row.is_closed() && live.contains(&row.session_id))
        {
            ensure!(
                start.agent_config_id.is_none() || start.agent_config_id == running.agent_config_id,
                "This conversation is running under another agent. Close it before opening it here."
            );
            let answer = json!({"sessionId":running.session_id,"epoch":running.epoch});
            let session = Session {
                id: running.session_id.clone(),
                epoch: running.epoch.clone(),
            };
            let command_id = command_id.to_owned();
            write(self.db.clone(), move |journal| {
                journal.answer_create(&command_id, &session)
            })
            .await?;
            return Ok(Some(answer));
        }
        // One closed by a resume its pane does not know of went on in another, which comes first.
        let source = rows
            .iter()
            .find(|row| Some(row.session_id.as_str()) == replaced)
            .filter(|row| !row.is_closed() || row.agent_profile_id != first.agent_profile_id)
            .unwrap_or(first);
        ensure!(
            start.agent_profile_id.is_none()
                || source.agent_profile_id.is_none()
                || start.agent_profile_id == source.agent_profile_id,
            "cannot resume a chat under a different agent profile"
        );
        // A resumed chat stays its agent's, whose rules it is held to, and keeps the configuration
        // it ran under, and its model, effort and mode unless the create names others.
        start.agent_profile_id = start
            .agent_profile_id
            .or_else(|| source.agent_profile_id.clone());
        start.agent_config_id = start.agent_config_id.or_else(|| {
            source
                .agent_config_id
                .clone()
                .filter(|_| !start.default_config)
        });
        let session = Session {
            id: source.session_id.clone(),
            epoch: source.epoch.clone(),
        };
        let (session, state) = write(self.db.clone(), move |journal| {
            // A chat whose turn could not be written as finished has no agent any more. Node's
            // row is left as it is; its copy is settled below.
            if !from_node {
                journal.settle_one(&session.id, now())?;
            }
            let state = journal.session_state(&session)?;
            Ok((session, state))
        })
        .await?;
        let picked = |category: &str| {
            Some(
                select_option(&state, category)?["currentValue"]
                    .as_str()?
                    .to_owned(),
            )
        };
        start.terminal_id = start
            .terminal_id
            .or_else(|| state["terminalId"].as_str().map(str::to_owned));
        start.mode = start
            .mode
            .or_else(|| state["modeId"].as_str().map(str::to_owned));
        start.model = start.model.or_else(|| picked("model"));
        start.effort = start.effort.or_else(|| picked("thought_level"));
        start.pinned = resume.default_account || state["pinned"] == true;
        if !resume.default_account {
            start.account = state["account"].as_str().map(str::to_owned);
            start.home = state.get("home").cloned();
        }
        // Held until the chat is live, as a create's.
        let room = self.room_for(command_id).await;
        let (launched, slot) = match room {
            Ok(_) if from_node && self.leaves_to_node(&start).await => return Ok(None),
            Ok(slot) => (self.launch(&start, true).await, slot),
            Err(full) => (Err(full), None),
        };
        let (acp, agent_id, mut launched) = match launched {
            // Nothing is written yet, so the chat is still Node's, which can open it as before.
            Err(error) if from_node && !self.no_node_fallback => {
                eprintln!("[native-chat] Node keeps a chat of its own: {error:#}");
                return Ok(None);
            }
            launched => launched?,
        };
        launched.slot = slot;
        // Node may still find a lost conversation; here the chat would go on without it. And the
        // agent took a while to open, in which a message may have started Node's. A Node that
        // runs no chats opens none, so here it goes on with a notice, as a Rust chat does.
        let lost_to_node = launched.lost && !self.node_chatless;
        if from_node && (lost_to_node || !self.node_lets_go(&start).await) {
            return Ok(None);
        }
        let (command_id, id) = (command_id.to_owned(), agent_id.clone());
        let config = start.agent_config_id.clone();
        let opened = write(self.db.clone(), move |journal| {
            let (session, queue) = journal.resume_ready(
                &session,
                &command_id,
                now(),
                &id,
                config.as_deref(),
                &launched,
            )?;
            if from_node {
                // Node leaves the background tasks of a stopped chat on it, and what a crash cut
                // off as running. The chat is open either way, so this failing is not its end.
                if let Err(error) = journal.settle_one(&session.id, now()) {
                    eprintln!("[native-chat] a chat taken over was not settled: {error:#}");
                }
            }
            Ok((session, queue, launched))
        })
        .await;
        let (session, queue, launched) = match opened {
            Err(error) if from_node && !self.no_node_fallback => {
                eprintln!("[native-chat] Node keeps a chat of its own: {error:#}");
                return Ok(None);
            }
            opened => opened?,
        };
        let prompts = Prompts {
            paused: !queue.is_empty(),
            queue,
            ..Prompts::default()
        };
        Ok(Some(
            self.go_live(session, acp, agent_id, start.workspace, launched, prompts)
                .await,
        ))
    }

    /// Deletes Rust chats past the owner's retention, as host-service does for its own: a minute
    /// after start, then daily. `chat_retention_days`: none set means 90, 0 keeps them for good.
    pub(crate) async fn purge_daily(self: Arc<Self>) {
        tokio::time::sleep(Duration::from_secs(60)).await;
        loop {
            match self.purge_expired().await {
                Ok(0) => {}
                Ok(purged) => {
                    println!("[chat-v3] deleted {purged} Rust chat(s) past their retention")
                }
                Err(error) => eprintln!("[chat-v3] Rust chat retention purge failed: {error:#}"),
            }
            tokio::time::sleep(Duration::from_secs(24 * 60 * 60)).await;
        }
    }

    async fn purge_expired(&self) -> Result<usize> {
        // A chat being resumed is closed and old until its successor is written.
        let _serial = self.resumes.lock().await;
        let keep = self.live_ids().await;
        let (host, node_rows) = (self.db.clone(), self.node_chatless);
        write(self.db.clone(), move |journal| {
            let days: i64 = crate::db::open_read_only(&host)?
                .query_row(
                    "select chat_retention_days from host_settings where id = 1",
                    [],
                    |row| row.get::<_, Option<i64>>(0),
                )
                .optional()?
                .flatten()
                .unwrap_or(90);
            if days <= 0 {
                return Ok(0);
            }
            journal.purge_inactive(now() - days * 24 * 60 * 60 * 1000, &keep, node_rows)
        })
        .await
    }

    async fn check_room(&self, limit: usize) -> Result<()> {
        let sessions = self.sessions.lock().await;
        self.room(&sessions, limit)
    }

    /// Chats whose agent runs, and those whose agent starts, against `limit`.
    fn room(&self, sessions: &HashMap<String, Live>, limit: usize) -> Result<()> {
        let live = sessions
            .values()
            .filter(|s| !s.commands.is_closed())
            .count();
        let starting = lock_starting(&self.starting).len();
        ensure!(live + starting < limit, RoomFull);
        Ok(())
    }

    /// A place under the cap for a start: a slot with `parallel_start` or `evict`. With `evict`,
    /// each time the cap is reached the agent of an unwatched chat that rested longest stops for
    /// it (D-119).
    async fn room_for(&self, command: &str) -> Result<Option<Slot>> {
        self.room_stopping(command, self.evict, None).await
    }

    /// [`Self::room_for`] for a fork or an import, which stop a chat only with
    /// `fork_import_evict`; a fork spares its source, whose agent makes its copy.
    async fn branch_room(&self, command: &str, source: Option<&str>) -> Result<Option<Slot>> {
        let evict = self.evict && self.fork_import_evict;
        self.room_stopping(command, evict, source).await
    }

    async fn room_stopping(
        &self,
        command: &str,
        evict: bool,
        spare: Option<&str>,
    ) -> Result<Option<Slot>> {
        for _ in 0..MAX_SESSIONS {
            match self.take_room(command, MAX_SESSIONS).await {
                // Another start may take the room it made; then it looks again.
                Err(_) if evict && self.stop_longest_resting(spare).await => {}
                room => return room,
            }
        }
        Err(RoomFull.into())
    }

    /// Stops the agent of the running chat that no pane shows and whose row changed longest ago
    /// (`updated_at`, which every journal append sets) among those that rest: no turn, queue,
    /// limit, move or approval waits (`Work::Rest`). A chat a pane shows is never stopped: its
    /// pane would start it again at once, and that start would stop the next (D-119). The chat
    /// stays open, and its next message starts the agent again. A chat one start is stopping is
    /// not offered to another, nor to the unwatched reaper; nor is `spare`. Whether one stopped.
    async fn stop_longest_resting(&self, spare: Option<&str>) -> bool {
        // The report to host-service listens too, as in `stop_unwatched`.
        let own = usize::from(self.bridge.is_some());
        let running: HashMap<String, Live> = {
            let sessions = self.sessions.lock().await;
            let stopping = lock_starting(&self.stopping);
            sessions
                .iter()
                .filter(|(id, live)| {
                    !live.commands.is_closed()
                        && !stopping.contains(*id)
                        && spare != Some(id.as_str())
                        && live.events.receiver_count() <= own
                })
                .map(|(id, live)| (id.clone(), live.clone()))
                .collect()
        };
        let ids: Vec<String> = running.keys().cloned().collect();
        let aged = write(self.db.clone(), move |journal| {
            let mut aged = Vec::new();
            for id in ids {
                if let Some(session) = journal.session(&id)? {
                    aged.push((journal.row(&session)?.updated_at, id));
                }
            }
            Ok(aged)
        })
        .await;
        let mut aged = aged.unwrap_or_default();
        aged.sort();
        for (_, id) in aged {
            if !lock_starting(&self.stopping).insert(id.clone()) {
                continue;
            }
            let live = &running[&id];
            let (reply, rests) = oneshot::channel();
            // Counted again: a pane may have opened since.
            let asked = live.events.receiver_count() <= own
                && live
                    .commands
                    .try_send(Work::Rest { stop: true, reply })
                    .is_ok();
            let stopped = asked && rests.await.unwrap_or(false);
            lock_starting(&self.stopping).remove(&id);
            if stopped {
                println!("[native-chat] stopped the agent of {id} for a new chat");
                return true;
            }
        }
        false
    }

    /// [`Self::check_room`], and a slot taken in the same look, so that starts side by side never
    /// pass the cap together. The slot goes when it is dropped.
    async fn reserve(&self, command: &str, limit: usize) -> Result<Slot> {
        let sessions = self.sessions.lock().await;
        self.room(&sessions, limit)?;
        let n = self
            .slots
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let key = format!("{command}#{n}");
        lock_starting(&self.starting).insert(key.clone());
        Ok(Slot {
            command: key,
            starting: self.starting.clone(),
            accounts: self.accounts.clone(),
        })
    }

    /// Every start's look at the cap: [`Self::check_room`], or with `parallel_start` or `evict` a
    /// slot it keeps until its chat is live. With `evict` a resume, which does not hold `creates`,
    /// may start while a create stops a chat for its room; only a slot keeps both under the cap.
    async fn take_room(&self, command: &str, limit: usize) -> Result<Option<Slot>> {
        if self.parallel_start || self.evict {
            self.reserve(command, limit).await.map(Some)
        } else {
            self.check_room(limit).await.map(|()| None)
        }
    }

    fn command_lock(&self, command: &str) -> Arc<Mutex<()>> {
        let mut held = self
            .commands
            .lock()
            .unwrap_or_else(|held| held.into_inner());
        held.retain(|_, one| one.strong_count() > 0);
        if let Some(one) = held.get(command).and_then(std::sync::Weak::upgrade) {
            return one;
        }
        let one = Arc::new(Mutex::default());
        held.insert(command.to_owned(), Arc::downgrade(&one));
        one
    }

    /// Starts the agent's process and initializes it, with no conversation open yet.
    async fn connect(&self, start: &Start) -> Result<Connected<'_>> {
        let agent = self
            .agents
            .iter()
            .chain(&self.resume_only)
            .find(|agent| agent.harness == start.harness)
            .context("Native chat does not start this agent")?;
        let profile = profile(&agent.harness).context("Native chat does not start this agent")?;
        // The API-key test path is Antigravity's own.
        let api_key = self
            .gemini_api_key
            .as_ref()
            .filter(|_| agent.harness == "agy-acp");
        let db = self.db.clone();
        let workspace = start.workspace.clone();
        let config_id = start.agent_config_id.clone();
        let app_home = self.app_home.clone();
        let own_login = start.account.clone();
        let agent_profile = start.agent_profile_id.clone();
        let (preset, context) = (profile.preset, profile.context);
        let (cwd, root, config, accounts, text, rules, plugin) = tokio::task::spawn_blocking(move || {
            let host = crate::db::open_read_only(&db)?;
            let path: String = host
                .query_row(
                    "select worktree_path from workspaces where id = ?1",
                    [&workspace],
                    |row| row.get(0),
                )
                .context("Native chat workspace could not be read")?;
            let cwd = PathBuf::from(path);
            ensure!(
                cwd.is_absolute() && cwd.is_dir(),
                "Native chat workspace is not an existing absolute directory"
            );
            // A plain folder has no project, so no root, as for host-service.
            let root: String = host
                .query_row(
                    "select p.repo_path from workspaces w join projects p on p.id = w.project_id where w.id = ?1",
                    [&workspace],
                    |row| row.get(0),
                )
                .optional()
                .context("Native chat project could not be read")?
                .unwrap_or_default();
            let config = config_id
                .as_deref()
                .map(|id| agent_configs::chat_env(&host, id, preset))
                .transpose()?
                .unwrap_or_default();
            // The memory each chat starts with (D-89), read as Node's `memoryPromptFor` reads it:
            // what cannot be read leaves the chat without memory, not without a start.
            let project = host.query_row(
                "select project_id from workspaces where id = ?1",
                [&workspace],
                |row| row.get::<_, Option<String>>(0),
            );
            let mut accounts = match &app_home {
                Some(home) => crate::default_accounts::env(
                    Path::new(home),
                    &host,
                    &crate::default_accounts::Ambient::of_this_host(),
                )?,
                None => crate::git_env::Env::new(),
            };
            if let Some(folder) = &own_login {
                crate::default_accounts::choose(&mut accounts, preset, folder);
            }
            let skills = match (app_home.as_deref(), agent_profile.as_deref()) {
                // A deleted agent's chats lose its skills with its instructions.
                (Some(home), Some(id))
                    if context != Briefing::None && agent_profiles::exists(&host, id)? =>
                {
                    agent_skills::for_chat(Path::new(home), id)
                }
                _ => agent_skills::ChatSkills::default(),
            };
            let memory = match (app_home.filter(|_| context != Briefing::None), project) {
                (None, _) => String::new(),
                (Some(home), Ok(project)) => {
                    crate::memory::prompt_block(Path::new(&home), project.as_deref())
                }
                (Some(home), Err(rusqlite::Error::QueryReturnedNoRows)) => {
                    crate::memory::prompt_block(Path::new(&home), None)
                }
                (Some(_), Err(error)) => {
                    eprintln!("[memory] could not read memory for a new chat: {error}");
                    String::new()
                }
            };
            let own = if context == Briefing::Claude {
                claude_instructions(&host)?
            } else {
                String::new()
            };
            let briefing = agent_profiles::briefing(&host, agent_profile.as_deref())?;
            // Claude loads them itself, from the plugin.
            let listed = match context {
                Briefing::Claude => String::new(),
                _ => skills.instructions(),
            };
            let text = [own, briefing.instructions, listed, memory]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            Ok::<_, anyhow::Error>((
                cwd,
                root,
                config,
                accounts,
                text,
                briefing.rules,
                skills.plugin,
            ))
        })
        .await??;
        let asking = match (&rules, profile.rules) {
            (None, _) | (_, RulesBy::Claude) => None,
            (Some(_), RulesBy::Asking(mode)) => Some(mode),
            (Some(_), RulesBy::None) => bail!(
                "This agent has rules, which {} cannot keep. Run it on Claude, Codex or Antigravity.",
                profile.preset
            ),
        };
        let base = crate::git_env::tool_env().await;
        // A bare name is resolved as Node resolves it, at its version floor; a path runs as is.
        let command = if agent.command.is_absolute() {
            agent.command.clone()
        } else {
            crate::procedures::providers::resolve_agent_cli(
                profile.preset,
                self.app_home.as_deref(),
                &base,
            )
            .await?
        };
        let mut cmd = match &agent.translator {
            Some(translator) => {
                let mut node = Command::new(&translator.node);
                node.arg(&translator.entry);
                node
            }
            None => Command::new(&command),
        };
        cmd.args(&agent.args).current_dir(&cwd);
        let (organization, node_env) = (
            std::env::var("ORGANIZATION_ID").ok(),
            std::env::var("NODE_ENV").ok(),
        );
        let paths = LaunchPaths {
            workspace: &start.workspace,
            cwd: &cwd,
            root: &root,
            app_home: self.app_home.as_deref(),
            terminal: start.terminal_id.as_deref(),
            agent_profile: start.agent_profile_id.as_deref(),
            organization: organization.as_deref(),
            node_env: node_env.as_deref(),
            accounts,
        };
        let on_gateway = config.gateway.is_some();
        // `chatSelectionScope`: an agent config with its own env keeps its own picks.
        let scope = match &start.agent_config_id {
            Some(id) if !config.env.is_empty() => format!("{}@{id}", agent.harness),
            _ => agent.harness.clone(),
        };
        let mut overlay: crate::git_env::Env = config
            .env
            .into_iter()
            .filter_map(|(key, value)| Some((key, value.as_str()?.to_owned())))
            .collect();
        if on_gateway && let Some(models) = gateway::model_config(&overlay).await {
            overlay.insert("CLAUDE_MODEL_CONFIG".into(), models);
        }
        let silent = config.gateway.as_deref() == Some(agent_configs::NINE_ROUTER)
            && !overlay.contains_key("CLAUDE_MODEL_CONFIG");
        let own_folder = ["CLAUDE_CONFIG_DIR", "CODEX_HOME"]
            .iter()
            .any(|k| overlay.contains_key(*k));
        let env = set_launch_env(&mut cmd, base, &paths, overlay);
        let login = profile.login.map(|(command, folder)| {
            // Claude Code keys its login on the literal folder, so the launch's own goes with it.
            match folder.and_then(|key| Some((key, env.get(key).filter(|dir| !dir.is_empty())?))) {
                Some((key, dir)) => format!("{key}='{}' {command}", dir.replace('\'', "'\\''")),
                None => command.to_owned(),
            }
        });
        // `captureSessionAccount` and `usesApiCredentials`: whose limits this chat spends.
        let has = |key: &str| env.get(key).is_some_and(|value| !value.is_empty());
        let account = match profile.preset {
            "claude" => Some((
                "CLAUDE_CONFIG_DIR",
                has("ANTHROPIC_API_KEY") || has("ANTHROPIC_AUTH_TOKEN"),
            )),
            "codex" => Some(("CODEX_HOME", has("OPENAI_API_KEY"))),
            _ => None,
        }
        .map(|(folder, key)| {
            let folder = env.get(folder).cloned().unwrap_or_default();
            (profile.preset, folder, key)
        });
        let key = match (&config.gateway, &account) {
            (Some(gateway), _) => moves::gateway_key(gateway, start.model.as_deref()),
            (None, Some((agent, folder, false))) => {
                let own = env.get("ORGANON_AMBIENT_CODEX_HOME");
                let system = *agent == "codex" && own == Some(folder);
                format!("{agent}:{}", if system { "" } else { folder })
            }
            _ => profile.preset.to_owned(),
        };
        let own_login = !on_gateway && !own_folder && key.contains(':');
        if agent.translator.is_some() {
            cmd.env("ELECTRON_RUN_AS_NODE", "1")
                .envs(profile.adapter_env.iter().copied());
            if let Some(key) = profile.executable_env {
                cmd.env(key, &command);
            }
        }
        if context == Briefing::Codex && !text.is_empty() {
            cmd.env(
                "CODEX_CONFIG",
                json!({"developer_instructions":text}).to_string(),
            );
        }
        if let Some(key) = api_key {
            cmd.env("GEMINI_API_KEY", key);
        }
        let acp = AcpStdio::spawn(&mut cmd)?;
        // Subscribe before session/new; options can arrive before its response.
        let startup_updates = acp.subscribe();
        let init = acp
            .request(
                "initialize",
                json!({"protocolVersion":1,"clientCapabilities":client_capabilities()}),
                START,
            )
            .await?;
        ensure!(
            init["protocolVersion"] == 1,
            "Unsupported native ACP version"
        );
        if api_key.is_some() {
            acp.request("authenticate", json!({"methodId":"gemini-api-key"}), START)
                .await?;
        }
        Ok(Connected {
            acp,
            startup_updates,
            init,
            agent,
            profile,
            cwd,
            text,
            rules,
            plugin,
            asking,
            on_gateway,
            silent,
            scope,
            login,
            account,
            key,
            own_login,
            api_key: api_key.is_some(),
        })
    }

    /// Starts the agent with the create's picks. Returns the process, the agent's session ID and
    /// the scope its remembered picks are kept under (`chatSelectionScope`).
    ///
    /// `resuming` opens the create's own agent session instead of a new one. Its picks are then
    /// applied where the agent still offers them: losing one must not lose the conversation.
    async fn launch(&self, start: &Start, resuming: bool) -> Result<(AcpStdio, String, Launched)> {
        let Connected {
            acp,
            mut startup_updates,
            init,
            agent,
            profile,
            cwd,
            text,
            rules,
            plugin,
            asking,
            on_gateway,
            silent,
            scope,
            login,
            account,
            key,
            own_login,
            api_key,
        } = self.connect(start).await?;
        let context = profile.context;
        let mut replay = Vec::new();
        let opened = match start.resume.as_ref().filter(|_| resuming) {
            None => None,
            Some(resume) => {
                ensure!(
                    init["agentCapabilities"]["loadSession"] == true,
                    "This agent cannot reopen a conversation"
                );
                let mut params =
                    session_new(&cwd, context, &text, rules.as_ref(), plugin.as_deref());
                params["sessionId"] = json!(resume.native_id);
                let keep = start.keep_replay.then_some(&mut replay);
                let updates = &mut startup_updates;
                match load_session(&acp, &resume.native_id, params, updates, keep).await {
                    Ok(result) => Some((result, resume.native_id.clone())),
                    // Never prompted, or removed by the agent: it has nothing to open.
                    Err(error) if session_lost(&error) => None,
                    Err(error) => bail!("Could not reopen this conversation. {error}"),
                }
            }
        };
        let lost = resuming && opened.is_none();
        let (result, agent_id) = match opened {
            Some(opened) => opened,
            None => {
                let result = acp
                    .request(
                        "session/new",
                        session_new(&cwd, context, &text, rules.as_ref(), plugin.as_deref()),
                        // A translator starts the CLI only now.
                        if agent.translator.is_some() {
                            TRANSLATED_START
                        } else {
                            START
                        },
                    )
                    .await?;
                let agent_id = result["sessionId"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .context("Native agent returned no session ID")?
                    .to_owned();
                (result, agent_id)
            }
        };
        // `agent-default` asks for the agent's own start mode, so none is set.
        let mut latest = result.clone();
        let mut legacy_mode = None;
        let picked = match (asking, start.mode.as_deref()) {
            (Some(_), mode @ Some("plan" | "read-only")) => mode,
            (Some(asking), _) => Some(asking),
            (None, mode) => mode,
        };
        match picked {
            Some(AGENT_DEFAULT_MODE) => {}
            mode => {
                // An opened conversation stays in its own mode when nothing names one.
                let default = profile.start_mode.filter(|_| !resuming || lost);
                if let Some(mode) = mode.or(default) {
                    match confirm_start_mode(&acp, &agent_id, &result, &mut startup_updates, mode)
                        .await
                    {
                        Ok(Some(accepted)) => latest = merge_config(&latest, &accepted, "mode"),
                        Ok(None) => legacy_mode = Some(mode),
                        Err(_) if resuming && asking.is_none() => {}
                        Err(error) => return Err(error),
                    }
                }
            }
        }
        // Effort levels belong to the model, so they are read from the answer that set it. A pick
        // the agent lacks or does not confirm sends the create to Node before it is accepted; a
        // remembered pick, as for Node, is applied only when the agent offers it. So is any pick on
        // a gateway: 9Router takes names its list does not have, such as `codex`.
        let remembered = if !resuming && (start.model.is_none() || start.effort.is_none()) {
            let lookup = scope.clone();
            write(self.db.clone(), move |journal| journal.remembered(&lookup))
                .await
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut taken = Vec::new();
        for (category, explicit) in [
            ("model", &start.model),
            ("thought_level", &start.effort),
            ("fast", &start.fast),
        ] {
            let (value, required) = match explicit {
                Some(value) => (
                    value.as_str(),
                    !resuming && !on_gateway && category != "fast",
                ),
                None => match remembered.iter().find(|(c, _)| c == category) {
                    Some((_, value)) => (value.as_str(), false),
                    None => continue,
                },
            };
            let option = match select_option(&latest, category) {
                Some(option) => option.clone(),
                None if required => bail!("Native ACP did not advertise a {category} selector"),
                None => continue,
            };
            let value = match category {
                "fast" => value,
                _ => start_option_id(&choices(&option).collect::<Vec<_>>(), value).unwrap_or(value),
            };
            if !required && !offered_values(&option).any(|offered| offered == value) {
                if category == "model" && on_gateway {
                    // The other picks belong to the model that was not taken.
                    break;
                }
                continue;
            }
            match confirm_selection(&acp, &agent_id, &option, category, value).await {
                Ok(Some(accepted)) => latest = merge_config(&latest, &accepted, category),
                Ok(None) => {}
                Err(_) if resuming => continue,
                // The agent refused it; one that does not answer is no chat to go on with.
                Err(error) if on_gateway && error.is::<RpcError>() => {
                    if category == "model" {
                        break;
                    }
                    continue;
                }
                Err(error) => return Err(error),
            }
            taken.push(category);
        }
        // The API-key smoke picks its own free-tier model only when the create names none.
        if api_key && start.model.is_none() && !resuming {
            let option = select_option(&latest, "model")
                .context("Native ACP did not advertise a model selector for API-key testing")?
                .clone();
            let model = api_key_smoke_model(&option)
                .context("Native ACP did not offer a supported Flash model for API-key testing")?;
            if let Some(accepted) =
                confirm_selection(&acp, &agent_id, &option, "model", model).await?
            {
                latest = merge_config(&latest, &accepted, "model");
            }
        }
        let mut session = match latest["configOptions"].as_array() {
            Some(options) => session_config(&shape_options(options), true),
            None => json!({}),
        };
        if session.get("modeId").is_none() {
            let legacy = legacy_modes(&result["modes"], legacy_mode);
            if let (Some(state), Some(legacy)) = (session.as_object_mut(), legacy.as_object()) {
                state.extend(legacy.clone());
            }
        }
        // The desktop offers steer, edit and remove on queued prompts only with this.
        session["queueControls"] = json!(true);
        // The login the person picked was the default one then, and a pool keeps to it.
        let picked = (start.pinned && own_login && self.accounts.pools(profile.preset))
            .then(|| moves::login_of(&key))
            .flatten();
        session["account"] = json!(start.account.clone().or(picked));
        // The login it runs on, pinned or not, so a picker can show that login's options.
        let ran_on = own_login.then(|| moves::login_of(&key)).flatten();
        session["login"] = json!(start.account.clone().or(ran_on));
        session["pinned"] = json!(start.pinned);
        session["home"] = json!(start.home);
        // For a resume that comes without the pane.
        session["terminalId"] = json!(start.terminal_id);
        let launched = Launched {
            slot: None,
            account,
            terminal: start.terminal_id.clone(),
            updates: startup_updates,
            login,
            lost,
            replay,
            sending: Sending {
                images: init["agentCapabilities"]["promptCapabilities"]["image"] == true,
                attachments: self.attachments.clone(),
            },
            steers: init["_meta"]["steering"]["supported"] == true,
            forks: init["agentCapabilities"]["sessionCapabilities"]
                .get("fork")
                .map(|_| Forks {
                    cwd,
                    at_message: profile.fork_at_message,
                }),
            key,
            own_login,
            pinned: start.pinned,
            home: start.home.clone(),
            tried: start.tried.clone(),
            harness: agent.harness.clone(),
            taken,
            silent,
            selection_scope: scope,
            session,
        };
        Ok((acp, agent_id, launched))
    }

    pub(crate) async fn subscribe(&self, id: &str) -> Option<broadcast::Receiver<Value>> {
        self.sessions
            .lock()
            .await
            .get(id)
            .filter(|s| !s.commands.is_closed())
            .map(|s| s.events.subscribe())
    }

    /// Running chats and the terminals their panes are in.
    pub(crate) async fn live_terminals(&self) -> Vec<(String, Option<String>)> {
        self.sessions
            .lock()
            .await
            .iter()
            .filter(|(_, s)| !s.commands.is_closed())
            .map(|(id, s)| (id.clone(), s.terminal.clone()))
            .collect()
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

    pub(crate) async fn command(
        self: &Arc<Self>,
        id: &str,
        name: &str,
        input: &Value,
    ) -> Result<Value> {
        if matches!(name, "forkSession" | "rewindSession") {
            let branch = self
                .clone()
                .branch(id.to_owned(), name == "rewindSession", input.clone());
            // As for a create, a disconnected caller must not leave a chat half made.
            return tokio::spawn(branch).await?;
        }
        if name == "undoTurnFiles" {
            command_id(input)?;
            return crate::checkpoints::undo(&self.db, self.bridge.as_ref(), input).await;
        }
        self.live_command(id, name, input).await
    }

    /// What a turn of a Rust chat changed. `None` leaves the answer to host-service, which reads
    /// the same snapshots.
    pub(crate) async fn turn_changes(&self, input: &Value) -> Option<Value> {
        crate::checkpoints::changes(&self.db, self.bridge.as_ref(), input)
            .await
            .inspect_err(|error| eprintln!("[checkpoints] {error:#}"))
            .ok()
    }

    /// `stopBackgroundTask`. `false` when there is nothing to stop.
    async fn stop_task(&self, id: &str, task: &str) -> Result<Value> {
        let live = self.sessions.lock().await.get(id).cloned();
        let live = live
            .filter(|live| !live.commands.is_closed())
            .context("Native session is no longer live")?;
        let id = id.to_owned();
        let state = write(self.db.clone(), move |j| {
            let session = j.session(&id)?.context("Native session not found")?;
            j.session_state(&session)
        })
        .await?;
        let stoppable = state["backgroundTasks"].as_array().is_some_and(|tasks| {
            tasks
                .iter()
                .any(|t| t["id"] == task && t["kind"] == "process" && t["canStop"] == true)
        });
        if !stoppable {
            return Ok(json!(false));
        }
        let params = json!({"sessionId":live.native_id,"asyncTaskId":task});
        let answer = live.agent.request(STOP_TASK, params, START).await?;
        Ok(json!(answer["stopped"] == true))
    }

    async fn live_command(&self, id: &str, name: &str, input: &Value) -> Result<Value> {
        let (tx, rx) = oneshot::channel();
        let work = match name {
            "stopBackgroundTask" => {
                command_id(input)?;
                return self.stop_task(id, string(input, "taskId")?).await;
            }
            // No agent offers these in the form this client speaks (`canSteer`, `canBackground`).
            "steerSubagent" | "backgroundSubagent" => return Ok(json!(false)),
            "prompt" => {
                let snapshot = match input.get("snapshotWorktree") {
                    Some(v) => v.as_bool().context("Invalid snapshotWorktree")?,
                    None => false,
                };
                let steer = input
                    .get("steer")
                    .map(|steer| string(steer, "expectedTurnId").map(str::to_owned))
                    .transpose()?;
                let content = user_content(&input["content"])?;
                let client = string(input, "clientId")?;
                Work::Prompt {
                    command: command_id(input)?.to_owned(),
                    prompt: QueuedPrompt::new(client, content, snapshot, now())?,
                    steer,
                    reply: tx,
                }
            }
            "cancelTurn" => {
                command_id(input)?;
                Work::Cancel {
                    turn: string(input, "turnId")?.to_owned(),
                    pause: match input.get("pauseQueue") {
                        Some(v) => v.as_bool().context("Invalid pauseQueue")?,
                        None => false,
                    },
                    reply: tx,
                }
            }
            "removeQueuedPrompt" | "steerQueuedPrompt" | "updateQueuedPrompt" | "resumeQueue" => {
                command_id(input)?;
                let item = || string(input, "itemId").map(str::to_owned);
                let op = match name {
                    "removeQueuedPrompt" => QueueOp::Remove(item()?),
                    "steerQueuedPrompt" => QueueOp::Steer(item()?),
                    "updateQueuedPrompt" => {
                        QueueOp::Update(item()?, user_content(&input["content"])?)
                    }
                    _ => QueueOp::Resume,
                };
                Work::Queue { op, reply: tx }
            }
            "respondToApproval" => {
                command_id(input)?;
                Work::Approval {
                    id: string(input, "approvalId")?.into(),
                    decision: input["decision"].clone(),
                    reply: tx,
                }
            }
            "respondToUsageLimit" => {
                command_id(input)?;
                Work::Limit {
                    action: string(input, "action")?.to_owned(),
                    reply: tx,
                }
            }
            "setMode" => {
                command_id(input)?;
                Work::Config {
                    option: None,
                    value: string(input, "modeId")?.to_owned(),
                    reply: tx,
                }
            }
            "setConfigOption" => {
                command_id(input)?;
                ensure!(
                    input.get("confirm").is_none_or(Value::is_boolean),
                    "Invalid confirm"
                );
                Work::Config {
                    option: Some(string(input, "configId")?.to_owned()),
                    value: string(input, "value")?.to_owned(),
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
            let node_row = self.node_chatless && !crate::chat_journal::rust_owned(&id);
            return write(self.db.clone(), move |j| {
                if node_row {
                    j.close_node(&id, now(), user)?;
                    return Ok(Value::Null);
                }
                let session = j.session(&id)?.context("Native session not found")?;
                j.close(&session, now(), user)?;
                Ok(Value::Null)
            })
            .await;
        }
        bail!("Native session is no longer live")
    }
}

// The Node Antigravity preset's start mode, when the create names none. Option IDs are never guessed.
const START_MODE: &str = "accept-edits";
/// `AGENT_DEFAULT_MODE`: a start mode asking for no change, so the agent opens in its own.
const AGENT_DEFAULT_MODE: &str = "agent-default";

fn select_option<'a>(response: &'a Value, category: &str) -> Option<&'a Value> {
    let mut modes = response
        .get("configOptions")?
        .as_array()?
        .iter()
        .filter(|option| {
            selection_category(option) == Some(category)
                && option.get("type").is_none_or(|kind| kind == "select")
        });
    let first = modes.next()?;
    modes.next().is_none().then_some(first)
}

/// Node's `selectionCategoryOf` (chat core `sessionSelections.ts`): Fast mode is the option an
/// agent names `fast` (Claude, category `model_config`) or `fast-mode` (Codex) with an `on` and an
/// `off` value; any other option counts by its category. Reads an agent's answer (`value`) and a
/// chat's shaped state (`id`) alike.
fn selection_category(option: &Value) -> Option<&str> {
    let values: Vec<&str> = option["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["value"].as_str().or_else(|| entry["id"].as_str()))
        .collect();
    let fast = matches!(config_id(option), Some("fast" | "fast-mode"))
        && values.len() == 2
        && values.contains(&"on")
        && values.contains(&"off");
    if fast {
        return Some("fast");
    }
    option["category"]
        .as_str()
        .filter(|category| matches!(*category, "model" | "thought_level" | "mode"))
}

async fn confirm_start_mode(
    acp: &AcpStdio,
    native_id: &str,
    initial: &Value,
    updates: &mut broadcast::Receiver<Arc<Value>>,
    start_mode: &str,
) -> Result<Option<Value>> {
    let delayed;
    let (mode, source) = if let Some(mode) = select_option(initial, "mode") {
        (mode, initial)
    } else if let Some(legacy) = initial.get("modes").filter(|legacy| {
        legacy["currentModeId"] == start_mode
            || legacy["availableModes"]
                .as_array()
                .is_some_and(|modes| modes.iter().any(|mode| mode["id"] == start_mode))
    }) {
        if legacy["currentModeId"] != start_mode {
            // ACP v1 confirms session/set_mode with a successful empty result.
            let result = acp
                .request(
                    "session/set_mode",
                    json!({"sessionId":native_id,"modeId":start_mode}),
                    START,
                )
                .await?;
            ensure!(
                result.is_object() || result.is_null(),
                "Invalid legacy mode response"
            );
        }
        return Ok(None);
    } else {
        delayed = tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                let frame = updates.recv().await?;
                let params = &frame["params"];
                if frame["method"] == "session/update"
                    && params["sessionId"] == native_id
                    && params["update"]["sessionUpdate"] == "config_option_update"
                    && select_option(&params["update"], "mode").is_some()
                {
                    return Ok::<_, broadcast::error::RecvError>(params["update"].clone());
                }
            }
        })
        .await
        .context("Native ACP mode options did not arrive")??;
        let mode = select_option(&delayed, "mode").context("Native ACP mode option vanished")?;
        (mode, &delayed)
    };
    let accepted = confirm_selection(acp, native_id, mode, "mode", start_mode).await?;
    // Delayed options are not in `session/new`'s answer, so the state takes them from here.
    Ok(Some(accepted.unwrap_or_else(
        || json!({"configOptions":source["configOptions"]}),
    )))
}

fn offered_values(option: &Value) -> impl Iterator<Item = &str> {
    choices(option).map(|(value, _)| value)
}

/// The values an option offers, each with its label.
fn choices(option: &Value) -> impl Iterator<Item = (&str, &str)> {
    option["options"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|entry| {
            entry["options"]
                .as_array()
                .map_or(std::slice::from_ref(entry), Vec::as_slice)
        })
        .filter_map(|choice| {
            let value = choice["value"].as_str()?;
            Some((value, choice["name"].as_str().unwrap_or(value)))
        })
}

// These exact Gemini Developer API IDs have a published free tier. A Pro model is never a fallback.
// 3.6 comes first: 3.8 answered HTTP 503 "high demand" on 2026-12-15.
fn api_key_smoke_model(option: &Value) -> Option<&'static str> {
    [
        "gemini-3.6-flash",
        "gemini-3.8-flash",
        "gemini-3.1-flash-lite",
        "gemini-2.5-flash-lite",
        "gemini-2.5-flash",
    ]
    .into_iter()
    .find(|model| offered_values(option).any(|value| value == *model))
}

/// Options keep their order: an answer's option replaces the one with its ID, a new one is added.
/// A model change drops effort levels the answer did not restate, since they belong to the model.
fn merge_options(old: &[Value], new: &[Value], changed: &str) -> Vec<Value> {
    let mut merged: Vec<Value> = old
        .iter()
        .filter_map(
            |option| match new.iter().find(|n| config_id(n) == config_id(option)) {
                Some(replaced) => Some(replaced.clone()),
                None if changed == "model" && option["category"] == "thought_level" => None,
                None => Some(option.clone()),
            },
        )
        .collect();
    merged.extend(
        new.iter()
            .filter(|n| !old.iter().any(|o| config_id(o) == config_id(n)))
            .cloned(),
    );
    merged
}

fn merge_config(latest: &Value, accepted: &Value, changed: &str) -> Value {
    match (
        latest["configOptions"].as_array(),
        accepted["configOptions"].as_array(),
    ) {
        (Some(old), Some(new)) => json!({"configOptions":merge_options(old, new, changed)}),
        (None, Some(_)) => accepted.clone(),
        _ => latest.clone(),
    }
}

/// `handleConfigOptions`: ACP select options as a chat's session state holds them.
fn shape_options(options: &[Value]) -> Vec<Value> {
    options
        .iter()
        .filter(|option| option.get("type").is_none_or(|kind| kind == "select"))
        .filter_map(|option| {
            let id = config_id(option)?;
            let choices: Vec<Value> = option["options"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|entry| match entry["options"].as_array() {
                    Some(group) => group.clone(),
                    None => vec![entry.clone()],
                })
                .filter_map(|leaf| {
                    let value = leaf["value"].as_str().filter(|v| !v.is_empty())?;
                    let mut choice =
                        json!({"id":value,"label":leaf["name"].as_str().unwrap_or(value)});
                    if let Some(text) = leaf["description"].as_str() {
                        choice["description"] = json!(text);
                    }
                    Some(choice)
                })
                .collect();
            let mut shaped =
                json!({"id":id,"label":option["name"].as_str().unwrap_or(id),"options":choices});
            if let Some(category) = option["category"].as_str() {
                shaped["category"] = json!(category);
            }
            if let Some(current) = option["currentValue"].as_str() {
                shaped["currentValue"] = json!(current);
            }
            Some(shaped)
        })
        .collect()
}

/// The session fields shaped options give: the options, and the mode option as the mode when the
/// agent just reported that option. A kept option may be older than a `current_mode_update`.
fn session_config(options: &[Value], mode_reported: bool) -> Value {
    let mut state = json!({"configOptions":options});
    if let Some(mode) = options
        .iter()
        .find(|option| option["category"] == "mode")
        .filter(|_| mode_reported)
    {
        if let Some(current) = mode["currentValue"].as_str() {
            state["modeId"] = json!(current);
        }
        if let Some(choices) = mode["options"].as_array().filter(|c| !c.is_empty()) {
            state["availableModes"] = choices
                .iter()
                .map(|c| json!({"id":c["id"],"label":c["label"]}))
                .collect();
        }
    }
    state
}

/// ACP v1 modes, for an agent with no mode option.
fn legacy_modes(modes: &Value, set: Option<&str>) -> Value {
    let mut state = json!({});
    if let Some(current) = set.or_else(|| modes["currentModeId"].as_str()) {
        state["modeId"] = json!(current);
    }
    if let Some(available) = modes["availableModes"].as_array() {
        state["availableModes"] = available
            .iter()
            .filter_map(|m| {
                let id = m["id"].as_str().filter(|id| !id.is_empty())?;
                Some(json!({"id":id,"label":m["name"].as_str().unwrap_or(id)}))
            })
            .collect();
    }
    state
}

/// The session fields a `session/update` reports about modes and options.
fn session_patch(frame: &Value, native_id: &str) -> Option<Value> {
    let params = &frame["params"];
    if frame["method"] != "session/update" || params["sessionId"] != native_id {
        return None;
    }
    let update = &params["update"];
    match update["sessionUpdate"].as_str()? {
        "config_option_update" => Some(session_config(
            &shape_options(update["configOptions"].as_array()?),
            true,
        )),
        "current_mode_update" => Some(json!({"modeId":update["currentModeId"].as_str()?})),
        // The chat's name in lists and tabs.
        "session_info_update" => {
            let title = update["title"].as_str().filter(|title| !title.is_empty())?;
            Some(json!({"title":title}))
        }
        // `handleAvailableCommands`: the composer's `/` menu.
        "available_commands_update" => {
            let commands: Vec<Value> = update["availableCommands"]
                .as_array()?
                .iter()
                .filter(|command| {
                    command["name"]
                        .as_str()
                        .is_some_and(|n| !n.trim().is_empty())
                })
                .map(|command| {
                    let mut kept = json!({"name":command["name"]});
                    for (key, value) in [
                        ("description", &command["description"]),
                        ("hint", &command["input"]["hint"]),
                    ] {
                        if value.as_str().is_some_and(|text| !text.is_empty()) {
                            kept[key] = value.clone();
                        }
                    }
                    let category = &command["_meta"]["command_category"];
                    if category == "native" || category == "mcp" {
                        kept["category"] = category.clone();
                    }
                    kept
                })
                .collect();
            Some(json!({"availableCommands":commands}))
        }
        _ => None,
    }
}

async fn record_patch(
    db: &std::path::Path,
    session: &Arc<Session>,
    events: &broadcast::Sender<Value>,
    patch: Value,
    remember: Option<(String, &'static str, String)>,
) -> Result<()> {
    let handle = session.clone();
    publish(
        events,
        write(db.to_path_buf(), move |j| {
            let remember = remember
                .as_ref()
                .map(|(scope, category, value)| (scope.as_str(), *category, value.as_str()));
            j.update_session(&handle, now(), &patch, remember)
        })
        .await?,
    );
    Ok(())
}

/// Node's notice for attachments left out of a message.
async fn note_dropped(
    db: &Path,
    session: &Arc<Session>,
    events: &broadcast::Sender<Value>,
    turn: &str,
    dropped: &[String],
) {
    let text = format!(
        "Could not read {}, so {} left out of this message.",
        dropped.join(", "),
        if dropped.len() == 1 {
            "it was"
        } else {
            "they were"
        }
    );
    let (handle, turn, at) = (session.clone(), turn.to_owned(), now());
    let noted = write(db.to_path_buf(), move |j| {
        let id = crate::js::random_uuid().context("could not mint notice ID")?;
        let item = json!({"id":format!("notice:{id}"),"kind":"notice","noticeKind":"info",
            "startedAtMs":at,"completedAtMs":at,"text":text});
        j.record_item(&handle, &turn, item, at)
    })
    .await;
    if let Ok(durable) = noted {
        publish(events, durable);
    }
}

/// `setMode` and `setConfigOption` between turns: the agent must take the change, and a pick
/// the user made is remembered for later chats, as Node's `rememberTaken`.
#[expect(
    clippy::too_many_arguments,
    reason = "One settings change uses the actor's agent, journal and event channel"
)]
async fn apply_config(
    acp: &AcpStdio,
    native_id: &str,
    db: &std::path::Path,
    session: &Arc<Session>,
    events: &broadcast::Sender<Value>,
    scope: &str,
    option: Option<String>,
    value: String,
) -> Result<Value> {
    let handle = session.clone();
    let state = write(db.to_path_buf(), move |j| j.session_state(&handle)).await?;
    let options = state["configOptions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let target = options
        .iter()
        .find(|o| match &option {
            Some(id) => o["id"] == id.as_str(),
            None => o["category"] == "mode",
        })
        .cloned();
    let (patch, category) = match target {
        Some(target) => {
            let id = config_id(&target).context("Invalid config option")?;
            let accepted = acp
                .request(
                    "session/set_config_option",
                    json!({"sessionId":native_id,"configId":id,"value":value}),
                    START,
                )
                .await?;
            let category = selection_category(&target)
                .or_else(|| target["category"].as_str())
                .unwrap_or_default()
                .to_owned();
            let answered = accepted["configOptions"]
                .as_array()
                .map(|new| shape_options(new));
            let mode_reported = category == "mode"
                || answered
                    .as_ref()
                    .is_some_and(|new| new.iter().any(|o| o["category"] == "mode"));
            let merged = match answered {
                Some(new) => merge_options(&options, &new, &category),
                None => options
                    .iter()
                    .map(|o| {
                        let mut o = o.clone();
                        if config_id(&o) == Some(id) {
                            o["currentValue"] = json!(value);
                        }
                        o
                    })
                    .collect(),
            };
            (session_config(&merged, mode_reported), category)
        }
        None if option.is_none() => {
            let result = acp
                .request(
                    "session/set_mode",
                    json!({"sessionId":native_id,"modeId":value}),
                    START,
                )
                .await?;
            ensure!(
                result.is_object() || result.is_null(),
                "Invalid mode response"
            );
            (json!({"modeId":value}), "mode".to_owned())
        }
        None => bail!("The agent offers no such setting"),
    };
    let remember = match category.as_str() {
        "model" => Some("model"),
        "thought_level" => Some("thought_level"),
        "fast" => Some("fast"),
        "mode" if !matches!(value.as_str(), AGENT_DEFAULT_MODE | "plan") => Some("mode"),
        _ => None,
    }
    .map(|category| (scope.to_owned(), category, value));
    record_patch(db, session, events, patch, remember).await?;
    Ok(Value::Null)
}

/// The notice of a review. Of a memory review it holds only the count; the entries stay out of the
/// chat.
async fn note_review(
    db: &Path,
    session: &Arc<Session>,
    events: &broadcast::Sender<Value>,
    turn: String,
    item: Value,
) {
    let handle = session.clone();
    let noted = write(db.to_path_buf(), move |j| {
        j.note_review(&handle, &turn, now(), &item)
    })
    .await;
    match noted {
        Ok(durable) => publish(events, durable),
        Err(error) => eprintln!("[review] the notice could not be written: {error:#}"),
    }
}

fn config_id(option: &Value) -> Option<&str> {
    option
        .get("configId")
        .or_else(|| option.get("id"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
}

async fn confirm_selection(
    acp: &AcpStdio,
    native_id: &str,
    option: &Value,
    category: &str,
    value: &str,
) -> Result<Option<Value>> {
    if option["currentValue"] == value {
        return Ok(None);
    }
    let id = config_id(option).context("Native ACP select option has no config ID")?;
    ensure!(
        offered_values(option).any(|offered| offered == value),
        "Native ACP did not offer the required startup selection"
    );
    let accepted = acp
        .request(
            "session/set_config_option",
            json!({"sessionId":native_id,"configId":id,"value":value}),
            START,
        )
        .await?;
    ensure!(
        select_option(&accepted, category).is_some_and(|option| {
            config_id(option) == Some(id) && option["currentValue"] == value
        }),
        "Native ACP did not confirm the required startup selection"
    );
    Ok(Some(accepted))
}

/// `userContentSchema`: one or more text and attachment parts.
fn user_content(content: &Value) -> Result<Vec<Value>> {
    let parts = content
        .as_array()
        .filter(|parts| !parts.is_empty())
        .context("Expected a prompt's content")?;
    let mut length = 0;
    for part in parts {
        match part["type"].as_str() {
            Some("text") => {
                length += part["text"].as_str().context("Invalid prompt text")?.len();
                ensure!(
                    part.get("hidden").is_none_or(Value::is_boolean),
                    "Invalid prompt text"
                );
            }
            Some("attachment") => ensure!(
                part["name"].is_string()
                    && part["mimeType"].is_string()
                    && (part["attachmentId"].is_string() || part["fileId"].is_string()),
                "Invalid prompt attachment"
            ),
            _ => bail!("Unknown prompt content"),
        }
    }
    ensure!(length <= MAX_TEXT, "Prompt text is too long");
    Ok(parts.clone())
}

/// What a launched agent takes in a prompt, and where attachments are read from.
pub(crate) struct Sending {
    images: bool,
    attachments: Option<String>,
}

/// Base64 of a prompt's images sent inline; the rest go as links. One ACP frame holds 8 MiB.
const MAX_INLINE_IMAGES: usize = 6 * 1024 * 1024;

/// `toAcpPrompt`: text as it is (hidden text in its tag), images inline when the agent takes
/// them, other files as links. Also returns the names of attachments that could not be read.
async fn prompt_blocks(content: &[Value], sending: &Sending) -> (Vec<Value>, Vec<String>) {
    let mut blocks = Vec::with_capacity(content.len());
    let mut dropped = Vec::new();
    let mut inline = 0;
    for part in content {
        if part["type"] == "text" {
            let text = part["text"].as_str().unwrap_or_default();
            blocks.push(if part["hidden"] == true {
                json!({"type":"text","text":format!("<organon-context>{text}</organon-context>")})
            } else {
                json!({"type":"text","text":text})
            });
            continue;
        }
        let name = part["name"].as_str().unwrap_or_default();
        // shortcut: only this host's store is read; a cloud `fileId` alone counts as unreadable.
        let file = match (&sending.attachments, part["attachmentId"].as_str()) {
            (Some(root), Some(id)) => {
                crate::procedures::attachments::for_agent(root.clone(), id.to_owned()).await
            }
            _ => None,
        };
        let Some(file) = file else {
            dropped.push(name.to_owned());
            continue;
        };
        blocks.push(match file.image {
            Some(data) if sending.images && inline + data.len() <= MAX_INLINE_IMAGES => {
                inline += data.len();
                json!({"type":"image","mimeType":file.media_type,"data":data})
            }
            _ => json!({
                "type":"resource_link","uri":format!("file://{}", file.path),
                "name":name,"mimeType":file.media_type
            }),
        });
    }
    (blocks, dropped)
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

#[expect(
    clippy::too_many_arguments,
    reason = "One native chat owns its agent, channels and queue"
)]
async fn run(
    db: PathBuf,
    session: Session,
    mut acp: AcpStdio,
    native_id: String,
    mut commands: mpsc::Receiver<Work>,
    events: broadcast::Sender<Value>,
    scope: String,
    login: Option<String>,
    mut notifications: broadcast::Receiver<Arc<Value>>,
    sending: Sending,
    mut prompts: Prompts,
    checkpoints: Checkpoints,
    mover: Mover,
) {
    let session = Arc::new(session);
    acp.enable_permissions();
    let mut background = Background::new(&db, &session, &events, &native_id);
    let mut failed = false;
    // The agent's own task for a turn it started by itself, which is shown next.
    let mut own: Option<String> = None;
    // After a limit the work goes on with the next queued prompt, else with a plain "Continue".
    let mut go_on = false;
    // What came in while the chat held still for a move that then failed.
    let mut later: std::collections::VecDeque<Work> = std::collections::VecDeque::new();
    loop {
        // The next queued prompt runs once the chat is idle, unless the queue is paused.
        let queued = if prompts.paused || prompts.moving || own.is_some() {
            None
        } else {
            prompts.queue.pop_front()
        };
        let prompt = if own.is_some() {
            None
        } else if std::mem::take(&mut go_on) && queued.is_none() {
            let handle = session.clone();
            let started = write(db.clone(), move |j| {
                let client = crate::js::random_uuid().context("could not mint client ID")?;
                let content = vec![json!({"type":"text","text":crate::usage_limit::CONTINUE})];
                let prompt = QueuedPrompt::new(&client, content, false, now())?;
                let (_, durable) = j.begin_queued_turn(&handle, now(), &prompt)?;
                Ok((prompt, durable))
            })
            .await;
            match started {
                Ok((prompt, durable)) => {
                    publish(&events, durable);
                    Some(prompt)
                }
                Err(_) => {
                    failed = true;
                    break;
                }
            }
        } else if let Some(prompt) = queued {
            let handle = session.clone();
            let next = prompt.clone();
            match write(db.clone(), move |j| {
                j.begin_queued_turn(&handle, now(), &next)
            })
            .await
            {
                Ok((_, durable)) => {
                    publish(&events, durable);
                    Some(prompt)
                }
                Err(_) => {
                    // It left the queue, so the stop below would not discard it.
                    let _ = Prompts::rewrite(&db, &session, &events, prompt, false).await;
                    failed = true;
                    break;
                }
            }
        } else {
            // Checked often against the clock, which keeps time while the Mac sleeps.
            let back = prompts.back_due().filter(|_| background.idle());
            let due = (prompts.resumes_at().into_iter().chain(back).min())
                .map(|at| Duration::from_millis((at - now()).clamp(0, 20_000).unsigned_abs()));
            let work = tokio::select! {
                work = async {
                    match later.pop_front() {
                        Some(work) => Some(work),
                        None => commands.recv().await,
                    }
                } => work,
                () = tokio::time::sleep(due.unwrap_or_default()), if due.is_some() => {
                    if prompts.resumes_at().is_some_and(|at| at <= now()) {
                        go_on = prompts
                            .answer_limit("resume", &db, &session, &events)
                            .await
                            .unwrap_or_default();
                    } else if prompts.back_due().is_some_and(|at| at <= now())
                        && background.idle()
                    {
                        prompts.moving = mover.leave(Why::Back, &prompts);
                        if !prompts.moving {
                            // Nobody takes moves any more, so this would be tried each loop.
                            prompts.hold_back();
                        }
                    }
                    continue;
                }
                event = notifications.recv() => {
                    match event {
                        Ok(frame) if frame["method"].as_str().is_some_and(asks_a_person) => {
                            let raised = background.raise(&frame).await.unwrap_or(false);
                            if !raised && acp.dismiss(&frame).await.is_err() {failed=true;break;}
                        }
                        Ok(frame) if frame["method"] == "$/cancel_request" => {
                            background.withdraw(&frame["params"]["requestId"]).await;
                        }
                        Ok(frame) => {
                            own = background::own_turn(&frame, &native_id);
                            if own.is_none() && !background.take(&acp, &frame).await
                            {
                                background.late(&frame).await;
                            }
                        }
                        // A lagged reader missed frames but its agent still runs.
                        Err(broadcast::error::RecvError::Lagged(_)) => {}
                        Err(_) => {failed=true;break;}
                    }
                    continue;
                }
            };
            match work {
                Some(Work::Prompt {
                    command,
                    prompt,
                    steer: _,
                    reply,
                }) => {
                    if let Some(result) = prompts.accepted.get(&command).cloned() {
                        let _ = reply.send(Ok(result));
                        continue;
                    }
                    if prompts.accepted.len() >= 2048 {
                        let _ = reply.send(Err(anyhow::anyhow!(
                            "Native command acceptance limit reached"
                        )));
                        continue;
                    }
                    // The provider this chat left may take it again, so this prompt goes there.
                    if prompts.goes_back(now()) && background.idle() {
                        prompts.moving = mover.leave(Why::Back, &prompts);
                    } else if !prompts.moving
                        && prompts.limit.is_none()
                        && prompts.queue.is_empty()
                        && background.idle()
                        && mover.pool_moves()
                    {
                        prompts.moving = mover.leave(Why::Pool, &prompts);
                    }
                    // A paused queue keeps later prompts behind the ones already waiting.
                    if !prompts.queue.is_empty() || prompts.limit.is_some() || prompts.moving {
                        let queued = prompts
                            .enqueue(&db, &session, &events, command, prompt)
                            .await;
                        let _ = reply.send(queued);
                        if let Some(limit) = prompts.limit.clone()
                            && !prompts.paused
                        {
                            let patch = Value::Object(prompts.limited(limit));
                            if record_patch(&db, &session, &events, patch, None)
                                .await
                                .is_err()
                            {
                                failed = true;
                                break;
                            }
                        }
                        continue;
                    }
                    let handle = session.clone();
                    let next = prompt.clone();
                    let started = write(db.clone(), move |j| {
                        j.begin_queued_turn(&handle, now(), &next)
                    })
                    .await;
                    let (_, durable) = match started {
                        Ok(v) => v,
                        Err(e) => {
                            let _ = reply.send(Err(e));
                            continue;
                        }
                    };
                    let result = json!({"itemId":prompt.item,"queued":false});
                    prompts.accepted.insert(command, result.clone());
                    publish(&events, durable);
                    let _ = reply.send(Ok(result));
                    Some(prompt)
                }
                Some(Work::Queue { op, reply }) => {
                    let _ = reply.send(prompts.apply(op, &db, &session, &events).await);
                    continue;
                }
                Some(Work::HandOver { reply, mut moved }) => {
                    // A person who answered the limit meanwhile keeps the chat here.
                    if !std::mem::take(&mut prompts.moving)
                        || reply.send(prompts.queue.iter().cloned().collect()).is_err()
                    {
                        continue;
                    }
                    let to = loop {
                        tokio::select! {
                            biased;
                            to = &mut moved => break to.ok(),
                            work = commands.recv() => match work {
                                Some(work @ (Work::Close { .. } | Work::HostStop { .. })) => {
                                    // Dropping `moved` ends the next chat too.
                                    later.push_front(work);
                                    moved.close();
                                    break moved.try_recv().ok();
                                }
                                Some(work) => later.push_back(work),
                                None => break None,
                            },
                        }
                    };
                    let Some(to) = to else {
                        // The next provider may still take it.
                        prompts.moving = true;
                        continue;
                    };
                    let patch = json!({"movedTo":to,"usageLimit":null,"queuePaused":false});
                    if let Err(error) = record_patch(&db, &session, &events, patch, None).await {
                        eprintln!("[native-chat] could not note where a chat went on: {error:#}");
                    }
                    prompts.discard_all(&db, &session, &events).await;
                    background.end(&acp, "stopped").await;
                    let handle = session.clone();
                    let _ = write(db.clone(), move |j| j.close(&handle, now(), false)).await;
                    let _ = acp.close().await;
                    return;
                }
                Some(Work::Stay { retry }) => {
                    prompts.moving = false;
                    if let Some(home) = prompts.home.as_mut().filter(|_| retry.is_some()) {
                        home["until"] = json!(retry);
                        let patch = json!({"home":home});
                        let _ = record_patch(&db, &session, &events, patch, None).await;
                    }
                    continue;
                }
                Some(Work::Limit { action, reply }) => {
                    prompts.moving = false;
                    let answered = prompts.answer_limit(&action, &db, &session, &events).await;
                    go_on = *answered.as_ref().unwrap_or(&false);
                    let _ = reply.send(answered.map(|_| Value::Null));
                    continue;
                }
                Some(Work::Approval {
                    id,
                    decision,
                    reply,
                }) => {
                    let (answer, lost) = background.answer(&acp, &id, decision).await;
                    let _ = reply.send(answer);
                    if lost {
                        failed = true;
                        break;
                    }
                    continue;
                }
                Some(Work::Config {
                    option,
                    value,
                    reply,
                }) => {
                    let result = apply_config(
                        &acp, &native_id, &db, &session, &events, &scope, option, value,
                    )
                    .await;
                    let _ = reply.send(result);
                    continue;
                }
                Some(Work::Cancel { reply, .. }) => {
                    let _ = reply.send(Ok(Value::Null));
                    continue;
                }
                Some(Work::Notice { turn, item }) => {
                    note_review(&db, &session, &events, turn, item).await;
                    continue;
                }
                Some(Work::Close { user, reply }) => {
                    prompts.discard_all(&db, &session, &events).await;
                    background.end(&acp, "stopped").await;
                    // Closed first: the agent takes its time to end, and the chat must not be
                    // handed out as running meanwhile.
                    let handle = session.clone();
                    let closed = write(db.clone(), move |j| j.close(&handle, now(), user)).await;
                    let _ = reply.send(acp.close().await.and(closed).map(|()| Value::Null));
                    return;
                }
                Some(Work::HostStop { reply }) => {
                    let _ =
                        reply.send(stop_for_host(&db, &session, &mut acp, &mut background).await);
                    return;
                }
                Some(Work::Rest { stop, reply }) => {
                    let rests = commands.is_empty() && !prompts.waiting() && background.idle();
                    if rests && stop {
                        // Work that came meanwhile is refused, not lost: its reply is dropped.
                        commands.close();
                        if let Err(error) =
                            stop_for_host(&db, &session, &mut acp, &mut background).await
                        {
                            eprintln!("[native-chat] an unwatched agent did not end: {error:#}");
                        }
                        let _ = reply.send(true);
                        return;
                    }
                    let _ = reply.send(rests);
                    continue;
                }
                None => break,
            }
        };
        let turn = match &prompt {
            Some(prompt) => {
                background.began(&prompt.turn).await;
                prompt.turn.clone()
            }
            None => match background.begin_own().await {
                Ok(turn) => turn,
                Err(_) => {
                    failed = true;
                    break;
                }
            },
        };
        let mut snapshot = None;
        let prepared = async {
            let Some(prompt) = &prompt else {
                return std::future::pending().await;
            };
            checkpoints.turn_started(&turn);
            if prompt.snapshot {
                snapshot = checkpoints.capture(&turn).await;
            }
            let (blocks, dropped) = prompt_blocks(&prompt.content, &sending).await;
            if !dropped.is_empty() {
                note_dropped(&db, &session, &events, &turn, &dropped).await;
            }
            blocks
        };
        let result = drive_turn(
            &acp,
            &mut background,
            &turn,
            prepared,
            own.take(),
            &mut notifications,
            &mut commands,
            &mut prompts,
            &sending,
            IDLE,
            login.as_deref(),
        )
        .await;
        let TurnResult {
            outcome,
            mut ending,
            limit,
            close,
            anchor,
            follow,
            host_stop,
        } = result;
        if let Some(reply) = host_stop {
            let _ = reply.send(stop_for_host(&db, &session, &mut acp, &mut background).await);
            return;
        }
        own = follow;
        if prompt.is_some() {
            let anchor = anchor.map(|item| (native_id.clone(), item));
            checkpoints.turn_settled(&turn, snapshot, anchor).await;
        }
        failed = matches!(outcome, TextTurnOutcome::Failed(_)) && !ending.alive;
        let why = match &outcome {
            TextTurnOutcome::Failed(error) => Why::of(error, limit.as_ref()),
            _ => None,
        };
        if matches!(outcome, TextTurnOutcome::Completed) {
            prompts.tried.clear();
        }
        if let Some(limit) = limit.filter(|_| !failed) {
            ending.session = prompts.limited(limit);
        }
        if failed || close.is_some() {
            let status = if failed { "failed" } else { "stopped" };
            background.end(&acp, status).await;
        }
        ending.waiting = !background.approvals.is_empty();
        let handle = session.clone();
        let turn_to_finish = turn.clone();
        let finished = write(db.clone(), move |j| {
            j.finish_turn(&handle, &turn_to_finish, now(), outcome, ending)
        })
        .await;
        match finished {
            Ok(v) => publish(&events, v),
            Err(_) => {
                failed = true;
            }
        }
        if let Some((user, reply)) = close {
            prompts.discard_all(&db, &session, &events).await;
            let handle = session.clone();
            let closed = write(db.clone(), move |j| j.close(&handle, now(), user)).await;
            let _ = reply.send(acp.close().await.and(closed).map(|()| Value::Null));
            return;
        }
        if failed {
            break;
        }
        // Background work goes on through a provider's error, and a move would end it.
        if let Some(why) = why.filter(|why| *why != Why::Error || background.idle()) {
            prompts.moving = mover.leave(why, &prompts);
        }
    }
    prompts.discard_all(&db, &session, &events).await;
    background.end(&acp, "failed").await;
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
    let _ = acp.close().await;
}

/// The host stops: the journal is left as the next start would settle it, with what the agent and
/// its sub-agents said so far. The queue stays for the chat that resumes this one.
async fn stop_for_host(
    db: &Path,
    session: &Arc<Session>,
    acp: &mut AcpStdio,
    background: &mut Background,
) -> Result<Value> {
    background.end(acp, "stopped").await;
    let id = session.id.clone();
    // First, since an agent may take all its time to end.
    let settled = write(db.to_path_buf(), move |j| j.settle_one(&id, now())).await;
    acp.close().await.and(settled).map(|()| Value::Null)
}

async fn write_steered(
    db: &Path,
    session: &Arc<Session>,
    events: &broadcast::Sender<Value>,
    turn: &str,
    prompt: &QueuedPrompt,
) -> Result<()> {
    let (handle, turn, prompt) = (session.clone(), turn.to_owned(), prompt.clone());
    let durable = write(db.to_path_buf(), move |j| {
        j.write_steered(&handle, &turn, now(), &prompt)
    })
    .await?;
    publish(events, durable);
    Ok(())
}

/// `steerQueued`: the running turn takes this queued prompt, or stops so that it runs next.
/// `true` when the turn must stop.
#[expect(
    clippy::too_many_arguments,
    reason = "One queue change uses the turn's queue, journal and event channel"
)]
async fn steer_queued(
    id: String,
    turn: &str,
    prompts: &mut Prompts,
    steers: &mut std::collections::VecDeque<Steer>,
    ahead: &mut HashSet<String>,
    db: &Path,
    session: &Arc<Session>,
    events: &broadcast::Sender<Value>,
) -> Result<bool> {
    let op = QueueOp::Steer(id.clone());
    prompts.apply(op, db, session, events).await?;
    if prompts.steers
        && let Some(prompt) = prompts.queue.front().cloned()
    {
        write_steered(db, session, events, turn, &prompt).await?;
        prompts.queue.pop_front();
        steers.push_back(Steer {
            prompt,
            selected: true,
        });
        return Ok(false);
    }
    ahead.insert(id);
    Ok(true)
}

/// Asks the agent to stop its turn. A question still open has no one to answer it.
async fn stop_turn(acp: &AcpStdio, background: &mut Background, own: Option<&str>) -> Result<()> {
    background.drop_turn_approvals(acp).await;
    let native_id = &background.native_id;
    // `session/cancel` would also stop the chat's background work.
    if let Some(task) = own {
        let params = json!({"sessionId":native_id,"asyncTaskId":task});
        let answer = acp.request(STOP_TASK, params, CANCELLED).await;
        if answer.is_ok_and(|answer| answer["stopped"] == true) {
            return Ok(());
        }
    }
    acp.notify("session/cancel", json!({"sessionId":native_id}))
        .await
}

/// What the agent did with a message offered to its running turn.
#[derive(Clone, Copy, PartialEq)]
enum Offered {
    Taken,
    Refused,
    /// The turn had ended, so the agent runs the message by itself, as codex-acp does. No answer
    /// tells when that turn ends, so it is stopped and the message runs as a turn of its own.
    Running,
}

/// Stops a turn the agent started by itself and drops what it still says.
async fn stop_own_turn(
    acp: &AcpStdio,
    background: &mut Background,
    notifications: &mut broadcast::Receiver<Arc<Value>>,
) {
    let stopped = json!({"sessionId":background.native_id});
    if acp.notify("session/cancel", stopped).await.is_err() {
        return;
    }
    let until_quiet = async {
        while let Ok(Ok(frame)) = tokio::time::timeout(QUIET, notifications.recv()).await {
            if !background.take_at_end(acp, &frame).await
                && frame["method"].as_str().is_some_and(asks_a_person)
            {
                let _ = acp.dismiss(&frame).await;
            }
        }
    };
    let _ = tokio::time::timeout(CANCELLED, until_quiet).await;
}

/// Offers a message to the running turn, and waits for the agent's word while the turn runs.
#[expect(
    clippy::too_many_arguments,
    reason = "One steered message uses the turn's agent, journal and event channel"
)]
async fn offer(
    acp: &AcpStdio,
    native_id: &str,
    content: Vec<Value>,
    sending: &Sending,
    db: &Path,
    session: &Arc<Session>,
    events: &broadcast::Sender<Value>,
    turn: &str,
) -> Offered {
    let (blocks, dropped) = prompt_blocks(&content, sending).await;
    let answer = acp
        .request(
            "_session/steering",
            json!({"sessionId":native_id,"prompt":blocks,
                "_meta":{"steering":{"idleBehavior":"promptRequired"}}}),
            PROMPT,
        )
        .await;
    let outcome = answer.map_or(Value::Null, |answer| answer["outcome"].clone());
    match outcome.as_str() {
        Some("injected") => {
            if !dropped.is_empty() {
                note_dropped(db, session, events, turn, &dropped).await;
            }
            Offered::Taken
        }
        Some("startedNewTurn") => Offered::Running,
        _ => Offered::Refused,
    }
}

struct TurnResult {
    outcome: TextTurnOutcome,
    ending: TurnEnding,
    /// The account's usage limit, when that is why the turn failed.
    limit: Option<Value>,
    close: Option<(bool, Reply)>,
    /// The host stops, so the turn is settled with the chat and not on its own.
    host_stop: Option<Reply>,
    /// The turn's first tool call, which finds the turn again after a resume.
    anchor: Option<String>,
    /// The agent's task for a turn it started by itself as this one ended.
    follow: Option<String>,
}

/// A failed turn as Node's `turnError` reports it: the agent's words, why, and its stderr.
async fn turn_error(acp: &AcpStdio, error: &anyhow::Error, login: Option<&str>) -> TurnError {
    // An agent that answered before it exited failed for the reason it gave, as in Node.
    let exited = acp.exited() && error.downcast_ref::<RpcError>().is_none();
    let message = if exited {
        "acp agent closed".to_owned()
    } else {
        error.to_string()
    };
    let code = error.downcast_ref::<RpcError>().and_then(|rpc| rpc.code);
    let mut failure = TurnError::new(message, exited, code, acp.turn_stderr().await);
    if failure.kind == "auth" {
        failure.login_command = login.map(str::to_owned);
    }
    failure
}

#[expect(
    clippy::too_many_arguments,
    reason = "One native turn uses the actor's command and event channels"
)]
async fn drive_turn(
    acp: &AcpStdio,
    background: &mut Background,
    turn: &str,
    prompt: impl Future<Output = Vec<Value>>,
    // The agent's task for a turn it started by itself. Such a turn has no prompt to answer: it
    // ends with its task.
    own: Option<String>,
    notifications: &mut broadcast::Receiver<Arc<Value>>,
    commands: &mut mpsc::Receiver<Work>,
    prompts: &mut Prompts,
    sending: &Sending,
    idle: Duration,
    login: Option<&str>,
) -> TurnResult {
    let (db, session, events) = (
        &background.db.clone(),
        &background.session.clone(),
        &background.events.clone(),
    );
    let native_id = background.native_id.clone();
    let native_id = native_id.as_str();
    let mut stream = background.stream(turn);
    stream.context = prompts.context.clone();
    stream.quota_notices = prompts.quota_notices;
    acp.begin_turn_stderr();
    tokio::pin!(prompt);
    // Absent until the prompt is ready, so a stop before then sends the agent nothing.
    let mut request = None;
    let mut close = None;
    let mut host_stop = None;
    let mut cancel = false;
    let mut follow = None;
    let mut deadline = Box::pin(tokio::time::sleep(idle));
    let (mut alive, mut notice, mut usage) = (false, None, serde_json::Map::new());
    // Messages for this turn, offered to the agent one at a time, and the queued prompts that
    // stay ahead of one it does not take.
    let mut steers: std::collections::VecDeque<Steer> = std::collections::VecDeque::new();
    let mut ahead: HashSet<String> = HashSet::new();
    let mut offered = None;
    let outcome = loop {
        // Claude aborts a running compaction when a message arrives, so messages wait for it.
        while offered.is_none()
            && (cancel || ((request.is_some() || own.is_some()) && !stream.compacting()))
            && let Some(next) = steers.pop_front()
        {
            if !cancel && (next.selected || (prompts.queue.is_empty() && !prompts.paused)) {
                let content = next.prompt.content.clone();
                let offer = offer(acp, native_id, content, sending, db, session, events, turn);
                offered = Some((next, Box::pin(offer)));
            } else {
                prompts
                    .fall_back(next, &mut ahead, db, session, events)
                    .await;
            }
        }
        tokio::select! {
            // A finished turn ends before a cancel or steer that arrived with its answer is taken.
            biased;
            blocks = &mut prompt, if request.is_none() && own.is_none() => {
                request = Some(Box::pin(acp.request(
                    "session/prompt",
                    json!({"sessionId":native_id,"prompt":blocks}),
                    PROMPT,
                )));
                deadline.as_mut().reset(tokio::time::Instant::now()+idle);
            }
            answer = async {
                match request.as_mut() {
                    Some(request) => request.await,
                    None => std::future::pending().await,
                }
            } => {
                let mut drained = Ok(());
                loop {
                    match notifications.try_recv() {
                        Ok(frame) => {
                            follow = background::own_turn(&frame,native_id);
                            if follow.is_some() {break}
                            let result = if background.take_at_end(acp,&frame).await {
                                Ok(())
                            } else if frame["method"].as_str().is_some_and(asks_a_person) {
                                acp.dismiss(&frame).await
                            } else {stream.update(&frame).await};
                            if let Err(e)=result {drained=Err(e);break}
                        },
                        Err(broadcast::error::TryRecvError::Lagged(_)) => {
                            drained=Err(anyhow::anyhow!("Native ACP update stream lagged"));break;
                        }
                        Err(_) => break,
                    }
                }
                // An answer, even an error, means the agent is ready for the next prompt.
                alive = answer.as_ref().map_or_else(|e| e.is::<RpcError>(), |_| true);
                break match answer.and_then(|v| drained.map(|()|v)) {
                    Ok(v) => {
                        let stopped = cancel || v["stopReason"]=="cancelled";
                        if !stopped && v["stopReason"]=="refusal" {
                            notice = Some("The agent declined to continue.".to_owned());
                        }
                        usage = stream.usage(&v);
                        let refused = stream.quota_notice().filter(|_| !stopped);
                        if let Some((words, limit)) = refused {
                            stream.refused = Some(limit);
                            Err(anyhow::anyhow!(words))
                        } else {
                            Ok(if stopped {TextTurnOutcome::Interrupted} else {TextTurnOutcome::Completed})
                        }
                    }
                    Err(e) => Err(e),
                };
            }
            frame=notifications.recv()=>{
                if let Ok(v)=&frame && !cancel && background.knows(&v["params"]["sessionId"]) {
                    deadline.as_mut().reset(tokio::time::Instant::now()+idle);
                }
                match frame {
                    Ok(v) if v["method"].as_str().is_some_and(asks_a_person) => {
                        let raised = if cancel {Ok(false)} else {background.raise(&v).await};
                        match raised {
                            Ok(true) => {}
                            Ok(false) => if acp.dismiss(&v).await.is_err() {
                                break Err(anyhow::anyhow!("Permission could not be cancelled"));
                            },
                            Err(_) => {
                                let _=acp.dismiss(&v).await;
                                break Err(anyhow::anyhow!("Permission could not be recorded"));
                            }
                        }
                    }
                    Ok(v) if v["method"]=="$/cancel_request" => {
                        background.withdraw(&v["params"]["requestId"]).await;
                        if !cancel {deadline.as_mut().reset(tokio::time::Instant::now()+idle);}
                    }
                    Ok(v) if let Some(state)=own.as_deref().and_then(|task|background::ended(&v,task)).map(str::to_owned) => {
                        alive=true;
                        usage=stream.usage(&Value::Null);
                        break Ok(if cancel || state=="cancelled" {TextTurnOutcome::Interrupted} else {TextTurnOutcome::Completed});
                    }
                    Ok(v) if background.take(acp,&v).await => {
                        // What the agent says next follows the sub-agent it started.
                        if v["params"]["update"]["sessionUpdate"]=="subagent_spawned"
                            && let Err(e)=stream.close().await {break Err(e);}
                    }
                    Ok(v)=>if let Err(e)=stream.update(&v).await {break Err(e);},
                    Err(_)=>break Err(anyhow::anyhow!("Native ACP update stream interrupted")),
                }
            }
            taken = async {
                match offered.as_mut() {
                    Some((_, offer)) => offer.await,
                    None => std::future::pending().await,
                }
            } => {
                let Some((steer, _)) = offered.take() else {continue};
                if taken==Offered::Taken {continue;}
                let stop = (steer.selected || taken==Offered::Running) && !cancel;
                prompts.fall_back(steer,&mut ahead,db,session,events).await;
                if stop {
                    cancel=true;
                    let stopped=stop_turn(acp,background,own.as_deref()).await;
                    deadline.as_mut().reset(tokio::time::Instant::now()+CANCELLED);
                    if stopped.is_err() {
                        break Err(anyhow::anyhow!("Native ACP cancellation failed"));
                    }
                }
            }
            work=commands.recv()=>{
                let (send_cancel,response) = match work {
                    Some(Work::Prompt{command,prompt,steer,reply})=>{
                        let steer = steer.as_deref()==Some(turn) && !cancel
                            && !prompts.accepted.contains_key(&command);
                        if steer && prompts.steers && prompts.queue.is_empty() {
                            let pending=steers.len()+usize::from(offered.is_some());
                            let sent=async {
                                prompts.check_room(pending)?;
                                write_steered(db,session,events,turn,&prompt).await?;
                                Ok(prompt)
                            }.await;
                            let _=reply.send(sent.map(|prompt| {
                                let result=json!({"itemId":prompt.item,"queued":false});
                                prompts.accepted.insert(command,result.clone());
                                steers.push_back(Steer{prompt,selected:false});
                                result
                            }));
                            continue;
                        }
                        let queued=prompts.enqueue(db,session,events,command,prompt).await;
                        let item=queued.as_ref().ok().filter(|_|steer)
                            .and_then(|result|result["itemId"].as_str()).map(str::to_owned);
                        let _=reply.send(queued);
                        let Some(id)=item else {continue};
                        let steered=steer_queued(id,turn,prompts,&mut steers,&mut ahead,db,session,events).await;
                        (steered.unwrap_or(false),None)
                    }
                    Some(Work::Queue{op:QueueOp::Steer(id),reply}) if !cancel=>{
                        match steer_queued(id,turn,prompts,&mut steers,&mut ahead,db,session,events).await {
                            Ok(stop)=>(stop,Some(reply)),
                            Err(e)=>{let _=reply.send(Err(e));continue;}
                        }
                    }
                    Some(Work::Queue{op,reply})=>{
                        let picked=if let QueueOp::Steer(id)=&op {Some(id.clone())} else {None};
                        let applied=prompts.apply(op,db,session,events).await;
                        if applied.is_ok() {ahead.extend(picked);}
                        let _=reply.send(applied);
                        continue;
                    }
                    // shortcut: settings change between turns only; send them alongside the turn if the desktop needs it.
                    Some(Work::Config{reply,..})=>{let _=reply.send(Err(anyhow::anyhow!("Change settings when the turn ends")));continue;}
                    // A running turn means no limit holds the chat.
                    Some(Work::Limit{reply,..})=>{let _=reply.send(Ok(Value::Null));continue;}
                    Some(Work::Cancel{turn:expected,pause,reply}) if expected==turn=>{
                        if pause && !(prompts.queue.is_empty() && steers.is_empty() && offered.is_none()) {
                            let _=prompts.set_paused(true,db,session,events).await;
                        }
                        (!cancel,Some(reply))
                    }
                    Some(Work::Cancel{reply,..})=>{let _=reply.send(Err(anyhow::anyhow!("Turn is not active")));continue;}
                    Some(Work::Notice{turn,item})=>{note_review(db,session,events,turn,item).await;continue;}
                    // The chat works here again, so it does not go.
                    Some(Work::HandOver{..}|Work::Stay{..})=>{prompts.moving=false;continue;}
                    Some(Work::Rest{reply,..})=>{let _=reply.send(false);continue;}
                    Some(Work::Approval{id,decision,reply})=>{
                        let (answer,lost)=background.answer(acp,&id,decision).await;
                        let _=reply.send(answer);
                        if lost {break Err(anyhow::anyhow!("Permission response failed"));}
                        if !cancel {deadline.as_mut().reset(tokio::time::Instant::now()+idle);}
                        continue;
                    }
                    Some(Work::Close{user,reply}) if close.is_none()=>{close=Some((user,reply));(!cancel,None)}
                    Some(Work::Close{reply,..})=>{let _=reply.send(Err(anyhow::anyhow!("Close already requested")));continue;}
                    Some(Work::HostStop{reply})=>{host_stop=Some(reply);break Ok(TextTurnOutcome::Interrupted);}
                    None=>break Ok(TextTurnOutcome::Interrupted),
                };
                if request.is_none() && own.is_none() && (send_cancel || cancel) {
                    if let Some(response)=response {let _=response.send(Ok(Value::Null));}
                    alive=true;
                    break Ok(TextTurnOutcome::Interrupted);
                }
                let result=if send_cancel {
                    cancel=true;
                    let stopped=stop_turn(acp,background,own.as_deref()).await;
                    deadline.as_mut().reset(tokio::time::Instant::now()+CANCELLED);
                    stopped
                } else {Ok(())};
                let ok=result.is_ok();
                if let Some(response)=response {let _=response.send(result.map(|()|Value::Null));}
                if !ok {break Err(anyhow::anyhow!("Native ACP cancellation failed"));}
            }
            // The agent says nothing while a tool, a sub-agent or a compaction runs, or a person decides.
            _=&mut deadline, if cancel || !(own.is_some() || stream.busy() || background.busy()) => {
                if own.is_some() {
                    alive=true;
                    break Ok(TextTurnOutcome::Interrupted);
                }
                break Err(anyhow::anyhow!("Native ACP turn timed out"));
            }
        }
    };
    // The turn ended first: what the agent does not take now waits for the next one.
    if let Some((steer, offer)) = offered {
        let wait = if host_stop.is_some() {
            Duration::ZERO
        } else {
            CANCELLED
        };
        let offered = tokio::time::timeout(wait, offer).await;
        // One it has not answered could still start, unless its agent is stopped next.
        if host_stop.is_none() && !matches!(offered, Ok(Offered::Taken | Offered::Refused)) {
            stop_own_turn(acp, background, notifications).await;
        }
        if !matches!(offered, Ok(Offered::Taken)) {
            prompts
                .fall_back(steer, &mut ahead, db, session, events)
                .await;
        }
    }
    for steer in steers {
        prompts
            .fall_back(steer, &mut ahead, db, session, events)
            .await;
    }
    if host_stop.is_some() {
        if let Err(error) = stream.close().await {
            eprintln!("[native-chat] could not keep a reply as the host stops: {error:#}");
        }
        return TurnResult {
            outcome: TextTurnOutcome::Interrupted,
            ending: TurnEnding::default(),
            limit: None,
            close,
            host_stop,
            anchor: None,
            follow: None,
        };
    }
    let mut limit = None;
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(error) => {
            let mut failure = turn_error(acp, &error, login).await;
            // Only the agent's own answer can be a refusal; a timeout or a crash is not one.
            limit = stream.limit(&failure.message).filter(|_| alive);
            if limit.is_some() {
                failure.kind = "usage_limit";
            }
            if usage.is_empty() {
                usage = stream.usage(&Value::Null);
            }
            TextTurnOutcome::Failed(failure)
        }
    };
    background.drop_turn_approvals(acp).await;
    // A tool call the agent left running ends with its turn.
    let settled = match &outcome {
        TextTurnOutcome::Completed => None,
        TextTurnOutcome::Interrupted => Some("canceled"),
        TextTurnOutcome::Failed(_) => Some("failed"),
    };
    if let Some(status) = settled {
        stream.settle_tools(status).await;
    }
    let _ = stream.end_compactions().await;
    // Only a reply is left for the turn's end to settle; open thinking is written here.
    if stream.open && stream.kind == "reasoning" && stream.close().await.is_err() {
        // Never hand a thought's ID to the reply writer, even when its last write failed.
        stream.open = false;
        stream.kind = "agent_message";
        stream.segment += 1;
        stream.reply.clear();
    }
    prompts.context = std::mem::take(&mut stream.context);
    let anchor = stream.anchor.take();
    let ending = TurnEnding {
        item: stream.reply_id(),
        started: stream.open.then_some(stream.started),
        message: stream.message.take(),
        text: std::mem::take(&mut stream.reply),
        alive: alive && !acp.exited(),
        usage,
        notice,
        waiting: false,
        session: serde_json::Map::new(),
    };
    background.finished_turn(stream, matches!(outcome, TextTurnOutcome::Completed));
    TurnResult {
        follow,
        anchor,
        outcome,
        ending,
        limit,
        close,
        host_stop: None,
    }
}

/// What a turn has streamed: the reply segment text goes into, and the tool calls. A tool call
/// ends the open segment, so text after it is a new message, as Node's session stream does.
struct TurnStream {
    db: PathBuf,
    session: Arc<Session>,
    events: broadcast::Sender<Value>,
    native_id: String,
    turn: String,
    /// The item of the sub-agent whose stream this is.
    child: Option<String>,
    /// It can stream while its turn does not run.
    late: bool,
    /// Goes before the IDs a sub-agent's items would share with the chat's own.
    prefix: String,
    reply: String,
    /// Reply and thinking text across all segments, each bounded by `MAX_TEXT`.
    total: usize,
    thought: usize,
    segment: usize,
    /// Whether the segment has its item, which its first text opens, as in Node's stream.
    open: bool,
    /// `agent_message` or `reasoning`: a change of kind starts a new segment.
    kind: &'static str,
    /// The agent's own ID for what the segment says, when it sends one.
    message: Option<String>,
    started: i64,
    tools: HashMap<String, Value>,
    /// The first tool call's item.
    anchor: Option<String>,
    /// The notice of each compaction. One without `completedAtMs` still runs.
    compactions: HashMap<String, Value>,
    /// When each plan item first appeared, which its later versions keep.
    plans: HashMap<String, i64>,
    /// Claude's last word on the account's window, and the model it was about.
    refused: Option<serde_json::Map<String, Value>>,
    model: Option<String>,
    /// `sessionUsage`: how full the context is, and the session's cost.
    context: serde_json::Map<String, Value>,
    /// A reply states a usage limit, as Codex does before it fails the turn.
    says_limit: bool,
    /// The quota notice the last closed reply segment ended in, when the agent states one so.
    quota: Option<(String, serde_json::Map<String, Value>)>,
    quota_notices: bool,
    /// The items of a replayed turn, which are kept here instead of written.
    replay: Option<Vec<Value>>,
}

impl TurnStream {
    fn new(
        db: &Path,
        session: &Arc<Session>,
        events: &broadcast::Sender<Value>,
        native_id: &str,
        turn: &str,
    ) -> Self {
        Self {
            db: db.to_owned(),
            session: session.clone(),
            events: events.clone(),
            native_id: native_id.to_owned(),
            turn: turn.to_owned(),
            child: None,
            late: false,
            prefix: String::new(),
            reply: String::new(),
            total: 0,
            thought: 0,
            segment: 0,
            open: false,
            kind: "agent_message",
            message: None,
            started: now(),
            tools: HashMap::new(),
            anchor: None,
            compactions: HashMap::new(),
            plans: HashMap::new(),
            refused: None,
            model: None,
            context: serde_json::Map::new(),
            says_limit: false,
            quota: None,
            quota_notices: false,
            replay: None,
        }
    }

    /// Makes this the stream of a sub-agent, under its item.
    fn belongs_to(&mut self, child: &str) {
        self.child = Some(format!("subagent:{child}"));
        self.late = true;
        self.prefix = format!("sub:{child}:");
    }

    /// A tool still runs, or the agent compacts: it may say nothing for long.
    fn busy(&self) -> bool {
        self.compacting() || self.tools.values().any(|tool| tool["status"] == "running")
    }

    /// Ends the tool calls the agent left running.
    async fn settle_tools(&mut self, status: &str) {
        let mut tools = std::mem::take(&mut self.tools);
        for tool in tools.values_mut().filter(|t| t["status"] == "running") {
            tool["status"] = json!(status);
            tool["completedAtMs"] = json!(now());
            let _ = self.record(tool.clone()).await;
        }
        self.tools = tools;
    }

    fn reply_id(&self) -> String {
        let id = match (self.kind, self.segment) {
            ("user_message", n) => format!("told:{}:{n}", self.turn),
            ("reasoning", n) => format!("reasoning:{}:{n}", self.turn),
            (_, 0) => format!("reply:{}", self.turn),
            (_, n) => format!("reply:{}:{n}", self.turn),
        };
        format!("{}{id}", self.prefix)
    }

    /// Ends the open segment, as Node's `flush`: the next text, tool, plan or notice follows it.
    async fn close(&mut self) -> Result<()> {
        if self.open {
            if self.kind == "agent_message" {
                self.quota = self.quota_notice();
            }
            self.says_limit |=
                self.kind == "agent_message" && crate::usage_limit::is_limit_message(&self.reply);
            let mut closed = json!({"id":self.reply_id(),"kind":self.kind,"startedAtMs":self.started,"completedAtMs":now()});
            if self.kind == "user_message" {
                closed["content"] = json!([{"type":"text","text":self.reply}]);
            } else {
                closed["text"] = json!(self.reply);
            }
            if let Some(message) = self.message.take()
                && self.kind == "agent_message"
            {
                closed["agentMessageId"] = json!(message);
            }
            self.record(closed).await?;
            self.segment += 1;
            self.reply.clear();
            self.open = false;
        }
        self.kind = "agent_message";
        Ok(())
    }

    /// `message` is the agent's own ID for what it is saying; a new one starts a new segment.
    async fn append(
        &mut self,
        kind: &'static str,
        text: &str,
        message: Option<&str>,
    ) -> Result<()> {
        // The reply is bounded; thinking past the same size is left out rather than failing.
        let spent = if kind == "reasoning" {
            &mut self.thought
        } else {
            &mut self.total
        };
        if kind == "reasoning" && *spent + text.len() > MAX_TEXT {
            return Ok(());
        }
        ensure!(
            *spent + text.len() <= MAX_TEXT,
            "Native response exceeded size limit"
        );
        *spent += text.len();
        if self.open && (self.kind != kind || self.message.as_deref() != message) {
            self.close().await?;
        }
        if !self.open {
            self.kind = kind;
            self.message = message.map(str::to_owned);
            self.started = now();
            if kind != "user_message" {
                let opened =
                    json!({"id":self.reply_id(),"kind":kind,"text":"","startedAtMs":self.started});
                self.record(opened).await?;
            }
            self.open = true;
        }
        self.reply.push_str(text);
        if kind != "user_message" {
            let mut delta = json!({"type":"text","itemId":self.reply_id(),"append":text});
            if let Some(child) = &self.child {
                delta["parentItemId"] = json!(child);
            }
            let _ = self
                .events
                .send(json!({"v":1,"sessionId":self.session.id,"ts":now(),"delta":delta}));
        }
        Ok(())
    }

    /// The quota notice the agent's last text ends in: the open segment, else the one before it.
    fn quota_notice(&self) -> Option<(String, serde_json::Map<String, Value>)> {
        if !self.quota_notices {
            return None;
        }
        if self.open && self.kind == "agent_message" {
            crate::usage_limit::quota_notice(&self.reply, now())
        } else {
            self.quota.clone()
        }
    }

    /// `recordSessionUsage`.
    async fn note_context(&mut self, update: &Value) -> Result<()> {
        let mut context = self.context.clone();
        let cost = &update["cost"];
        for (key, value) in [
            ("contextUsed", &update["used"]),
            ("contextSize", &update["size"]),
            ("costUsd", &cost["amount"]),
        ] {
            let known = key != "costUsd" || cost["currency"] == "USD";
            let least = if key == "contextSize" {
                f64::MIN_POSITIVE
            } else {
                0.0
            };
            if known && value.as_f64().is_some_and(|number| number >= least) {
                context.insert(key.into(), value.clone());
            }
        }
        if context == self.context {
            return Ok(());
        }
        self.context = context;
        if self.replay.is_some()
            || !(self.context.contains_key("contextUsed")
                && self.context.contains_key("contextSize"))
        {
            return Ok(());
        }
        let (handle, turn) = (self.session.clone(), self.turn.to_owned());
        let usage = Value::Object(self.context.clone());
        let durable = write(self.db.clone(), move |j| {
            j.note_session_usage(&handle, &turn, now(), &usage)
        })
        .await?;
        publish(&self.events, durable);
        Ok(())
    }

    /// The finished turn's `sessionUsage`, and `usage` from the prompt's answer.
    fn usage(&self, answer: &Value) -> serde_json::Map<String, Value> {
        let mut fields = serde_json::Map::new();
        let full =
            self.context.contains_key("contextUsed") && self.context.contains_key("contextSize");
        if full {
            fields.insert("sessionUsage".into(), Value::Object(self.context.clone()));
        }
        let spent = &answer["usage"];
        if spent["inputTokens"].is_u64() && spent["outputTokens"].is_u64() {
            let mut usage = json!({
                "inputTokens":spent["inputTokens"],"outputTokens":spent["outputTokens"],
                "cachedInputTokens":spent["cachedReadTokens"].as_u64().unwrap_or(0)
            });
            if full {
                usage["contextUsed"] = self.context["contextUsed"].clone();
                usage["contextSize"] = self.context["contextSize"].clone();
            }
            fields.insert("usage".into(), usage);
        }
        fields
    }

    /// `usageLimitFrom` and the limit texts other agents use, for a turn that failed.
    fn limit(&mut self, message: &str) -> Option<Value> {
        let says = self.says_limit
            || crate::usage_limit::is_limit_message(&self.reply)
            || crate::usage_limit::is_limit_message(message);
        let refused = self.refused.take();
        if refused.is_none() && !says {
            return None;
        }
        let mut limit = refused.unwrap_or_default();
        limit.insert("hitAtMs".into(), json!(now()));
        if let Some(model) = &self.model {
            limit.insert("model".into(), json!(model));
        }
        Some(Value::Object(limit))
    }

    fn compacting(&self) -> bool {
        self.compactions
            .values()
            .any(|notice| notice["completedAtMs"].is_null())
    }

    /// `setCompaction`.
    async fn note_compaction(&mut self, id: &str, status: &str, error: Option<&str>) -> Result<()> {
        let text = match status {
            "in_progress" => "Compacting conversation history",
            "completed" => "Conversation history was compacted",
            "cancelled" => "Conversation history compaction was canceled",
            "failed" => "Could not compact conversation history",
            _ => return Ok(()),
        };
        let text = match error.filter(|_| status == "failed") {
            Some(error) => format!("{text}: {error}"),
            None => text.to_owned(),
        };
        self.close().await?;
        let prior = self.compactions.get(id).unwrap_or(&Value::Null);
        let mut notice = json!({
            "id":format!("{}compaction:{id}", self.prefix),"kind":"notice",
            "noticeKind":if status == "failed" {"error"} else {"compaction"},
            "startedAtMs":prior["startedAtMs"].as_i64().unwrap_or_else(now),"text":text
        });
        if status != "in_progress" {
            notice["completedAtMs"] = json!(prior["completedAtMs"].as_i64().unwrap_or_else(now));
        }
        self.compactions.insert(id.to_owned(), notice.clone());
        self.record(notice).await
    }

    /// Claude leaves a compaction it did not finish `in_progress` at the turn's end.
    async fn end_compactions(&mut self) -> Result<()> {
        let running: Vec<String> = self
            .compactions
            .iter()
            .filter(|(_, notice)| notice["completedAtMs"].is_null())
            .map(|(id, _)| id.clone())
            .collect();
        for id in running {
            self.note_compaction(&id, "cancelled", None).await?;
        }
        Ok(())
    }

    async fn record(&mut self, mut item: Value) -> Result<()> {
        if let Some(child) = &self.child {
            item["parentItemId"] = json!(child);
        }
        if let Some(items) = &mut self.replay {
            match items.iter_mut().rev().find(|old| old["id"] == item["id"]) {
                Some(old) => *old = item,
                None => items.push(item),
            }
            return Ok(());
        }
        let (handle, turn) = (self.session.clone(), self.turn.clone());
        let late = self.late;
        let durable = write(self.db.clone(), move |j| {
            if late {
                j.record_late(&handle, &turn, item, now())
            } else {
                j.record_item(&handle, &turn, item, now())
            }
        })
        .await?;
        publish(&self.events, durable);
        Ok(())
    }

    async fn update(&mut self, frame: &Value) -> Result<()> {
        let params = &frame["params"];
        if frame["method"] != "session/update" || params["sessionId"] != self.native_id {
            return Ok(());
        }
        let main = self.child.is_none();
        if let Some(patch) = session_patch(frame, &self.native_id) {
            if main {
                let _ = record_patch(&self.db, &self.session, &self.events, patch, None).await;
            }
            return Ok(());
        }
        let update = &params["update"];
        match update["sessionUpdate"].as_str() {
            Some("usage_update") if !self.late => {
                let meta = &update["_meta"];
                if meta["_claude/rateLimit"].is_object() {
                    self.refused = crate::usage_limit::refused_window(&meta["_claude/rateLimit"]);
                }
                if let Some(model) = meta["_claude/model"].as_str() {
                    self.model = Some(model.to_owned());
                }
                self.note_context(update).await?;
            }
            // The chat's own prompts are written when they are sent.
            Some("user_message_chunk") if main => {}
            Some(
                variant @ ("agent_message_chunk" | "agent_thought_chunk" | "user_message_chunk"),
            ) => {
                if let Some(text) = update["content"]["text"]
                    .as_str()
                    .filter(|t| update["content"]["type"] == "text" && !t.is_empty())
                {
                    let kind = match variant {
                        "agent_thought_chunk" => "reasoning",
                        "user_message_chunk" => "user_message",
                        _ => "agent_message",
                    };
                    self.append(kind, text, bounded(update["messageId"].as_str()))
                        .await?;
                }
            }
            Some("plan") => {
                let Some(entries) = plan_entries(&update["entries"]) else {
                    return Ok(());
                };
                self.close().await?;
                let id = format!("{}plan:{}", self.prefix, self.turn);
                let started = self.plans.get(&id).copied().unwrap_or_else(now);
                self.plans.insert(id.clone(), started);
                self.record(json!({"id":id,"kind":"plan","startedAtMs":started,"entries":entries}))
                    .await?;
            }
            Some("plan_update") => {
                let (Some(plan), Some(entries)) = (
                    bounded(update["plan"]["planId"].as_str()),
                    plan_entries(&update["plan"]["entries"]),
                ) else {
                    return Ok(());
                };
                self.close().await?;
                let id = format!("{}plan:{}:{plan}", self.prefix, self.turn);
                let started = self.plans.get(&id).copied().unwrap_or_else(now);
                self.plans.insert(id.clone(), started);
                self.record(json!({"id":id,"kind":"plan","startedAtMs":started,"entries":entries}))
                    .await?;
            }
            Some("notice") => {
                let (Some(title), true) = (
                    bounded(update["title"].as_str()),
                    update["severity"].is_string(),
                ) else {
                    return Ok(());
                };
                self.close().await?;
                let text = match clipped(update["description"].as_str(), 16 * 1024) {
                    Some(detail) => format!("{title}: {detail}"),
                    None => title.to_owned(),
                };
                let kind = if update["severity"] == "error" {
                    "error"
                } else {
                    "info"
                };
                let at = now();
                let id = format!(
                    "notice:{}",
                    crate::js::random_uuid().context("could not mint notice ID")?
                );
                self.record(json!({"id":id,"kind":"notice","noticeKind":kind,"startedAtMs":at,"completedAtMs":at,"text":text}))
                    .await?;
            }
            Some("compaction_update") => {
                if let (Some(id), Some(status)) = (
                    bounded(update["compactionId"].as_str()),
                    update["status"].as_str(),
                ) {
                    let error = clipped(update["error"].as_str(), 16 * 1024);
                    self.note_compaction(id, status, error).await?;
                }
            }
            Some("tool_call" | "tool_call_update") => {
                let Some(id) = update["toolCallId"]
                    .as_str()
                    .filter(|id| !id.is_empty() && id.len() <= 256)
                else {
                    return Ok(());
                };
                // The sub-agent has its own item, so the call that started it has none.
                if main
                    && !self.tools.contains_key(id)
                    && bounded(update["title"].as_str()).is_none()
                    && update["status"] != "failed"
                    && (update["_meta"]["jetbrains"]["air"]["subagent"] == true
                        || matches!(
                            update["_meta"]["claudeCode"]["toolName"].as_str(),
                            Some("Agent" | "Task")
                        ))
                {
                    return Ok(());
                }
                self.close().await?;
                let item_id = format!("{}{id}", self.prefix);
                let item = tool_item(&item_id, update, self.tools.get(id), now());
                self.anchor.get_or_insert_with(|| id.to_owned());
                self.tools.insert(id.to_owned(), item.clone());
                self.record(item).await?;
            }
            _ => {}
        }
        Ok(())
    }
}

/// `planEntryItems` behind Node's `acpPlanSchema`: every entry needs text content and a status,
/// or the whole plan is left out.
fn plan_entries(entries: &Value) -> Option<Vec<Value>> {
    entries
        .as_array()?
        .iter()
        .take(256)
        .map(|entry| {
            let content = entry["content"].as_str()?;
            let text = clipped(Some(content), 4096).unwrap_or_default();
            let status = match entry["status"].as_str()? {
                status @ ("in_progress" | "completed") => status,
                _ => "pending",
            };
            Some(json!({"text":text,"status":status}))
        })
        .collect()
}

/// `TOOL_KIND_BY_ACP`.
fn tool_kind(kind: &str) -> &'static str {
    match kind {
        "read" => "read",
        "edit" => "edit",
        "delete" => "delete",
        "move" => "move",
        "search" => "search",
        "execute" => "execute",
        "think" => "think",
        "fetch" => "fetch",
        _ => "other",
    }
}

/// `toolStatus`.
fn tool_status(status: &str) -> &'static str {
    match status {
        "completed" => "completed",
        "failed" => "failed",
        "cancelled" => "canceled",
        _ => "running",
    }
}

/// `mapToolBody` without attachments: text, file diffs, patches and terminals.
// shortcut: image and resource blocks are dropped; map them to attachments with image support.
fn tool_body(content: &Value) -> Vec<Value> {
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| match entry["type"].as_str()? {
            "content" if entry["content"]["type"] == "text" => Some(
                json!({"type":"text","text":entry["content"]["text"].as_str().unwrap_or_default()}),
            ),
            "diff" => match (entry["path"].as_str(), entry["newText"].as_str()) {
                (Some(path), Some(new)) => {
                    let mut diff = json!({"type":"diff","path":path,"oldText":entry["oldText"].as_str(),"newText":new});
                    if entry["_meta"]["kind"] == "delete" {
                        diff["deleted"] = json!(true);
                    }
                    Some(diff)
                }
                _ => {
                    let patch = entry["patch"]["text"].as_str().map(str::to_owned).or_else(|| {
                        let lines: Vec<String> = entry["changes"]
                            .as_array()?
                            .iter()
                            .filter_map(|c| {
                                Some(format!(
                                    "{} {}",
                                    c["operation"].as_str().unwrap_or("modify"),
                                    c["path"].as_str()?
                                ))
                            })
                            .collect();
                        Some(lines.join("\n"))
                    })?;
                    (!patch.is_empty()).then(|| json!({"type":"text","text":patch}))
                }
            },
            "terminal" => entry["terminalId"]
                .as_str()
                .map(|id| json!({"type":"text","text":format!("[terminal {id}]")})),
            _ => None,
        })
        .collect()
}

/// A label the journal keeps: at most 512 bytes, cut on a character boundary.
fn bounded(text: Option<&str>) -> Option<&str> {
    clipped(text, 512)
}

/// Non-empty text cut to `max` bytes on a character boundary.
fn clipped(text: Option<&str>, max: usize) -> Option<&str> {
    let text = text.filter(|t| !t.is_empty())?;
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    Some(&text[..end])
}

/// Node's `handleToolCall`: an update fills in what it names and keeps the rest of the call.
fn tool_item(id: &str, update: &Value, prior: Option<&Value>, now: i64) -> Value {
    let prior = prior.unwrap_or(&Value::Null);
    let kind = update["kind"].as_str();
    let status = update["status"].as_str();
    let mut item = json!({
        "id": id,
        "kind": "tool_call",
        "title": bounded(update["title"].as_str()).or(prior["title"].as_str()).unwrap_or("Tool call"),
        "toolKind": kind.map(tool_kind).or(prior["toolKind"].as_str()).unwrap_or("other"),
        "toolName": bounded(update["name"].as_str()).or(bounded(update["_meta"]["claudeCode"]["toolName"].as_str())).or(bounded(kind)).or(prior["toolName"].as_str()).unwrap_or("tool"),
        "status": status.map(tool_status).or(prior["status"].as_str()).unwrap_or("running"),
        "content": match update.get("content") {
            Some(content) => json!(tool_body(content)),
            None => prior.get("content").cloned().unwrap_or_else(|| json!([])),
        },
        "startedAtMs": prior["startedAtMs"].as_i64().unwrap_or(now),
    });
    if matches!(status, Some("completed" | "failed" | "cancelled")) {
        item["completedAtMs"] = json!(now);
    } else if let Some(done) = prior.get("completedAtMs") {
        item["completedAtMs"] = done.clone();
    }
    let locations = match update.get("locations") {
        Some(given) => given.as_array().filter(|l| !l.is_empty()).map(|_| given),
        None => prior.get("locations"),
    };
    if let Some(locations) = locations {
        item["locations"] = locations.clone();
    }
    for key in ["rawInput", "rawOutput"] {
        if let Some(value) = update.get(key).or_else(|| prior.get(key)) {
            item[key] = value.clone();
        }
    }
    // A journal row holds the whole call, so an outsized body is left out, as `bodyOmitted` says.
    if serde_json::to_string(&item).map_or(true, |text| text.len() > MAX_TEXT) {
        for key in ["rawInput", "rawOutput"] {
            if let Some(fields) = item.as_object_mut() {
                fields.remove(key);
            }
        }
        item["content"] = json!([]);
        item["bodyOmitted"] = json!(true);
    }
    item
}

fn option_kind(label: &str) -> &'static str {
    let label = label.to_ascii_lowercase();
    let first = label.split(|c: char| !c.is_ascii_alphanumeric()).next();
    if matches!(first, Some("deny" | "reject" | "no")) {
        "reject_once"
    } else if label.contains("always") || label.contains("session") {
        "allow_always"
    } else {
        "allow_once"
    }
}

struct Approval {
    request: Value,
    item: Value,
    /// The turn it is shown under, and the session of the sub-agent that asks.
    turn: String,
    child: Option<String>,
}

impl Approval {
    fn parse(frame: &Value, native: &str) -> Option<Self> {
        let params = &frame["params"];
        if !(frame["id"].is_string() || frame["id"].is_number()) {
            return None;
        }
        if frame["method"] == "elicitation/create" {
            return Self::question(frame, native);
        }
        if params["sessionId"] != native {
            return None;
        }
        let options = params["options"].as_array()?;
        if !(1..=16).contains(&options.len()) {
            return None;
        }
        let mut ids = HashSet::new();
        let mut choices = Vec::new();
        for option in options {
            let id = string(option, "optionId").ok()?;
            let label = string(option, "name").ok()?;
            // An agent may name no kind; the label tells it then (`optionKindFromLabel`).
            let kind = option["kind"]
                .as_str()
                .unwrap_or_else(|| option_kind(label));
            if !matches!(
                kind,
                "allow_once" | "allow_always" | "reject_once" | "reject_always"
            ) || !ids.insert(id)
            {
                return None;
            }
            choices.push(json!({"optionId":id,"label":label,"kind":kind}));
        }
        let text = |value: &Value| {
            value
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 512)
                .map(str::to_owned)
        };
        let title = text(&params["title"])
            .or_else(|| text(&params["toolCall"]["title"]))
            .unwrap_or_else(|| "Permission required".into());
        // As Node's `approvalPlacement`: the approval names the tool call that asked for it.
        let target = params["toolCall"]["toolCallId"]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= 256)
            .map(str::to_owned);
        let id = format!(
            "approval:{}",
            match &target {
                Some(tool) => tool.clone(),
                None => crate::js::random_uuid()?,
            }
        );
        let mut item = json!({"id":id,"kind":"approval_request","targetItemId":target,"title":title,"options":choices,"status":"pending","startedAtMs":now()});
        if let Some(detail) = params["description"]
            .as_str()
            .filter(|d| !d.is_empty() && *d != title && d.len() <= MAX_TEXT)
        {
            item["detail"] = json!([{"type":"text","text":detail}]);
        }
        let reason = &params["_meta"]["jetbrains"]["air"]["permission"]["description"];
        if let Some(reason) = reason.as_str().map(str::trim) {
            let reason = reason.strip_prefix("Reason:").unwrap_or(reason).trim();
            if !reason.is_empty() && reason.len() <= MAX_TEXT {
                item["reason"] = json!(reason);
            }
        }
        Some(Self {
            request: frame["id"].clone(),
            item,
            turn: String::new(),
            child: None,
        })
    }

    /// `handleElicitation`. An MCP server's question may name no session.
    fn question(frame: &Value, native: &str) -> Option<Self> {
        let params = &frame["params"];
        if !params["sessionId"].is_null() && params["sessionId"] != native {
            return None;
        }
        let form = crate::forms::parse(params)?;
        let target = params["toolCallId"].as_str().filter(|id| !id.is_empty());
        let item = json!({
            "id":format!("elicitation:{}", crate::js::random_uuid()?),
            "kind":"approval_request","targetItemId":target,"title":form["message"],
            "form":form,"status":"pending","startedAtMs":now()
        });
        Some(Self {
            request: frame["id"].clone(),
            item,
            turn: String::new(),
            child: None,
        })
    }

    /// What the agent is told for a decision.
    fn outcome(&self, decision: &Value) -> Result<Value> {
        if let Some(form) = self.item.get("form") {
            return crate::forms::outcome(form, decision).context(
                "That answer is missing a required field or has an invalid number, so it was not sent.",
            );
        }
        Ok(match self.option(decision)? {
            Some(id) => json!({"outcome":{"outcome":"selected","optionId":id}}),
            None => undecided("session/request_permission"),
        })
    }

    fn option(&self, decision: &Value) -> Result<Option<String>> {
        match decision["type"].as_str() {
            Some("cancel") => Ok(None),
            Some("option") => {
                let id = string(decision, "optionId")?;
                ensure!(
                    self.item["options"]
                        .as_array()
                        .is_some_and(|options| options.iter().any(|o| o["optionId"] == id)),
                    "Option was not offered"
                );
                Ok(Some(id.to_owned()))
            }
            _ => bail!("Select an offered permission option"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn starts_side_by_side_hold_the_cap_together() {
        let (native, _leaving) =
            NativeChat::new("".into(), vec![], vec![], None, None, None, None, None);
        let native = Arc::new(native);
        // Creates and resumes take slots the same way; twenty at once leave eight.
        let tries = (0..20).map(|n| {
            let native = native.clone();
            tokio::spawn(async move { native.reserve(&format!("c{n}"), MAX_SESSIONS).await })
        });
        let mut held = Vec::new();
        for slot in futures_util::future::join_all(tries).await {
            if let Ok(slot) = slot.unwrap() {
                held.push(slot);
            }
        }
        assert_eq!(held.len(), MAX_SESSIONS);
        assert!(native.check_room(MAX_SESSIONS).await.is_err());
        // At seven, one of a create and a resume gets the last place.
        held.pop();
        let (create, resume) = tokio::join!(
            native.reserve("create", MAX_SESSIONS),
            native.reserve("resume", MAX_SESSIONS)
        );
        assert_eq!(usize::from(create.is_ok()) + usize::from(resume.is_ok()), 1);
        // A start that failed lets its place go.
        drop((create, resume));
        assert!(native.reserve("again", MAX_SESSIONS).await.is_ok());
        held.clear();
        assert_eq!(lock_starting(&native.starting).len(), 0);
        assert!(native.check_room(1).await.is_ok());
    }

    /// A running chat with no agent behind it, and what is sent to it.
    fn fake_live() -> (Live, mpsc::Receiver<Work>) {
        let (commands, work) = mpsc::channel(4);
        let live = Live {
            commands,
            events: broadcast::channel(4).0,
            terminal: None,
            agent: crate::acp_stdio::AcpCaller::closed(),
            native_id: "native".into(),
            forks: None,
        };
        (live, work)
    }

    /// With `evict` alone every start takes a slot too, so twenty at once leave eight (7-4).
    #[tokio::test]
    async fn with_evict_every_start_takes_a_slot() {
        let (mut native, _leaving) =
            NativeChat::new("".into(), vec![], vec![], None, None, None, None, None);
        native.evict = true;
        let native = Arc::new(native);
        let tries = (0..20).map(|n| {
            let native = native.clone();
            tokio::spawn(async move { native.take_room(&format!("c{n}"), MAX_SESSIONS).await })
        });
        let held: Vec<Slot> = futures_util::future::join_all(tries)
            .await
            .into_iter()
            .filter_map(|slot| slot.unwrap().ok().flatten())
            .collect();
        assert_eq!(held.len(), MAX_SESSIONS);
        let full = native
            .take_room("ninth", MAX_SESSIONS)
            .await
            .err()
            .expect("full");
        assert!(full.is::<RoomFull>(), "{full:#}");
    }

    /// The unwatched reaper leaves alone a chat that a start is stopping for its room.
    #[tokio::test]
    async fn the_reaper_skips_a_chat_a_start_stops() {
        let (native, _leaving) =
            NativeChat::new("".into(), vec![], vec![], None, None, None, None, None);
        let (live, mut work) = fake_live();
        native.sessions.lock().await.insert("a".into(), live);
        lock_starting(&native.stopping).insert("a".into());
        assert_eq!(native.stop_unwatched(Duration::ZERO).await, 0);
        assert!(work.try_recv().is_err(), "nothing was asked of it");

        lock_starting(&native.stopping).remove("a");
        let answer = async {
            match work.recv().await {
                Some(Work::Rest { stop: true, reply }) => reply.send(true).unwrap(),
                _ => panic!("not asked to rest"),
            }
        };
        let (stopped, ()) = tokio::join!(native.stop_unwatched(Duration::ZERO), answer);
        assert_eq!(stopped, 1);
    }

    /// A queued prompt, paused or not, a usage limit and a provider move each keep a chat from
    /// resting, so neither the reaper nor a start at the cap stops it.
    #[test]
    fn waiting_work_keeps_a_chat_from_resting() {
        let queued = || crate::chat_journal::QueuedPrompt {
            item: "i".into(),
            turn: "t".into(),
            client: "c".into(),
            content: vec![],
            queued_at: 1,
            snapshot: false,
        };
        assert!(!Prompts::default().waiting());
        let mut prompts = Prompts::default();
        prompts.queue.push_back(queued());
        assert!(prompts.waiting(), "a queued prompt");
        prompts.paused = true;
        assert!(prompts.waiting(), "a paused queue");
        let prompts = Prompts {
            limit: Some(json!({"resetsAt":1})),
            ..Prompts::default()
        };
        assert!(prompts.waiting(), "a usage limit");
        let prompts = Prompts {
            moving: true,
            ..Prompts::default()
        };
        assert!(prompts.waiting(), "a move");
    }

    #[tokio::test]
    async fn every_start_takes_a_slot_when_side_by_side() {
        let (mut native, _leaving) =
            NativeChat::new("".into(), vec![], vec![], None, None, None, None, None);
        native.parallel_start = true;
        let native = Arc::new(native);
        let mut held = Vec::new();
        for n in 0..MAX_SESSIONS - 1 {
            held.push(
                native
                    .take_room(&format!("c{n}"), MAX_SESSIONS)
                    .await
                    .unwrap(),
            );
        }
        // At seven, a create and an import (or a fork), both at the cap, end at eight.
        let (create, import) = tokio::join!(
            native.take_room("create", MAX_SESSIONS),
            native.take_room("import", MAX_SESSIONS)
        );
        assert_eq!(usize::from(create.is_ok()) + usize::from(import.is_ok()), 1);
        drop((create, import));
        let create = native.take_room("create", MAX_SESSIONS).await.unwrap();
        // A rewind or a move may go one over, and no further.
        let rewind = native.take_room("rewind", MAX_SESSIONS + 1).await.unwrap();
        assert!(native.take_room("move:x", MAX_SESSIONS + 1).await.is_err());
        assert_eq!(lock_starting(&native.starting).len(), MAX_SESSIONS + 1);
        drop((create, rewind));
        // One command started twice holds two places.
        let (one, again) = tokio::join!(
            native.take_room("same", MAX_SESSIONS + 1),
            native.take_room("same", MAX_SESSIONS + 1)
        );
        assert!(one.is_ok() && again.is_ok());
        drop((one, again, held));
        assert_eq!(lock_starting(&native.starting).len(), 0);
        // A command has one lock while anyone holds it, and none after.
        let first = native.command_lock("c");
        assert!(Arc::ptr_eq(&first, &native.command_lock("c")));
        assert!(!Arc::ptr_eq(&first, &native.command_lock("d")));
        drop(first);
        native.command_lock("e");
        assert_eq!(native.commands.lock().unwrap().len(), 1);
    }

    enum Step {
        /// Answer the pending approval this long after it is recorded.
        Approve(Duration),
        /// Cancel the turn this long after it starts.
        Cancel(Duration),
    }

    /// Runs one turn against a shell stand-in for the agent, with a 300 ms idle limit.
    async fn idle_turn(script: &str, step: Option<Step>) -> TextTurnOutcome {
        let dir = tempfile::tempdir().unwrap();
        let chat = rusqlite::Connection::open(dir.path().join("chat.db")).unwrap();
        for migration in [
            include_str!(
                "../../../../app/packages/chat-runtime/src/db/drizzle/0000_natural_wolverine.sql"
            ),
            include_str!(
                "../../../../app/packages/chat-runtime/src/db/drizzle/0001_session_closed_at.sql"
            ),
            include_str!(
                "../../../../app/packages/chat-runtime/src/db/drizzle/0003_session_closed_by_user.sql"
            ),
            include_str!(
                "../../../../app/packages/chat-runtime/src/db/drizzle/0004_session_agent_config.sql"
            ),
            include_str!(
                "../../../../app/packages/chat-runtime/src/db/drizzle/0002_chat_selections.sql"
            ),
            include_str!(
                "../../../../app/packages/chat-runtime/src/db/drizzle/0005_chat_sync_state.sql"
            ),
            include_str!(
                "../../../../app/packages/chat-runtime/src/db/drizzle/0006_session_agent_profile.sql"
            ),
        ] {
            chat.execute_batch(migration).unwrap();
        }
        let db = dir.path().join("host.db");
        let mut journal = ChatJournal::open(&db).unwrap();
        let session = journal.create("workspace", "agy-acp", 1).unwrap();
        let ready = SessionState {
            status: SessionStatus::Idle,
            harness_session_id: Some("native".into()),
        };
        journal.append(&session, 2, &[ready]).unwrap();
        let (turn, _) = journal
            .begin_text_turn(&session, 3, "client", "hi")
            .unwrap();
        let acp = AcpStdio::spawn(Command::new("/bin/sh").args(["-c", script])).unwrap();
        acp.enable_permissions();
        let mut notifications = acp.subscribe();
        let (send, mut commands) = mpsc::channel(4);
        let (events, mut seen) = broadcast::channel::<Value>(64);
        // Held to the end: a closed command channel ends the turn as interrupted.
        let _commands_open = send.clone();
        let cancelled = turn.clone();
        tokio::spawn(async move {
            let (reply, _answer) = oneshot::channel();
            let work = match step {
                None => return,
                Some(Step::Cancel(wait)) => {
                    tokio::time::sleep(wait).await;
                    Work::Cancel {
                        turn: cancelled,
                        pause: false,
                        reply,
                    }
                }
                Some(Step::Approve(wait)) => {
                    let id = loop {
                        let Ok(event) = seen.recv().await else { return };
                        if let Some(id) = event["event"]["item"]["id"].as_str()
                            && event["event"]["item"]["options"].is_array()
                        {
                            break id.to_owned();
                        }
                    };
                    tokio::time::sleep(wait).await;
                    let decision = json!({"type":"option","optionId":"yes"});
                    Work::Approval {
                        id,
                        decision,
                        reply,
                    }
                }
            };
            let _ = send.send(work).await;
        });
        let session = Arc::new(session);
        let mut prompts = Prompts::default();
        let mut background = Background::new(&db, &session, &events, "native");
        background.began(&turn).await;
        let turn = drive_turn(
            &acp,
            &mut background,
            &turn,
            std::future::ready(vec![json!({"type":"text","text":"hi"})]),
            None,
            &mut notifications,
            &mut commands,
            &mut prompts,
            &Sending {
                images: false,
                attachments: None,
            },
            Duration::from_millis(300),
            Some("agy"),
        );
        tokio::time::timeout(Duration::from_secs(15), turn)
            .await
            .expect("turn never settled")
            .outcome
    }

    const PROMPTED: &str = r#"read -r prompt; id=$(printf '%s' "$prompt" | sed 's/.*"id":\([0-9]*\).*/\1/')
chunk() { printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"%s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"x"}}}}\n' "${1:-native}"; }
done_turn() { printf '{"jsonrpc":"2.0","id":%s,"result":{"stopReason":"end_turn"}}\n' "$id"; read -r _ || true; }
"#;

    #[tokio::test]
    async fn a_turn_that_keeps_streaming_outlives_the_idle_limit() {
        let script = format!(
            "{PROMPTED}i=0; while [ $i -lt 20 ]; do sleep 0.05; chunk; i=$((i+1)); done; done_turn"
        );
        assert!(matches!(
            idle_turn(&script, None).await,
            TextTurnOutcome::Completed
        ));
    }

    #[tokio::test]
    async fn a_tool_that_runs_silently_outlives_the_idle_limit() {
        let script = format!(
            r#"{PROMPTED}tool() {{ printf '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"native","update":{{"sessionUpdate":"%s","toolCallId":"t","title":"Build","status":"%s"}}}}}}\n' "$1" "$2"; }}
tool tool_call in_progress; sleep 0.9; tool tool_call_update completed; done_turn"#
        );
        assert!(matches!(
            idle_turn(&script, None).await,
            TextTurnOutcome::Completed
        ));
    }

    #[tokio::test]
    async fn a_silent_turn_fails_after_the_idle_limit() {
        let script = format!("{PROMPTED}sleep 3; done_turn");
        let started = std::time::Instant::now();
        assert!(matches!(
            idle_turn(&script, None).await,
            TextTurnOutcome::Failed(error) if error.message == "Native ACP turn timed out" && error.kind == "timeout"
        ));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn waiting_for_an_approval_does_not_count_as_idle() {
        let script = format!(
            r#"{PROMPTED}printf '%s\n' '{{"jsonrpc":"2.0","id":"p1","method":"session/request_permission","params":{{"sessionId":"native","toolCall":{{"title":"Edit"}},"options":[{{"optionId":"yes","name":"Allow once","kind":"allow_once"}}]}}}}'
read -r decision; case "$decision" in *'"optionId":"yes"'*) ;; *) exit 3 ;; esac
chunk; done_turn"#
        );
        let outcome = idle_turn(&script, Some(Step::Approve(Duration::from_millis(900)))).await;
        assert!(matches!(outcome, TextTurnOutcome::Completed));
    }

    #[tokio::test]
    async fn a_request_the_agent_withdraws_no_longer_holds_the_turn() {
        let script = format!(
            r#"{PROMPTED}printf '{{"jsonrpc":"2.0","id":"ask","method":"session/request_permission","params":{{"sessionId":"native","options":[{{"optionId":"yes","name":"Yes","kind":"allow_once"}}],"toolCall":{{"toolCallId":"t"}}}}}}\n{{"jsonrpc":"2.0","method":"$/cancel_request","params":{{"requestId":"ask"}}}}\n'; sleep 20"#
        );
        assert!(matches!(
            idle_turn(&script, None).await,
            TextTurnOutcome::Failed(error) if error.kind == "timeout"
        ));
    }

    #[tokio::test]
    async fn frames_for_another_session_do_not_count() {
        let script = format!(
            "{PROMPTED}i=0; while [ $i -lt 40 ]; do sleep 0.05; chunk other; i=$((i+1)); done; done_turn"
        );
        let started = std::time::Instant::now();
        assert!(matches!(
            idle_turn(&script, None).await,
            TextTurnOutcome::Failed(error) if error.message == "Native ACP turn timed out" && error.kind == "timeout"
        ));
        assert!(started.elapsed() < Duration::from_millis(1500));
    }

    #[tokio::test]
    async fn an_agent_that_exits_mid_turn_fails_as_crashed_with_its_stderr() {
        let script = format!("{PROMPTED}chunk; echo 'fatal: out of memory' >&2; exit 3");
        let TextTurnOutcome::Failed(error) = idle_turn(&script, None).await else {
            panic!("the turn did not fail");
        };
        assert_eq!(
            error,
            TurnError {
                message: "acp agent closed".into(),
                kind: "crashed",
                detail: Some("fatal: out of memory".into()),
                login_command: None,
            }
        );
    }

    #[tokio::test]
    async fn a_signed_out_agent_fails_as_auth_with_its_login_command() {
        let script = format!(
            r#"{PROMPTED}echo 'token expired' >&2; sleep 0.1
printf '{{"jsonrpc":"2.0","id":%s,"error":{{"code":-32000,"message":"Authentication required"}}}}\n' "$id"; read -r _ || true"#
        );
        let TextTurnOutcome::Failed(error) = idle_turn(&script, None).await else {
            panic!("the turn did not fail");
        };
        assert_eq!(
            error,
            TurnError {
                message: "Authentication required".into(),
                kind: "auth",
                detail: Some("token expired".into()),
                login_command: Some("agy".into()),
            }
        );
    }

    #[tokio::test]
    async fn an_agent_that_answers_and_then_exits_keeps_its_reason() {
        let script = format!(
            r#"{PROMPTED}printf '{{"jsonrpc":"2.0","id":%s,"error":{{"code":-32000,"message":"Authentication required"}}}}\n' "$id"; exit 1"#
        );
        let TextTurnOutcome::Failed(error) = idle_turn(&script, None).await else {
            panic!("the turn did not fail");
        };
        assert_eq!(
            (error.kind, error.login_command.as_deref()),
            ("auth", Some("agy"))
        );
        assert_eq!(error.message, "Authentication required");
    }

    /// After a cancel the agent gets 5 seconds to stop, however much it still streams.
    #[tokio::test]
    async fn a_cancelled_turn_that_keeps_streaming_still_ends() {
        let script = format!(
            "{PROMPTED}i=0; while [ $i -lt 400 ]; do sleep 0.05; chunk; i=$((i+1)); done; done_turn"
        );
        let started = std::time::Instant::now();
        let outcome = idle_turn(&script, Some(Step::Cancel(Duration::from_millis(200)))).await;
        assert!(matches!(
            outcome,
            TextTurnOutcome::Failed(error) if error.message == "Native ACP turn timed out" && error.kind == "timeout"
        ));
        // Well before the 20 s the agent streams, with room for a slow machine.
        assert!(started.elapsed() < Duration::from_secs(12));
    }

    #[tokio::test]
    async fn images_past_one_frame_go_as_links() {
        let dir = tempfile::tempdir().unwrap();
        let ids = [
            "11111111-1234-4234-8234-123456789abc",
            "22222222-1234-4234-8234-123456789abc",
        ];
        let size = 3 * 1024 * 1024;
        for id in ids {
            let folder = dir.path().join(id);
            std::fs::create_dir(&folder).unwrap();
            std::fs::write(folder.join(format!("{id}.png")), vec![0; size]).unwrap();
            let metadata = json!({"attachmentId":id,"mediaType":"image/png","sizeBytes":size});
            std::fs::write(folder.join("metadata.json"), metadata.to_string()).unwrap();
        }
        let content = ids.map(|id| {
            json!({"type":"attachment","attachmentId":id,"name":"shot.png","mimeType":"image/png"})
        });
        let sending = Sending {
            images: true,
            attachments: Some(dir.path().display().to_string()),
        };
        let (blocks, dropped) = prompt_blocks(&content, &sending).await;
        assert!(dropped.is_empty());
        assert_eq!(blocks[0]["type"], "image");
        assert_eq!(blocks[1]["type"], "resource_link");
    }

    #[test]
    fn translated_agents_need_the_desktops_node_and_modules() {
        let (node, modules) = (Path::new("/app/Organon"), Path::new("/app/node_modules"));
        let claude = NativeAgent::for_preset("claude", Some((node, modules))).unwrap();
        assert_eq!(claude.harness, "claude-acp");
        assert_eq!(
            claude.translator.unwrap().entry,
            Path::new("/app/node_modules/@agentclientprotocol/claude-agent-acp/dist/index.js")
        );
        assert!(NativeAgent::for_preset("codex", None).is_none());
        assert!(NativeAgent::for_preset("gemini", Some((node, modules))).is_none());
        assert!(
            NativeAgent::for_preset("agy", None)
                .unwrap()
                .translator
                .is_none()
        );
    }

    /// `agentLogin.ts`: each agent's auth failure names its own sign-in command.
    #[test]
    fn each_agent_names_its_own_login_and_start_mode() {
        let of = |harness: &str| {
            let profile = profile(harness).unwrap();
            (profile.login.map(|login| login.0), profile.start_mode)
        };
        assert_eq!(of("agy-acp"), (Some("agy"), Some("accept-edits")));
        assert_eq!(of("opencode-acp"), (Some("opencode auth login"), None));
        assert_eq!(
            of("claude-acp"),
            (Some("claude auth login"), Some("bypassPermissions"))
        );
        assert_eq!(
            of("codex-acp"),
            (Some("codex login"), Some("agent-full-access"))
        );
        assert!(profile("pi-acp").is_none());
        assert!(profile("gemini-acp").is_none());
    }

    #[test]
    fn api_key_smoke_never_picks_pro_or_an_unlisted_flash_variant() {
        let option = json!({"options":[
            {"value":"gemini-3.1-pro-low"},
            {"value":"gemini-3.8-flash-high"}
        ]});
        assert_eq!(api_key_smoke_model(&option), None);
    }

    #[test]
    fn api_key_smoke_prefers_gemini_3_6_flash_over_3_8() {
        let option = json!({"options":[
            {"value":"gemini-3.8-flash"},
            {"value":"gemini-3.6-flash"}
        ]});
        assert_eq!(api_key_smoke_model(&option), Some("gemini-3.6-flash"));
    }

    #[tokio::test]
    async fn child_env_is_the_shell_env_without_host_credentials_or_inherited_identity() {
        let shell: crate::git_env::Env = [
            ("HOME", "/fixture/home"),
            ("PATH", "/fixture/bin:/fixture/app/bin"),
            ("LANG", "C"),
            ("LC_ALL", "en_GB.UTF-8"),
            ("BROWSER_BRIDGE_SECRET", "fixture-bridge"),
            ("NVM_DIR", "/fixture/nvm"),
            ("HOST_SERVICE_SECRET", "fixture-secret"),
            ("AUTH_TOKEN", "fixture-token"),
            ("ORGANON_REFRESH_TOKEN", "fixture-refresh"),
            ("ANTHROPIC_API_KEY", "fixture-anthropic"),
            ("GOOGLE_API_KEY", "fixture-key"),
            ("GEMINI_API_KEY", "ambient-fixture-key"),
            ("TEST_AGY_GEMINI_API_KEY", "test-fixture-key"),
            ("ORGANON_WORKSPACE_ID", "other"),
            ("ORGANON_TERMINAL_ID", "other-terminal"),
            ("TERM_PROGRAM", "iTerm.app"),
            ("npm_config_prefix", "/fixture/npm"),
            ("PWD", "/other"),
            ("ELECTRON_RUN_AS_NODE", "1"),
        ]
        .into_iter()
        .map(|(key, value)| (key.into(), value.into()))
        .collect();
        let mut cmd = Command::new("/usr/bin/env");
        let paths = LaunchPaths {
            workspace: "workspace",
            cwd: std::path::Path::new("/fixture/worktree"),
            root: "/fixture/repo",
            app_home: Some("/fixture/app"),
            terminal: Some("fixture-terminal"),
            agent_profile: Some("fixture-agent"),
            organization: Some("fixture-org"),
            node_env: Some("development"),
            accounts: [
                ("CLAUDE_CONFIG_DIR", "/fixture/work"),
                ("ORGANON_DEFAULT_CLAUDE_CONFIG_DIR", "/fixture/work"),
                ("CODEX_HOME", "/fixture/codex"),
            ]
            .into_iter()
            .map(|(key, value)| (key.into(), value.into()))
            .collect(),
        };
        let overlay = [
            ("PATH", "/fixture/account/bin"),
            ("AGY_FIXTURE_SETTING", "profile value"),
            ("ORGANON_WORKSPACE_ID", "wrong"),
            ("ORGANON_PROVIDER_KEY", "fixture-item"),
            ("PWD", "/wrong"),
            // A saved configuration's own account wins over the default one.
            ("CODEX_HOME", "/fixture/config-codex"),
        ]
        .into_iter()
        .map(|(key, value)| (key.into(), value.into()))
        .collect();
        set_launch_env(&mut cmd, shell, &paths, overlay);
        let result = cmd.output().await.unwrap();
        assert!(result.status.success());
        let text = String::from_utf8(result.stdout).unwrap();
        let mut actual: std::collections::BTreeSet<_> = text.lines().collect();
        if cfg!(target_os = "macos") && std::path::Path::new("/etc/ssl/cert.pem").is_file() {
            assert!(actual.remove("SSL_CERT_FILE=/etc/ssl/cert.pem"));
        }
        assert_eq!(
            actual,
            [
                "HOME=/fixture/home",
                "PATH=/fixture/app/bin:/fixture/account/bin",
                "AGY_FIXTURE_SETTING=profile value",
                "ORGANON_PROVIDER_KEY=fixture-item",
                "CLAUDE_CONFIG_DIR=/fixture/work",
                "ORGANON_DEFAULT_CLAUDE_CONFIG_DIR=/fixture/work",
                "CODEX_HOME=/fixture/config-codex",
                "LANG=en_GB.UTF-8",
                "LC_ALL=en_GB.UTF-8",
                "ORGANON_ORGANIZATION_ID=fixture-org",
                "NVM_DIR=/fixture/nvm",
                "TERM=xterm-256color",
                "COLORTERM=truecolor",
                "COLORFGBG=15;0",
                "TERM_THEME=dark",
                "PWD=/fixture/worktree",
                "ORGANON_TERMINAL_ID=fixture-terminal",
                "ORGANON_AGENT_PROFILE_ID=fixture-agent",
                "ORGANON_WORKSPACE_ID=workspace",
                "ORGANON_WORKSPACE_PATH=/fixture/worktree",
                "ORGANON_ROOT_PATH=/fixture/repo",
                "ORGANON_ENV=development",
                "ORGANON_HOME_DIR=/fixture/app",
            ]
            .into_iter()
            .collect()
        );
    }
}

#[cfg(test)]
mod fast_option_tests {
    use super::*;

    #[test]
    fn a_create_takes_fast_mode_only_from_a_checked_launch() {
        // Only `create_for_host`'s own `fast` sets it; a `fastId` field leaves the create to Node.
        let input = json!({"harness":"claude-acp","workspaceId":"w","commandId":"c"});
        assert_eq!(Start::parse(&input).map(|start| start.fast), Some(None));
        let mut with = input.clone();
        with["fastId"] = json!("on");
        assert!(Start::parse(&with).is_none());
    }

    #[test]
    fn fast_mode_is_found_by_its_id_as_node_finds_it() {
        // claude-agent-acp 0.107 `createFastModeConfigOption`, for a client without booleans.
        let claude = json!({"id":"fast","name":"Fast mode","category":"model_config","type":"select",
            "currentValue":"off","options":[{"value":"on","name":"On"},{"value":"off","name":"Off"}]});
        let codex = json!({"id":"fast-mode","type":"select","currentValue":"on",
            "options":[{"value":"on","name":"On"},{"value":"off","name":"Off"}]});
        let effort = json!({"id":"effort","category":"thought_level","type":"select",
            "options":[{"value":"high","name":"High"}]});
        let odd = json!({"id":"fast","category":"model_config","options":[{"value":"turbo"}]});
        assert_eq!(selection_category(&claude), Some("fast"));
        assert_eq!(selection_category(&codex), Some("fast"));
        assert_eq!(selection_category(&effort), Some("thought_level"));
        assert_eq!(selection_category(&odd), None);
        let answer = json!({"configOptions":[effort, claude]});
        assert_eq!(select_option(&answer, "fast").unwrap()["id"], "fast");
        // A chat's own state, as `shape_options` keeps it.
        let state = session_config(
            &shape_options(answer["configOptions"].as_array().unwrap()),
            false,
        );
        assert_eq!(
            select_option(&state, "fast").unwrap()["currentValue"],
            "off"
        );
        assert_eq!(
            select_option(&state, "thought_level").unwrap()["id"],
            "effort"
        );
    }
}
