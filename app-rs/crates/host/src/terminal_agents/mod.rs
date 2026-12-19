//! Which agent runs in which terminal (phase 13, 6-4d-3b): the store the agents' hooks feed
//! (host-service `terminal-agents/store.ts`), its table ([`persistence`]), the chats' bindings,
//! the subagents of a bound agent (in memory only), the sweep after a lost daemon ([`sweep`]),
//! and the reads of the `terminalAgents` router ([`queries`]). Nothing starts it yet: the hook
//! endpoint, the router and the terminal hooks are joined at the switch, 6-4d-4.
//!
//! 6-4d-3c adds the agent CLIs' own session stores ([`harness_sessions`]), a subagent's
//! transcript ([`subagent_transcript`]) and the agents' hook endpoint ([`hook`]).
//!
//! 6-4e-2a adds the command an agent launches with ([`launch`]).
//!
//! shortcut: `resume`, `getOrCreate` and the account restarts launch agents, and come with
//! `agents` in 6-4e.

pub mod harness_sessions;
pub mod hook;
pub mod launch;
pub mod persistence;
pub mod queries;
pub mod subagent_transcript;
pub mod sweep;

#[cfg(test)]
mod tests;

use anyhow::Context;
use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use tokio::sync::broadcast;

/// Hook events can straggle in after the terminal died; within this window only a new session
/// may revive an ended row.
const END_STRAGGLER_WINDOW_MS: i64 = 30_000;
/// A subagent whose stop never came, quiet this long, is gone.
const SUBAGENT_STALE_MS: i64 = 10 * 60_000;
/// A finished subagent stays addressable this long.
const SUBAGENT_ENDED_RETENTION_MS: i64 = 60 * 60_000;
/// The hook endpoint is unauthenticated, so one terminal's roster is bounded.
const MAX_SUBAGENTS_PER_TERMINAL: usize = 64;

/// `TerminalSubagent`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Subagent {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    pub started_at: i64,
    pub last_event_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcript_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
}

/// `TerminalAgentBinding`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Binding {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launch_id: Option<String>,
    /// A `SessionAccount`, kept as given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<Value>,
    pub terminal_id: String,
    pub workspace_id: String,
    pub agent_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definition_id: Option<String>,
    pub started_at: i64,
    pub last_event_at: i64,
    pub last_event_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subagents: Option<Vec<Subagent>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_tasks: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queued_prompts: Option<i64>,
}

/// What `terminalAgents.subagentTranscript` answers.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SubagentTranscript {
    pub subagent: Subagent,
    pub transcript: Option<subagent_transcript::Transcript>,
}

/// `TerminalAgentBindingListFilter`.
#[derive(Clone, Debug, Default)]
pub struct ListFilter {
    pub agent_id: Option<String>,
    pub definition_id: Option<String>,
}

/// `RecordEventInput`.
#[derive(Clone, Debug, Default)]
pub struct Event {
    pub launch_id: Option<String>,
    pub account: Option<Value>,
    pub terminal_id: String,
    pub workspace_id: String,
    pub event_type: String,
    pub agent_id: Option<String>,
    pub agent_session_id: Option<String>,
    pub definition_id: Option<String>,
    pub occurred_at: i64,
}

/// `SubagentTranscriptHint`.
#[derive(Clone, Debug, Default)]
pub struct Hint {
    pub subagent_id: String,
    pub session_id: Option<String>,
    pub transcript_path: Option<String>,
    pub agent_transcript_path: Option<String>,
}

/// `RecordSubagentEventInput`.
#[derive(Clone, Debug, Default)]
pub struct SubagentEvent {
    pub terminal_id: String,
    pub workspace_id: String,
    pub event_type: String,
    pub subagent_id: String,
    pub agent_type: Option<String>,
    pub transcript_path: Option<String>,
    pub occurred_at: i64,
}

/// `RecordSubagentHookInput`.
#[derive(Clone, Debug, Default)]
pub struct SubagentHook {
    pub terminal_id: String,
    pub workspace_id: String,
    pub event_type: String,
    pub subagent_id: String,
    pub agent_type: Option<String>,
    pub hint: Hint,
    pub occurred_at: i64,
}

/// A harness's half of subagent support (`SubagentHarness`), with the shared defaults.
pub trait SubagentHarness: Sync {
    /// The entries and the harness's own title for them.
    fn parse_transcript(&self, text: &str) -> (Vec<subagent_transcript::Entry>, Option<String>);
    /// A title kept beside the transcript rather than inside it.
    fn read_description(&self, _path: &str) -> Option<String> {
        None
    }
    fn is_stop_event(&self, event: &str) -> bool {
        matches!(event, "SubagentStop" | "Stop" | "SessionEnd")
    }
    fn belongs_to_parent_session(&self, _hint: &Hint, _parent_session: &str) -> bool {
        true
    }
    fn resolve_transcript_path(&self, hint: &Hint) -> Option<String> {
        let given = |p: &Option<String>| p.clone().filter(|p| !p.is_empty());
        given(&hint.agent_transcript_path).or_else(|| given(&hint.transcript_path))
    }
}

/// The fallback: the hook's paths as given, the format told from the first record.
struct Generic;
impl SubagentHarness for Generic {
    fn parse_transcript(&self, text: &str) -> (Vec<subagent_transcript::Entry>, Option<String>) {
        subagent_transcript::parse_generic(text)
    }
}

/// Codex: a child is its own thread, so the hook's path is the child's rollout.
struct Codex;
impl SubagentHarness for Codex {
    fn parse_transcript(&self, text: &str) -> (Vec<subagent_transcript::Entry>, Option<String>) {
        subagent_transcript::parse_codex(text)
    }
}

/// Claude: its child hooks carry the parent's session id, and a child's transcript sits under
/// the parent's (`<session>/subagents/agent-<id>.jsonl`).
struct Claude;
impl SubagentHarness for Claude {
    fn parse_transcript(&self, text: &str) -> (Vec<subagent_transcript::Entry>, Option<String>) {
        (subagent_transcript::parse_claude(text), None)
    }
    fn read_description(&self, path: &str) -> Option<String> {
        subagent_transcript::claude_description(path)
    }
    fn belongs_to_parent_session(&self, hint: &Hint, parent_session: &str) -> bool {
        hint.session_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .is_none_or(|s| s == parent_session)
    }
    fn resolve_transcript_path(&self, hint: &Hint) -> Option<String> {
        if let Some(path) = hint.agent_transcript_path.clone().filter(|p| !p.is_empty()) {
            return Some(path);
        }
        let path = hint.transcript_path.clone().filter(|p| !p.is_empty())?;
        let file = Path::new(&path)
            .file_name()
            .map(|f| f.to_string_lossy().into_owned());
        if let Some(session) = hint.session_id.as_deref().filter(|s| !s.is_empty())
            && file.as_deref() == Some(format!("{session}.jsonl").as_str())
        {
            let child = format!("agent-{}.jsonl", hint.subagent_id);
            return Some(crate::node_path::join(&[
                &crate::node_path::dirname(&path),
                session,
                "subagents",
                &child,
            ]));
        }
        Some(path)
    }
}

/// `getSubagentHarness`.
pub fn subagent_harness(agent: Option<&str>) -> &'static dyn SubagentHarness {
    match agent {
        Some("claude") => &Claude,
        Some("codex") => &Codex,
        _ => &Generic,
    }
}

/// `matchesAgentBinding`: `current` is still the agent `expected` names.
pub fn matches_agent_binding(current: Option<&Binding>, expected: &Binding) -> bool {
    current.is_some_and(|c| {
        c.ended_at.is_none()
            && c.terminal_id == expected.terminal_id
            && c.workspace_id == expected.workspace_id
            && c.agent_id == expected.agent_id
            && match &expected.launch_id {
                Some(launch) => c.launch_id.as_ref() == Some(launch),
                None => c.started_at == expected.started_at,
            }
            && expected
                .agent_session_id
                .as_ref()
                .is_none_or(|s| c.agent_session_id.as_ref() == Some(s))
    })
}

/// `isTrustedTranscriptPath`: absolute, `.jsonl`, under the home folder once normalized.
pub fn is_trusted_transcript_path(path: &str, home: &str) -> bool {
    let normalized = crate::node_path::normalize(path);
    normalized.starts_with('/')
        && normalized.ends_with(".jsonl")
        && (normalized == home || normalized.starts_with(&format!("{home}/")))
}

/// `END_EVENT_REASONS`: "Detached" is the agent's own goodbye, the others the terminal's death.
fn end_reason(event: &str) -> Option<&'static str> {
    match event {
        "Detached" => Some("detached"),
        "exit" | "error" => Some("terminal-exited"),
        _ => None,
    }
}

#[derive(Default)]
struct Inner {
    by_terminal: HashMap<String, Binding>,
    /// With the order they were first set in, as a `Map` keeps it.
    chats: HashMap<String, (u64, Binding)>,
    next_chat: u64,
    /// Oldest first.
    subagents: HashMap<String, Vec<Subagent>>,
}

/// `TerminalAgentStore`. `change` carries the workspace after every mutation.
pub struct Store {
    db_path: PathBuf,
    db: Mutex<Option<Connection>>,
    inner: Mutex<Inner>,
    changes: broadcast::Sender<String>,
    home: String,
}

pub fn now() -> i64 {
    crate::pty_daemon::supervisor::now()
}

impl Store {
    /// Loads the live rows. `home` bounds the transcript paths a hook may name.
    pub fn open(db_path: PathBuf, home: String) -> anyhow::Result<Self> {
        let store = Self {
            db_path,
            db: Mutex::new(None),
            inner: Mutex::default(),
            changes: broadcast::channel(256).0,
            home,
        };
        let loaded = store.db(persistence::load)?;
        store.lock().by_terminal = loaded
            .into_iter()
            .map(|b| (b.terminal_id.clone(), b))
            .collect();
        Ok(store)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn db<T>(
        &self,
        run: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> anyhow::Result<T> {
        let mut slot = self.db.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            *slot = Some(crate::db::open_read_write(&self.db_path)?);
        }
        let conn = slot.as_ref().context("no database")?;
        Ok(run(conn)?)
    }

    /// A receiver of the workspaces that changed (`"change"`). shortcut: one more than 256
    /// behind loses some; its reader treats `Lagged` as a change of every workspace.
    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.changes.subscribe()
    }

    fn changed(&self, workspace: &str) {
        let _ = self.changes.send(workspace.to_owned());
    }

    /// `recordEvent`: a hook event from the terminal's agent.
    pub fn record_event(&self, input: Event) -> anyhow::Result<()> {
        if let Some(reason) = end_reason(&input.event_type) {
            return self.end_binding(&input.terminal_id, reason, input.occurred_at);
        }
        // Lock order is `inner`, then the database, held across both, so two events for one
        // terminal land in memory and in the row in the same order.
        let mut inner = self.lock();
        let ended = self.db(|c| persistence::get_ended(c, &input.terminal_id))?;
        let existing = if ended.is_some() {
            None
        } else {
            inner.by_terminal.get(&input.terminal_id).cloned()
        };
        if input.agent_id.is_none() && existing.is_none() {
            return Ok(());
        }
        // A late event for a dead terminal must not clear its resume state: only a new start,
        // another session id, or an event well past the end revives it.
        if let Some((ended_at, ended_session)) = &ended
            && input.event_type != "Attached"
            && (input.agent_session_id.is_none() || input.agent_session_id == *ended_session)
            && input.occurred_at - ended_at <= END_STRAGGLER_WINDOW_MS
        {
            return Ok(());
        }
        let Some(agent_id) = input
            .agent_id
            .clone()
            .or_else(|| existing.as_ref().map(|e| e.agent_id.clone()))
        else {
            return Ok(());
        };
        // Identity carries over only for the same agent and launch.
        let prior = existing.filter(|e| {
            e.agent_id == agent_id
                && (input.launch_id.is_none()
                    || e.launch_id.is_none()
                    || input.launch_id == e.launch_id)
        });
        let session_changed = prior.as_ref().is_some_and(|p| {
            input.agent_session_id.is_some() && p.agent_session_id != input.agent_session_id
        });
        if prior.is_none() || session_changed {
            inner.subagents.remove(&input.terminal_id);
        }
        // "Attached" is liveness, not progress: the wrapper's late launch report keeps the state.
        let preserved = (input.event_type == "Attached" && !session_changed)
            .then(|| prior.as_ref().map(|p| p.last_event_type.clone()))
            .flatten();
        let next = Binding {
            terminal_id: input.terminal_id.clone(),
            workspace_id: input.workspace_id.clone(),
            agent_id,
            agent_session_id: input
                .agent_session_id
                .clone()
                .or_else(|| prior.as_ref().and_then(|p| p.agent_session_id.clone())),
            definition_id: input
                .definition_id
                .clone()
                .or_else(|| prior.as_ref().and_then(|p| p.definition_id.clone())),
            launch_id: input
                .launch_id
                .clone()
                .or_else(|| prior.as_ref().and_then(|p| p.launch_id.clone())),
            account: input.account.clone().or_else(|| {
                prior
                    .as_ref()
                    .filter(|p| !session_changed || p.agent_session_id.is_none())
                    .and_then(|p| p.account.clone())
            }),
            started_at: match &prior {
                Some(p) if !session_changed => p.started_at,
                _ => input.occurred_at,
            },
            last_event_at: input.occurred_at,
            last_event_type: preserved.unwrap_or(input.event_type),
            ..Binding::default()
        };
        self.db(|c| persistence::upsert(c, &next))?;
        inner.by_terminal.insert(input.terminal_id, next.clone());
        drop(inner);
        self.changed(&next.workspace_id);
        Ok(())
    }

    /// `recordChatEvent`: a chat's binding, in memory only.
    pub fn record_chat_event(&self, input: Event, chat_session: &str) {
        let mut inner = self.lock();
        let Some(agent_id) = input.agent_id.clone() else {
            return;
        };
        let prior = inner.chats.get(&input.terminal_id).map(|(_, b)| b.clone());
        let same_session = prior.as_ref().is_some_and(|p| {
            p.agent_id == agent_id
                && (input.agent_session_id.is_none()
                    || p.agent_session_id.is_none()
                    || p.agent_session_id == input.agent_session_id)
        });
        let same_chat = prior
            .as_ref()
            .is_some_and(|p| p.chat_session_id.as_deref() == Some(chat_session));
        let next = Binding {
            terminal_id: input.terminal_id.clone(),
            workspace_id: input.workspace_id.clone(),
            agent_id,
            agent_session_id: input
                .agent_session_id
                .clone()
                .or_else(|| prior.as_ref().and_then(|p| p.agent_session_id.clone())),
            account: input.account.clone().or_else(|| {
                prior
                    .as_ref()
                    .filter(|_| same_session)
                    .and_then(|p| p.account.clone())
            }),
            started_at: match &prior {
                Some(p) if same_session => p.started_at,
                _ => input.occurred_at,
            },
            last_event_at: input.occurred_at,
            last_event_type: input.event_type.clone(),
            chat_session_id: Some(chat_session.to_owned()),
            background_tasks: prior
                .as_ref()
                .filter(|_| same_chat)
                .and_then(|p| p.background_tasks.clone()),
            queued_prompts: prior
                .as_ref()
                .filter(|_| same_chat)
                .and_then(|p| p.queued_prompts)
                .filter(|n| *n != 0),
            ..Binding::default()
        };
        let order = match inner.chats.get(&input.terminal_id) {
            Some((order, _)) => *order,
            None => {
                inner.next_chat += 1;
                inner.next_chat
            }
        };
        inner.chats.insert(input.terminal_id, (order, next));
        drop(inner);
        self.changed(&input.workspace_id);
    }

    /// `updateChat`: an empty list or a zero count is dropped.
    pub fn update_chat(
        &self,
        terminal: &str,
        account: Option<Option<Value>>,
        background_tasks: Option<Vec<Value>>,
        queued_prompts: Option<i64>,
    ) {
        let mut inner = self.lock();
        let Some((_, binding)) = inner.chats.get_mut(terminal) else {
            return;
        };
        if let Some(account) = account {
            binding.account = account;
        }
        if let Some(tasks) = background_tasks {
            binding.background_tasks = (!tasks.is_empty()).then_some(tasks);
        }
        if let Some(queued) = queued_prompts {
            binding.queued_prompts = (queued != 0).then_some(queued);
        }
        let workspace = binding.workspace_id.clone();
        drop(inner);
        self.changed(&workspace);
    }

    /// `endChat`.
    pub fn end_chat(&self, terminal: &str) {
        let removed = self.lock().chats.remove(terminal);
        if let Some((_, binding)) = removed {
            self.changed(&binding.workspace_id);
        }
    }

    pub fn get_chat(&self, terminal: &str) -> Option<Binding> {
        self.lock().chats.get(terminal).map(|(_, b)| b.clone())
    }

    pub fn has_chat(&self, terminal: &str) -> bool {
        self.lock().chats.contains_key(terminal)
    }

    /// `terminalOfChat`.
    pub fn terminal_of_chat(&self, chat_session: &str) -> Option<String> {
        self.lock()
            .chats
            .values()
            .find(|(_, b)| b.chat_session_id.as_deref() == Some(chat_session))
            .map(|(_, b)| b.terminal_id.clone())
    }

    /// `getChatOrTerminalAgent`.
    pub fn get_chat_or_terminal_agent(&self, terminal: &str) -> anyhow::Result<Option<Binding>> {
        match self.get_chat(terminal) {
            Some(chat) => Ok(Some(chat)),
            None => self.get(terminal),
        }
    }

    /// `recordSubagentEvent`: any event keeps a child live, a stop ends it; the parent's state
    /// is never touched.
    pub fn record_subagent_event(&self, input: SubagentEvent) {
        let SubagentEvent {
            terminal_id,
            workspace_id,
            event_type,
            subagent_id,
            agent_type,
            transcript_path,
            occurred_at,
        } = input;
        let (terminal, workspace, event, subagent) =
            (&*terminal_id, &*workspace_id, &*event_type, &*subagent_id);
        let mut inner = self.lock();
        let harness =
            subagent_harness(inner.by_terminal.get(terminal).map(|b| b.agent_id.as_str()));
        let existing = inner
            .subagents
            .get(terminal)
            .and_then(|r| r.iter().find(|s| s.id == subagent))
            .cloned();
        if harness.is_stop_event(event) {
            let Some(existing) = existing.filter(|e| e.ended_at.is_none()) else {
                return;
            };
            if let Some(entry) = inner
                .subagents
                .get_mut(terminal)
                .and_then(|r| r.iter_mut().find(|s| s.id == subagent))
            {
                *entry = Subagent {
                    transcript_path: transcript_path.or(existing.transcript_path),
                    last_event_at: occurred_at,
                    ended_at: Some(occurred_at),
                    ..existing
                };
            }
            drop(inner);
            self.changed(workspace);
            return;
        }
        // A child runs only under a live parent.
        if !inner.by_terminal.contains_key(terminal) {
            return;
        }
        let next = Subagent {
            id: subagent.to_owned(),
            agent_type: agent_type
                .or_else(|| existing.as_ref().and_then(|e| e.agent_type.clone()))
                .filter(|t| !t.is_empty()),
            transcript_path: transcript_path
                .or_else(|| existing.as_ref().and_then(|e| e.transcript_path.clone()))
                .filter(|t| !t.is_empty()),
            // A stopped child that speaks again is live again.
            started_at: match &existing {
                Some(e) if e.ended_at.is_none() => e.started_at,
                _ => occurred_at,
            },
            last_event_at: occurred_at,
            ended_at: None,
        };
        let roster = inner.subagents.entry(terminal.to_owned()).or_default();
        match roster.iter_mut().find(|s| s.id == subagent) {
            Some(entry) => *entry = next,
            None => roster.push(next),
        }
        while roster.len() > MAX_SUBAGENTS_PER_TERMINAL {
            roster.remove(0);
        }
        drop(inner);
        self.changed(workspace);
    }

    /// `recordSubagentHook`: a child's hook straight from the endpoint. False when it belongs
    /// to another session than the parent's; a path is kept only when it is trusted.
    pub fn record_subagent_hook(&self, input: SubagentHook) -> bool {
        let parent = self.lock().by_terminal.get(&input.terminal_id).cloned();
        let harness = subagent_harness(parent.as_ref().map(|p| p.agent_id.as_str()));
        if let Some(session) = parent
            .as_ref()
            .and_then(|p| p.agent_session_id.as_deref())
            .filter(|s| !s.is_empty())
            && !harness.belongs_to_parent_session(&input.hint, session)
        {
            return false;
        }
        let path = harness
            .resolve_transcript_path(&input.hint)
            .filter(|p| is_trusted_transcript_path(p, &self.home));
        self.record_subagent_event(SubagentEvent {
            terminal_id: input.terminal_id,
            workspace_id: input.workspace_id,
            event_type: input.event_type,
            subagent_id: input.subagent_id,
            agent_type: input.agent_type.filter(|t| !t.is_empty()),
            transcript_path: path,
            occurred_at: input.occurred_at,
        });
        true
    }

    /// `getSubagent`: live or recently ended.
    pub fn get_subagent(&self, terminal: &str, subagent: &str) -> Option<Subagent> {
        let mut inner = self.lock();
        prune(&mut inner, terminal, now());
        inner
            .subagents
            .get(terminal)
            .and_then(|r| r.iter().find(|s| s.id == subagent).cloned())
    }

    /// `getSubagentTranscript`: the child and its parsed transcript, None while it has not
    /// written one. Only a path the roster recorded is read, so a caller cannot point the host
    /// at an arbitrary file. Blocking file work.
    pub fn get_subagent_transcript(
        &self,
        terminal: &str,
        subagent: &str,
    ) -> Option<SubagentTranscript> {
        let child = self.get_subagent(terminal, subagent)?;
        let agent = self
            .lock()
            .by_terminal
            .get(terminal)
            .map(|b| b.agent_id.clone());
        let harness = subagent_harness(agent.as_deref());
        let transcript = child.transcript_path.as_deref().and_then(|path| {
            let (text, size, mtime_ms) = subagent_transcript::read_tail(path)?;
            let (entries, description) = harness.parse_transcript(&text);
            Some(subagent_transcript::Transcript {
                entries,
                description: description.or_else(|| harness.read_description(path)),
                size,
                mtime_ms,
            })
        });
        Some(SubagentTranscript {
            subagent: child,
            transcript,
        })
    }

    /// `recordTerminalAgentTranscriptPath`, for a path under home only.
    pub fn record_transcript_path(
        &self,
        terminal: &str,
        session: &str,
        path: &str,
    ) -> anyhow::Result<()> {
        if is_trusted_transcript_path(path, &self.home) {
            self.db(|c| persistence::record_transcript_path(c, terminal, session, path))?;
        }
        Ok(())
    }

    /// `terminalHarnessSession`: where the terminal's bound session lives, and when it ended.
    /// The agent is the binding's, not its config's preset: a custom agent that wraps `claude`
    /// has preset "custom", but Claude wrote the session. `app_home` holds the default account;
    /// the host always passes its own, and without one only the agent config's env is used.
    pub fn harness_session(
        &self,
        terminal: &str,
        app_home: Option<&Path>,
    ) -> anyhow::Result<Option<(harness_sessions::SessionRef, Option<i64>)>> {
        self.db(|c| {
            let Some(b) = persistence::harness_binding(c, terminal)? else {
                return Ok(None);
            };
            let key = b.definition_id.as_deref().unwrap_or(&b.agent_id);
            let config = persistence::resolve_agent_config(c, key)?;
            let preset = config
                .as_ref()
                .map_or(b.agent_id.as_str(), |c| &c.preset_id);
            // A failed read leaves it out, as an agent then runs on the user's login.
            let mut env: HashMap<String, String> = default_account_env(c, app_home, preset)
                .unwrap_or_default()
                .into_iter()
                .collect();
            if let Some(config) = &config {
                env.extend(config.env.clone());
            }
            Ok(Some((
                harness_sessions::SessionRef {
                    agent_id: Some(b.agent_id),
                    session_id: b.agent_session_id,
                    worktree_path: b.worktree_path,
                    reported_path: b.transcript_path,
                    env,
                },
                b.ended_at,
            )))
        })
    }

    /// The agent's own conversation while it still owns the terminal, at most `budget`
    /// characters (`transcriptSession`'s first source). Blocking file work.
    pub fn live_harness_transcript(
        &self,
        terminal: &str,
        app_home: Option<&Path>,
        budget: usize,
    ) -> Option<String> {
        match self.harness_session(terminal, app_home) {
            Ok(Some((r, None))) => {
                harness_sessions::read_transcript(&r, budget, &self.home).map(|t| t.text)
            }
            Ok(_) => None,
            Err(error) => {
                eprintln!("[terminal-agents] harness session of {terminal}: {error}");
                None
            }
        }
    }

    pub fn home(&self) -> &str {
        &self.home
    }

    /// `markTerminalExited`.
    pub fn mark_terminal_exited(&self, terminal: &str) -> anyhow::Result<()> {
        self.end_binding(terminal, "terminal-exited", now())
    }

    /// `markTerminalDisposed`: a deliberate kill, never resumed.
    pub fn mark_terminal_disposed(&self, terminal: &str) -> anyhow::Result<()> {
        self.end_binding(terminal, "disposed", now())
    }

    /// `clearWorkspaceStatuses`: a wedged state back to `Stop`; a live agent's next hook puts
    /// the real one back.
    pub fn clear_workspace_statuses(
        &self,
        workspace: &str,
        only: Option<&str>,
    ) -> anyhow::Result<()> {
        let mut inner = self.lock();
        let pick = |terminal: &str, b: &Binding| {
            b.workspace_id == workspace && only.is_none_or(|o| o == terminal)
        };
        let mut stopped = Vec::new();
        for (terminal, binding) in &mut inner.by_terminal {
            if pick(terminal, binding) && binding.last_event_type != "Stop" {
                binding.last_event_type = "Stop".into();
                stopped.push(binding.clone());
            }
        }
        let mut changed = !stopped.is_empty();
        for (terminal, (_, binding)) in &mut inner.chats {
            if pick(terminal, binding)
                && !matches!(binding.last_event_type.as_str(), "Stop" | "Failed")
            {
                binding.last_event_type = "Stop".into();
                changed = true;
            }
        }
        for binding in &stopped {
            self.db(|c| persistence::upsert(c, binding))?;
        }
        drop(inner);
        if changed {
            self.changed(workspace);
        }
        Ok(())
    }

    /// `get`: none once its row ended.
    pub fn get(&self, terminal: &str) -> anyhow::Result<Option<Binding>> {
        if self.db(|c| persistence::get_ended(c, terminal))?.is_some() {
            return Ok(None);
        }
        let mut inner = self.lock();
        let found = inner.by_terminal.get(terminal).cloned();
        Ok(found.map(|b| with_runtime_state(&mut inner, b)))
    }

    /// `listByWorkspace`: the live rows, then the chats of terminals they do not cover.
    pub fn list_by_workspace(
        &self,
        workspace: &str,
        filter: &ListFilter,
    ) -> anyhow::Result<Vec<Binding>> {
        let rows = self.db(|c| persistence::list_live_by_workspace(c, workspace, filter))?;
        let matches = |b: &Binding| {
            b.workspace_id == workspace
                && filter.agent_id.as_ref().is_none_or(|a| *a == b.agent_id)
                && filter
                    .definition_id
                    .as_ref()
                    .is_none_or(|d| b.definition_id.as_ref() == Some(d))
        };
        Ok(self.with_chats(rows, matches))
    }

    /// The workspace's live terminal agents without the chats, for the original's copy.
    pub fn terminal_bindings(&self, workspace: &str) -> anyhow::Result<Vec<Binding>> {
        let rows =
            self.db(|c| persistence::list_live_by_workspace(c, workspace, &ListFilter::default()))?;
        let mut inner = self.lock();
        Ok(rows
            .into_iter()
            .map(|b| with_runtime_state(&mut inner, b))
            .collect())
    }

    /// Every workspace that has or had a terminal agent: what the original's copy may hold.
    pub fn binding_workspaces(&self) -> anyhow::Result<Vec<String>> {
        self.db(|c| {
            let mut statement =
                c.prepare("select distinct workspace_id from terminal_agent_bindings")?;
            let rows = statement.query_map([], |row| row.get(0))?;
            rows.collect()
        })
    }

    /// `list`.
    pub fn list(&self) -> anyhow::Result<Vec<Binding>> {
        let rows = self.db(persistence::list_live)?;
        Ok(self.with_chats(rows, |_| true))
    }

    fn with_chats(&self, rows: Vec<Binding>, keep: impl Fn(&Binding) -> bool) -> Vec<Binding> {
        let mut inner = self.lock();
        let mut out: Vec<Binding> = rows
            .into_iter()
            .map(|b| with_runtime_state(&mut inner, b))
            .collect();
        let mut chats: Vec<&(u64, Binding)> = inner
            .chats
            .values()
            .filter(|(_, b)| keep(b) && !out.iter().any(|o| o.terminal_id == b.terminal_id))
            .collect();
        chats.sort_by_key(|(order, _)| *order);
        let chats: Vec<Binding> = chats.into_iter().map(|(_, b)| b.clone()).collect();
        out.extend(chats);
        out
    }

    /// `findActive`.
    pub fn find_active(
        &self,
        workspace: &str,
        agent: &str,
        definition: Option<&str>,
    ) -> anyhow::Result<Option<Binding>> {
        self.db(|c| persistence::find_live_active(c, workspace, agent, definition))
    }

    /// `endBinding`: out of the live view, its row kept and stamped ended.
    fn end_binding(&self, terminal: &str, reason: &str, ended_at: i64) -> anyhow::Result<()> {
        let mut inner = self.lock();
        let marked = self.db(|c| persistence::mark_ended(c, terminal, reason, ended_at))?;
        inner.subagents.remove(terminal);
        let existing = inner.by_terminal.remove(terminal);
        drop(inner);
        if let Some(workspace) = marked.or(existing.map(|e| e.workspace_id)) {
            self.changed(&workspace);
        }
        Ok(())
    }
}

/// `resolveDefaultAccountEnv`: the default account's folder for a Claude or Codex launch, none
/// for another preset, in the order the original's object has them. Without an app home only
/// the agent config's env is used.
pub(crate) fn default_account_env(
    conn: &Connection,
    app_home: Option<&Path>,
    preset: &str,
) -> anyhow::Result<Vec<(String, String)>> {
    let keys: &[&str] = match preset {
        "claude" => &["CLAUDE_CONFIG_DIR", "ORGANON_DEFAULT_CLAUDE_CONFIG_DIR"],
        "codex" => &[
            "ORGANON_AMBIENT_CODEX_HOME",
            "CODEX_HOME",
            "ORGANON_DEFAULT_CODEX_HOME",
        ],
        _ => return Ok(Vec::new()),
    };
    let Some(app_home) = app_home else {
        return Ok(Vec::new());
    };
    let ambient = crate::default_accounts::Ambient::of_this_host();
    let mut env = crate::default_accounts::env(app_home, conn, &ambient)?;
    Ok(keys
        .iter()
        .filter_map(|k| Some((k.to_string(), env.remove(*k)?)))
        .collect())
}

/// `pruneSubagents`: quiet children and ended ones past their retention go, on read.
fn prune(inner: &mut Inner, terminal: &str, now: i64) {
    let Some(roster) = inner.subagents.get_mut(terminal) else {
        return;
    };
    roster.retain(|s| match s.ended_at {
        None => s.last_event_at >= now - SUBAGENT_STALE_MS,
        Some(ended) => ended >= now - SUBAGENT_ENDED_RETENTION_MS,
    });
    if roster.is_empty() {
        inner.subagents.remove(terminal);
    }
}

/// `withRuntimeState`: what only memory knows (the account, the launch) and the live
/// subagents, oldest first.
fn with_runtime_state(inner: &mut Inner, mut binding: Binding) -> Binding {
    if let Some(memory) = inner.by_terminal.get(&binding.terminal_id)
        && memory.agent_id == binding.agent_id
        && memory.agent_session_id == binding.agent_session_id
    {
        binding.account = memory.account.clone();
        binding.launch_id = memory.launch_id.clone();
    }
    prune(inner, &binding.terminal_id, now());
    if let Some(roster) = inner.subagents.get(&binding.terminal_id) {
        let mut live: Vec<Subagent> = roster
            .iter()
            .filter(|s| s.ended_at.is_none())
            .cloned()
            .collect();
        live.sort_by_key(|s| s.started_at);
        if !live.is_empty() {
            binding.subagents = Some(live);
        }
    }
    binding
}
