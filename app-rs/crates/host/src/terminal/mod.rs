//! Terminals in the Rust host (phase 13, 6-4d-2a and 2b): the sessions this host keeps over
//! the pty daemon's, create, adopt and dispose taken one at a time per terminal, the `/terminal`
//! routes and WebSocket ([`routes`]), the reaper, the launch environment ([`launch`]), shell
//! readiness with the initial command ([`shell`]), and the screen mirror with its snapshot and
//! transcript ([`mirror`], [`modes`]). A port of host-service's `terminal/terminal.ts` without
//! agents and ports (6-4d-3), which reach it through [`Hooks`]. Nothing starts it yet; the switch
//! is 6-4d-4.

pub mod launch;
pub mod lifecycle;
pub mod mirror;
pub mod modes;
pub mod reaper;
pub mod routes;
pub mod session;
pub mod shell;
pub mod title;

#[cfg(test)]
mod tests;

use crate::pty_daemon::client::{DaemonClient, Event, Unavailable};
use crate::pty_daemon::probe::SessionInfo;
use crate::pty_daemon::supervisor::Supervisor;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};
use lifecycle::{Queue, Row, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Map, Value};
pub use session::{Client, Mirror, NoMirror, Pty, Session, Summary};
use session::{DEFAULT_COLS, DEFAULT_ROWS, MIN_COLS, MIN_ROWS, NewSession};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const FOLLOW_UP_ENTER_DELAY: Duration = Duration::from_millis(500);

/// Every command session's id starts so (phase 33): the host makes them, so none names a
/// workspace terminal, and the reaper knows a leftover one at once.
pub const COMMAND_PREFIX: &str = "cmd-";
/// A command session nothing attached to by then is killed.
pub const COMMAND_ATTACH_TIMEOUT: Duration = Duration::from_secs(60);

/// `sanitizePromptForPty` (agent-prompt-launch.ts): CSI and terminated OSC sequences and other
/// controls out, line ends as `\n`, tabs as four spaces.
pub fn sanitize_prompt_for_pty(prompt: &str) -> String {
    use regex::Regex;
    use std::sync::LazyLock;
    static CSI: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:\x1b\[|\x{9b})[0-?]*[ -/]*[@-~]").expect("valid"));
    static OSC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:\x1b\]|\x{9d})[^\x07\x1b\x{9c}\n]*(?:\x07|\x1b\\|\x{9c})").expect("valid")
    });
    static CONTROLS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x{9f}]").expect("valid"));
    let text = prompt.replace("\r\n", "\n").replace('\r', "\n");
    let text = CSI.replace_all(&text, "");
    let text = OSC.replace_all(&text, "");
    CONTROLS.replace_all(&text, "").replace('\t', "    ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorKind {
    SessionNotFound,
    SessionWrongWorkspace,
    SessionExited,
    SessionNotActive,
    WorkspaceNotFound,
    WorktreeGone,
    WorktreeInaccessible,
    /// The daemon did not answer; the same id may still come up, so retry.
    DaemonUnavailable,
    /// A broken install or a PTY that would not open: a retry fails the same way.
    TerminalStartFailed,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalError {
    pub kind: ErrorKind,
    pub error: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub transient: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub input_staged: bool,
}

fn fail(kind: ErrorKind, error: impl Into<String>) -> TerminalError {
    TerminalError {
        kind,
        error: error.into(),
        transient: false,
        input_staged: false,
    }
}

/// A daemon error: retryable when the daemon did not answer.
fn daemon_error(error: &anyhow::Error) -> TerminalError {
    let transient = error.is::<Unavailable>();
    TerminalError {
        transient,
        ..fail(
            if transient {
                ErrorKind::DaemonUnavailable
            } else {
                ErrorKind::TerminalStartFailed
            },
            error.to_string(),
        )
    }
}

fn wrong_workspace(terminal: &str, owner: Option<&str>, requested: &str) -> Option<TerminalError> {
    owner.filter(|o| *o != requested).map(|owner| {
        fail(
            ErrorKind::SessionWrongWorkspace,
            format!("Terminal session \"{terminal}\" belongs to workspace \"{owner}\", not \"{requested}\"."),
        )
    })
}

pub struct LaunchRequest {
    pub terminal_id: String,
    pub workspace_id: String,
    pub workspace_path: PathBuf,
    /// The project's repository, empty for a session workspace.
    pub root_path: String,
    pub cwd: PathBuf,
    pub theme_type: Option<String>,
    /// A command session: no default accounts and no attribution token, as v1 gave none.
    pub command_session: bool,
}

pub struct Launch {
    pub shell: String,
    pub argv: Vec<String>,
    pub env: Map<String, Value>,
    /// The launch prints OSC 133;A at its first prompt (`shellLaunchExpectsReadyMarker`).
    pub ready_marker: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExitEvent {
    pub workspace_id: String,
    pub terminal_id: String,
    pub exit_code: i64,
    pub signal: i64,
    pub occurred_at: i64,
}

/// What the terminals need from the parts ported later.
pub trait Hooks: Send + Sync + 'static {
    /// The shell, its arguments and environment ([`launch::HostLaunch`] in the app).
    fn launch(&self, request: LaunchRequest) -> BoxFuture<'static, anyhow::Result<Launch>>;
    /// What this machine's shells did with the ready marker (the app home's evidence file).
    fn shell_evidence(&self) -> Option<Arc<shell::Evidence>> {
        None
    }
    /// Where a long initial command or a fish prompt is staged.
    fn launch_dir(&self) -> PathBuf {
        std::env::temp_dir()
    }
    /// The screen mirror.
    fn mirror(&self, cols: u16, rows: u16) -> Box<dyn Mirror> {
        Box::new(mirror::VtMirror::new(cols, rows))
    }
    /// The agent's own conversation for a terminal it still runs in (`terminalHarnessSession`
    /// and `readHarnessTranscriptOffLoop`, 6-4d-3), at most `budget` characters.
    fn harness_transcript(
        &self,
        _terminal: &str,
        _budget: usize,
    ) -> BoxFuture<'static, Option<String>> {
        Box::pin(async { None })
    }
    /// The port scanner (6-4d-3).
    fn watch_ports(&self, _terminal: &str, _workspace: &str, _pid: i64) {}
    fn forget_ports(&self, _terminal: &str) {}
    fn watched_ports(&self) -> Vec<String> {
        Vec::new()
    }
    fn chat_port_terminal(&self, _terminal: &str) -> bool {
        false
    }
    /// Output, for the port scanner's hints.
    fn output(&self, _terminal: &str, _bytes: &[u8]) {}
    /// `terminal:lifecycle` on the event bus.
    fn exited(&self, _event: &ExitEvent) {}
    /// The daemon connection was lost with these sessions (the agents' daemon-loss sweep).
    fn daemon_lost(&self, _terminals: Vec<String>) {}
}

/// Where the daemon is: the supervisor's, or a socket given (tests).
pub enum DaemonSocket {
    Supervisor(Arc<Supervisor>),
    Fixed(PathBuf),
}

pub struct CreateOptions {
    pub terminal_id: String,
    pub workspace_id: String,
    pub theme_type: Option<String>,
    pub colors: Option<Value>,
    pub initial_command: Option<String>,
    pub cwd: Option<String>,
    /// Hidden sessions stay out of the pickers.
    pub listed: bool,
    pub cols: Option<Value>,
    pub rows: Option<Value>,
    /// Only take over a session the daemon has; never start one.
    pub adopt_only: bool,
    /// The separator a respawned shell's first replay gets.
    pub restored_notice: bool,
    /// A one-off command session (phase 33): no workspace row, `initial_command` run as
    /// `shell -l -c`, never restored.
    pub command_session: bool,
}

impl CreateOptions {
    pub fn new(terminal_id: &str, workspace_id: &str) -> Self {
        Self {
            terminal_id: terminal_id.to_owned(),
            workspace_id: workspace_id.to_owned(),
            theme_type: None,
            colors: None,
            initial_command: None,
            cwd: None,
            listed: true,
            cols: None,
            rows: None,
            adopt_only: false,
            restored_notice: false,
            command_session: false,
        }
    }

    /// A command session (phase 33): `command` runs as `shell -l -c`, or a login shell without
    /// one.
    pub fn command(terminal_id: &str, command: Option<String>, cwd: Option<String>) -> Self {
        Self {
            initial_command: command,
            cwd,
            listed: false,
            command_session: true,
            ..Self::new(terminal_id, "")
        }
    }
}

/// `TerminalTranscript`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    pub text: String,
    /// `harness`, `stream`, or `screen` when nothing was retained.
    pub source: &'static str,
    /// Raw retained bytes considered.
    pub stream_bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisposeResult {
    pub terminal_id: String,
    pub daemon_close_attempted: bool,
    pub daemon_close_succeeded: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceSession {
    pub terminal_id: String,
    pub workspace_id: String,
    pub pid: i64,
    pub title: Option<String>,
}

struct DaemonPty {
    client: Arc<DaemonClient>,
    id: String,
}

impl Pty for DaemonPty {
    fn write(&self, bytes: &[u8]) -> anyhow::Result<()> {
        self.client.input(&self.id, bytes)
    }

    fn resize(&self, cols: u16, rows: u16) {
        let _ = self.client.resize(&self.id, cols.into(), rows.into());
    }

    fn set_colors(&self, colors: &Value, reset_overrides: bool) {
        let _ = self.client.set_colors(&self.id, colors, reset_overrides);
    }

    fn close(&self) -> BoxFuture<'static, anyhow::Result<()>> {
        let (client, id) = (self.client.clone(), self.id.clone());
        async move { client.close(&id, "SIGHUP").await }.boxed()
    }
}

type Adoption = Shared<BoxFuture<'static, Result<Arc<Session>, TerminalError>>>;

pub struct Terminals {
    db_path: PathBuf,
    db: Mutex<Option<Connection>>,
    daemon: DaemonSocket,
    client: Mutex<Option<Arc<DaemonClient>>>,
    connecting: tokio::sync::Mutex<()>,
    pub hooks: Arc<dyn Hooks>,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    queue: Queue,
    adoptions: Mutex<HashMap<String, Adoption>>,
    ping_interval: Duration,
    sweeping: AtomicBool,
    command_attach_ms: std::sync::atomic::AtomicU64,
}

pub fn now() -> i64 {
    crate::pty_daemon::supervisor::now()
}

fn row(conn: &Connection, id: &str) -> rusqlite::Result<Option<Row>> {
    conn.query_row(
        "select status, origin_workspace_id, dispose_requested_at, created_at, custom_title
           from terminal_sessions where id = ?1",
        [id],
        |r| {
            Ok(Row {
                status: r.get(0)?,
                origin_workspace_id: r.get(1)?,
                dispose_requested_at: r.get(2)?,
                created_at: r.get(3)?,
                custom_title: r.get(4)?,
            })
        },
    )
    .optional()
}

pub(crate) fn rows(conn: &Connection) -> rusqlite::Result<HashMap<String, Row>> {
    let mut statement = conn.prepare(
        "select id, status, origin_workspace_id, dispose_requested_at, created_at, custom_title
           from terminal_sessions",
    )?;
    statement
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                Row {
                    status: r.get(1)?,
                    origin_workspace_id: r.get(2)?,
                    dispose_requested_at: r.get(3)?,
                    created_at: r.get(4)?,
                    custom_title: r.get(5)?,
                },
            ))
        })?
        .collect()
}

/// The end reason of the agent bound to a terminal whose shell exited with `signal`; 0 also
/// stands for unknown (an adopted pty after a daemon handoff reports no status).
pub(crate) fn exit_end_reason(signal: i64) -> &'static str {
    if signal == 0 {
        "detached"
    } else {
        "terminal-exited"
    }
}

/// `markTerminalAgentBindingEnded`.
pub(crate) fn mark_agent_ended(
    conn: &Connection,
    terminal: &str,
    reason: &str,
    ended_at: i64,
) -> rusqlite::Result<()> {
    crate::terminal_agents::persistence::mark_ended(conn, terminal, reason, ended_at).map(|_| ())
}

/// `getPathState`: stat refused or a directory that cannot be opened is inaccessible.
pub(crate) fn path_state(path: &Path) -> &'static str {
    use std::io::ErrorKind::PermissionDenied;
    match std::fs::metadata(path) {
        Err(e) if e.kind() == PermissionDenied => "inaccessible",
        Err(_) => "missing",
        Ok(m) if !m.is_dir() => "file",
        Ok(_) => match std::fs::File::open(path) {
            Err(e) if e.kind() == PermissionDenied => "inaccessible",
            _ => "directory",
        },
    }
}

/// A command session's folder: the one asked for when it is absolute and a directory, else home.
pub(crate) fn command_cwd(requested: Option<&str>, home: &Path) -> PathBuf {
    requested
        .map(Path::new)
        .filter(|p| p.is_absolute() && p.is_dir())
        .map_or_else(|| home.to_owned(), Path::to_owned)
}

fn resolve_cwd(requested: Option<&str>, worktree: &Path) -> PathBuf {
    let Some(requested) = requested.filter(|c| !c.is_empty()) else {
        return worktree.to_owned();
    };
    let path = if Path::new(requested).is_absolute() {
        PathBuf::from(requested)
    } else {
        worktree.join(requested.strip_prefix("./").unwrap_or(requested))
    };
    if path.exists() {
        path
    } else {
        worktree.to_owned()
    }
}

/// `hasRunningForegroundProcess`: the terminal's foreground group is not the shell's own.
fn has_foreground_process(pid: i64) -> bool {
    if pid <= 0 {
        return false;
    }
    let Ok(out) = std::process::Command::new("ps")
        .args(["-o", "tpgid=", "-o", "pgid=", "-p", &pid.to_string()])
        .output()
    else {
        return false;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut fields = text
        .split_whitespace()
        .map(|f| f.parse::<i64>().unwrap_or(0));
    match (fields.next(), fields.next()) {
        (Some(tpgid), Some(pgid)) if out.status.success() && tpgid > 0 && pgid > 0 => tpgid != pgid,
        _ => false,
    }
}

impl Terminals {
    pub fn new(db_path: PathBuf, daemon: DaemonSocket, hooks: Arc<dyn Hooks>) -> Arc<Self> {
        Self::with_ping_interval(db_path, daemon, hooks, session::CLIENT_PING_INTERVAL)
    }

    pub fn with_ping_interval(
        db_path: PathBuf,
        daemon: DaemonSocket,
        hooks: Arc<dyn Hooks>,
        ping_interval: Duration,
    ) -> Arc<Self> {
        Arc::new(Self {
            db_path,
            db: Mutex::new(None),
            daemon,
            client: Mutex::new(None),
            connecting: tokio::sync::Mutex::new(()),
            hooks,
            sessions: Mutex::default(),
            queue: Queue::default(),
            adoptions: Mutex::default(),
            ping_interval,
            sweeping: AtomicBool::new(false),
            command_attach_ms: std::sync::atomic::AtomicU64::new(
                u64::try_from(COMMAND_ATTACH_TIMEOUT.as_millis()).unwrap_or(u64::MAX),
            ),
        })
    }

    #[cfg(test)]
    pub(crate) fn set_command_attach_timeout(&self, timeout: Duration) {
        self.command_attach_ms.store(
            u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
    }

    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Session>>> {
        self.sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn session(&self, terminal: &str) -> Option<Arc<Session>> {
        self.map().get(terminal).cloned()
    }

    /// Runs on the host database, opened once.
    pub(crate) fn db<T>(
        &self,
        run: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> anyhow::Result<T> {
        let mut slot = self
            .db
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if slot.is_none() {
            *slot = Some(crate::db::open_read_write(&self.db_path)?);
        }
        let conn = slot
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("no database"))?;
        Ok(run(conn)?)
    }

    fn row(&self, terminal: &str) -> Option<Row> {
        self.db(|c| row(c, terminal)).ok().flatten()
    }

    /// The connection to the daemon, made once and made again after it is lost.
    pub async fn daemon(self: &Arc<Self>) -> anyhow::Result<Arc<DaemonClient>> {
        let cached = || {
            self.client
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
                .filter(|c| c.is_connected())
        };
        if let Some(client) = cached() {
            return Ok(client);
        }
        let _turn = self.connecting.lock().await;
        if let Some(client) = cached() {
            return Ok(client);
        }
        let socket = match &self.daemon {
            DaemonSocket::Fixed(path) => path.clone(),
            DaemonSocket::Supervisor(supervisor) => supervisor.ensure().await?.socket_path,
        };
        let client = Arc::new(DaemonClient::connect(&socket).await?);
        *self
            .client
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(client.clone());
        let weak = Arc::downgrade(self);
        let watched = client.clone();
        tokio::spawn(async move {
            watched.disconnected().await;
            let Some(me) = weak.upgrade() else { return };
            eprintln!("[host-service] pty-daemon disconnected");
            let mut slot = me
                .client
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if slot.as_ref().is_some_and(|c| Arc::ptr_eq(c, &watched)) {
                *slot = None;
            }
            drop(slot);
            me.daemon_lost();
        });
        Ok(client)
    }

    /// Every client is closed so the renderers reconnect and adopt again from the daemon.
    fn daemon_lost(&self) {
        let sessions: Vec<Arc<Session>> = self.map().drain().map(|(_, s)| s).collect();
        if sessions.is_empty() {
            return;
        }
        eprintln!(
            "[terminal] pty-daemon disconnected; closing {} terminal WS socket(s) to trigger renderer reconnect",
            sessions.len()
        );
        self.hooks
            .daemon_lost(sessions.iter().map(|s| s.terminal_id.clone()).collect());
        for session in sessions {
            session.close_clients(1011, "pty-daemon disconnected");
            session.left_map();
        }
    }

    pub fn is_live(&self, terminal: &str) -> bool {
        self.session(terminal).is_some_and(|s| !s.exited())
    }

    pub fn has_running_process(&self, terminal: &str, workspace: &str) -> bool {
        self.session(terminal)
            .filter(|s| !s.exited() && s.workspace_id == workspace)
            .is_some_and(|s| has_foreground_process(s.pid))
    }

    pub fn pending_workspace(&self, terminal: &str) -> Option<String> {
        self.queue.workspace(terminal)
    }

    pub fn list(&self, workspace: Option<&str>, include_exited: bool) -> Vec<Summary> {
        let sessions: Vec<Arc<Session>> = self.map().values().cloned().collect();
        let mut list: Vec<Summary> = sessions
            .iter()
            .filter(|s| s.listed() && workspace.is_none_or(|w| s.workspace_id == w))
            .map(|s| s.summary())
            .filter(|s| include_exited || !s.exited)
            .collect();
        list.sort_by_key(|s| s.created_at);
        list
    }

    /// The sessions in memory, then every other live daemon session with an active row: a
    /// session the daemon kept across a restart is listed before anything attaches to it.
    pub async fn list_live(self: &Arc<Self>, workspace: Option<&str>) -> Vec<Summary> {
        let alive = match self.daemon().await {
            Ok(daemon) => daemon.list().await.ok(),
            Err(_) => None,
        };
        let mut known = self.list(workspace, false);
        let Some(alive) = alive else {
            eprintln!(
                "[terminal] listLiveTerminalSessions: daemon unreachable, serving in-memory view"
            );
            return known;
        };
        let rows = self.db(rows).unwrap_or_default();
        let mut extra: Vec<Summary> = alive
            .iter()
            .filter(|s| s.alive && self.session(&s.id).is_none())
            .filter_map(|s| {
                let row = rows.get(&s.id)?;
                let owner = row.origin_workspace_id.clone()?;
                (workspace.is_none_or(|w| w == owner)
                    && lifecycle::state(Some(row)) == State::Active)
                    .then(|| Summary {
                        terminal_id: s.id.clone(),
                        workspace_id: owner,
                        created_at: row.created_at.unwrap_or(0),
                        exited: false,
                        exit_code: 0,
                        attached: false,
                        title: row.custom_title.clone(),
                        custom_title: row.custom_title.clone(),
                    })
            })
            .collect();
        known.append(&mut extra);
        known
    }

    pub fn write_input(
        &self,
        terminal: &str,
        workspace: &str,
        data: &str,
    ) -> Result<(), TerminalError> {
        let session = self
            .session(terminal)
            .ok_or_else(|| fail(ErrorKind::SessionNotFound, "Terminal session not found"))?;
        if session.workspace_id != workspace {
            return Err(fail(
                ErrorKind::SessionWrongWorkspace,
                "Terminal session does not belong to this workspace",
            ));
        }
        if session.exited() {
            return Err(fail(
                ErrorKind::SessionExited,
                "Terminal session has exited",
            ));
        }
        let _ = session.write(data.as_bytes());
        Ok(())
    }

    /// `snapshotSession`: the mirrored screen of a terminal, adopting it when needed.
    pub async fn snapshot(
        self: &Arc<Self>,
        terminal: &str,
        workspace: &str,
        max_lines: Option<usize>,
    ) -> Result<mirror::Snapshot, TerminalError> {
        Ok(self
            .get_or_adopt(terminal, workspace)
            .await?
            .snapshot(max_lines))
    }

    /// `transcriptSession`: recent output as text for another agent. The agent's own store
    /// first while it still runs in the terminal, then the retained stream replayed, then the
    /// screen.
    pub async fn transcript(
        self: &Arc<Self>,
        terminal: &str,
        workspace: &str,
        max_chars: Option<usize>,
    ) -> Result<Transcript, TerminalError> {
        let session = self.get_or_adopt(terminal, workspace).await?;
        let budget = max_chars.unwrap_or(mirror::HANDOFF_MAX_CHARS);
        if let Some(text) = self.hooks.harness_transcript(terminal, budget).await {
            return Ok(Transcript {
                text: mirror::bound_transcript(&text, budget),
                source: "harness",
                stream_bytes: 0,
            });
        }
        let raw = session.retained();
        let screen = session.snapshot(None);
        if !raw.is_empty() {
            let stream = String::from_utf8_lossy(&raw).into_owned();
            let (cols, rows) = (screen.cols, screen.rows);
            // Replaying a long stream is CPU work; it stays off the async threads.
            let rebuilt = tokio::task::spawn_blocking(move || {
                mirror::reconstruct_transcript(&stream, cols, rows)
            })
            .await
            .unwrap_or_default();
            let text = mirror::bound_transcript(&rebuilt, budget);
            if !text.trim().is_empty() {
                return Ok(Transcript {
                    text,
                    source: "stream",
                    stream_bytes: raw.len(),
                });
            }
        }
        Ok(Transcript {
            text: mirror::bounded_session_transcript(&screen.text, budget).unwrap_or_default(),
            source: "screen",
            stream_bytes: raw.len(),
        })
    }

    /// Text and an Enter half a second later, taking turns with other sends to the terminal.
    pub async fn write_message(
        self: &Arc<Self>,
        terminal: &str,
        workspace: &str,
        text: &str,
        submit: bool,
    ) -> Result<(), TerminalError> {
        let session = self.get_or_adopt(terminal, workspace).await?;
        let exited = || fail(ErrorKind::SessionExited, "Terminal session has exited");
        if session.exited() {
            return Err(exited());
        }
        let _turn = session.writes.lock().await;
        if session.exited() {
            return Err(exited());
        }
        let framed = if session.bracketed_paste() {
            format!("\x1b[200~{text}\x1b[201~")
        } else {
            text.to_owned()
        };
        if !submit {
            let _ = session.write(framed.as_bytes());
            return Ok(());
        }
        if !text.is_empty() {
            let _ = session.write(framed.as_bytes());
            tokio::time::sleep(FOLLOW_UP_ENTER_DELAY).await;
            if session.exited() {
                return Err(TerminalError {
                    input_staged: true,
                    ..exited()
                });
            }
        }
        let _ = session.write(b"\r");
        Ok(())
    }

    /// `writeSessionMessage` for an agent: the prompt cleaned of controls, always bracketed, and
    /// written only while `is_current` (the binding it was meant for still runs there).
    pub async fn write_agent_message(
        self: &Arc<Self>,
        terminal: &str,
        workspace: &str,
        text: &str,
        submit: bool,
        is_current: impl Fn() -> bool,
    ) -> Result<(), TerminalError> {
        let session = self.get_or_adopt(terminal, workspace).await?;
        let exited = || fail(ErrorKind::SessionExited, "Terminal session has exited");
        let stale = |staged: bool| TerminalError {
            input_staged: staged,
            ..fail(
                ErrorKind::SessionNotActive,
                "Terminal input target is no longer current",
            )
        };
        if session.exited() {
            return Err(exited());
        }
        let _turn = session.writes.lock().await;
        if !is_current() {
            return Err(stale(false));
        }
        if session.exited() {
            return Err(exited());
        }
        let failed = |error: anyhow::Error| TerminalError {
            input_staged: true,
            ..fail(ErrorKind::SessionNotActive, error.to_string())
        };
        let framed = format!("\x1b[200~{}\x1b[201~", sanitize_prompt_for_pty(text));
        if !submit {
            return session.write(framed.as_bytes()).map_err(failed);
        }
        if !text.is_empty() {
            session.write(framed.as_bytes()).map_err(failed)?;
            tokio::time::sleep(FOLLOW_UP_ENTER_DELAY).await;
            if session.exited() {
                return Err(TerminalError {
                    input_staged: true,
                    ..exited()
                });
            }
        }
        if !is_current() {
            return Err(stale(!text.is_empty()));
        }
        session.write(b"\r").map_err(|error| TerminalError {
            input_staged: !text.is_empty(),
            ..failed(error)
        })
    }

    /// The name is the row's; a session in memory is caught up so its clients see it at once.
    pub fn rename(&self, terminal: &str, custom_title: Option<String>) -> anyhow::Result<()> {
        self.db(|c| {
            c.execute(
                "update terminal_sessions set custom_title = ?2 where id = ?1",
                params![terminal, custom_title],
            )
        })?;
        if let Some(session) = self.session(terminal) {
            session.rename(custom_title);
        }
        Ok(())
    }

    pub fn record_attach(&self, terminal: &str) {
        let _ = self.db(|c| {
            c.execute(
                "update terminal_sessions set last_attached_at = ?2 where id = ?1",
                params![terminal, now()],
            )
        });
    }

    /// Pings every client on an interval, from the first attach on.
    pub fn start_sweep(self: &Arc<Self>) {
        if self.sweeping.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak = Arc::downgrade(self);
        let interval = self.ping_interval;
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(interval);
            tick.tick().await;
            loop {
                tick.tick().await;
                let Some(me) = weak.upgrade() else { return };
                let sessions: Vec<Arc<Session>> = me.map().values().cloned().collect();
                for session in sessions {
                    session.sweep();
                }
            }
        });
    }

    /// Creates the terminal, or adopts the daemon's session of that id.
    pub async fn create(
        self: &Arc<Self>,
        opts: CreateOptions,
    ) -> Result<Arc<Session>, TerminalError> {
        let record = self.row(&opts.terminal_id);
        let owner = record
            .as_ref()
            .and_then(|r| r.origin_workspace_id.clone())
            .or_else(|| self.queue.workspace(&opts.terminal_id));
        if let Some(error) =
            wrong_workspace(&opts.terminal_id, owner.as_deref(), &opts.workspace_id)
        {
            return Err(error);
        }
        let terminal = opts.terminal_id.clone();
        let workspace = record.is_none().then(|| opts.workspace_id.clone());
        // Run to the end even when the caller goes: a create cut between the daemon's open and
        // the row would leave a shell no one owns.
        let me = self.clone();
        tokio::spawn(async move {
            me.queue
                .run(&terminal, workspace.as_deref(), me.create_unlocked(opts))
                .await
        })
        .await
        .unwrap_or_else(|e| Err(fail(ErrorKind::TerminalStartFailed, e.to_string())))
    }

    async fn create_unlocked(
        self: &Arc<Self>,
        opts: CreateOptions,
    ) -> Result<Arc<Session>, TerminalError> {
        let id = opts.terminal_id.as_str();
        let ended =
            |r: Option<&Row>| matches!(lifecycle::state(r), State::Disposed | State::Exited);
        let record = self.row(id);
        if ended(record.as_ref()) {
            return Err(fail(
                ErrorKind::SessionExited,
                format!("Terminal session \"{id}\" has ended; create a new terminal id."),
            ));
        }
        if let Some(existing) = self.session(id) {
            if let Some(error) =
                wrong_workspace(id, Some(&existing.workspace_id), &opts.workspace_id)
            {
                return Err(error);
            }
            if existing.command != opts.command_session {
                return Err(fail(
                    ErrorKind::SessionWrongWorkspace,
                    format!("Terminal session \"{id}\" is not a command session."),
                ));
            }
            if opts.command_session {
                return Ok(existing);
            }
            if opts.listed {
                existing.set_listed();
            }
            if let Some(command) = opts.initial_command.as_deref().filter(|c| !c.is_empty()) {
                shell::queue_initial_command(&existing, command, self.hooks.launch_dir());
            }
            return Ok(existing);
        }
        let owner = record
            .as_ref()
            .and_then(|r| r.origin_workspace_id.as_deref());
        if let Some(error) = wrong_workspace(id, owner, &opts.workspace_id) {
            return Err(error);
        }
        if opts.command_session && !id.starts_with(COMMAND_PREFIX) {
            return Err(fail(
                ErrorKind::SessionWrongWorkspace,
                format!("A command session id starts with \"{COMMAND_PREFIX}\"."),
            ));
        }
        let (worktree, root_path, cwd) = if opts.command_session {
            let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from);
            let cwd = command_cwd(opts.cwd.as_deref(), &home);
            (cwd.clone(), String::new(), cwd)
        } else {
            self.workspace_launch(&opts)?
        };
        let cols = session::dimension(opts.cols.as_ref(), MIN_COLS, DEFAULT_COLS);
        let rows = session::dimension(opts.rows.as_ref(), MIN_ROWS, DEFAULT_ROWS);

        let mut launch = self
            .hooks
            .launch(LaunchRequest {
                terminal_id: id.to_owned(),
                workspace_id: opts.workspace_id.clone(),
                workspace_path: worktree.clone(),
                root_path,
                cwd: cwd.clone(),
                theme_type: opts.theme_type.clone(),
                command_session: opts.command_session,
            })
            .await
            .map_err(|e| fail(ErrorKind::TerminalStartFailed, e.to_string()))?;
        // The command is the shell's own, so the shell ends with it and its exit code is the
        // command's; nothing waits for a prompt.
        let command = opts.initial_command.as_deref().filter(|c| !c.is_empty());
        if opts.command_session
            && let Some(command) = command
        {
            launch.argv = vec!["-l".into(), "-c".into(), command.to_owned()];
            launch.ready_marker = false;
        }
        self.start(id, &opts, launch, cwd, cols, rows).await
    }

    /// A workspace terminal's worktree, project root and folder.
    fn workspace_launch(
        &self,
        opts: &CreateOptions,
    ) -> Result<(PathBuf, String, PathBuf), TerminalError> {
        let workspace: Option<(String, Option<String>)> = self
            .db(|c| {
                c.query_row(
                    "select worktree_path, project_id from workspaces where id = ?1",
                    [&opts.workspace_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
            })
            .ok()
            .flatten();
        let Some((worktree, project)) = workspace else {
            return Err(fail(ErrorKind::WorkspaceNotFound, "Workspace not found"));
        };
        let worktree = PathBuf::from(worktree);
        match path_state(&worktree) {
            "inaccessible" => {
                return Err(fail(
                    ErrorKind::WorktreeInaccessible,
                    crate::procedures::git_write::inaccessible(Some(
                        &worktree.display().to_string(),
                    )),
                ));
            }
            "missing" => {
                return Err(fail(
                    ErrorKind::WorktreeGone,
                    format!(
                        "Workspace worktree no longer exists: {}",
                        worktree.display()
                    ),
                ));
            }
            _ => {}
        }
        let root_path = project
            .and_then(|p| {
                self.db(|c| {
                    c.query_row("select repo_path from projects where id = ?1", [&p], |r| {
                        r.get::<_, Option<String>>(0)
                    })
                    .optional()
                })
                .ok()
                .flatten()
                .flatten()
            })
            .unwrap_or_default();
        let cwd = resolve_cwd(opts.cwd.as_deref(), &worktree);
        Ok((worktree, root_path, cwd))
    }

    /// Opens (or adopts) the daemon's session and keeps it in the map.
    async fn start(
        self: &Arc<Self>,
        id: &str,
        opts: &CreateOptions,
        launch: Launch,
        cwd: PathBuf,
        mut cols: u16,
        mut rows: u16,
    ) -> Result<Arc<Session>, TerminalError> {
        let ended =
            |r: Option<&Row>| matches!(lifecycle::state(r), State::Disposed | State::Exited);
        let daemon = self.daemon().await.map_err(|e| daemon_error(&e))?;
        let find = |list: Vec<SessionInfo>| list.into_iter().find(|s| s.id == id && s.alive);
        let mut adopted = None;
        let pid = if opts.adopt_only {
            let found = find(daemon.list().await.map_err(|e| daemon_error(&e))?);
            let Some(found) = found else {
                return Err(fail(
                    ErrorKind::SessionNotActive,
                    format!(
                        "Terminal session \"{id}\" is not active; create it before connecting."
                    ),
                ));
            };
            adopted = Some(found);
            None
        } else {
            let mut meta = serde_json::json!({"shell":launch.shell,"argv":launch.argv,
                "cwd":cwd.display().to_string(),"cols":cols,"rows":rows,"env":launch.env});
            if let Some(colors) = &opts.colors {
                meta["colors"] = colors.clone();
            }
            match daemon.open(id, meta).await {
                Ok(pid) => Some(pid),
                // After a host restart the daemon may own this session already: adopt it. Never
                // for a command session, whose socket close would kill what it adopted.
                Err(error)
                    if !opts.command_session
                        && error.to_string().contains("session already exists") =>
                {
                    let found = find(daemon.list().await.map_err(|e| daemon_error(&e))?);
                    adopted = Some(found.ok_or_else(|| daemon_error(&error))?);
                    None
                }
                Err(error) => return Err(daemon_error(&error)),
            }
        };
        let pid = match (&adopted, pid) {
            (Some(found), _) => {
                // The session's belief must match the kernel's, or a reanchor misjudges whether
                // a resize repaints.
                cols = session::dimension(Some(&found.cols.into()), MIN_COLS, cols);
                rows = session::dimension(Some(&found.rows.into()), MIN_ROWS, rows);
                println!(
                    "[terminal] adopted existing daemon session {id} pid={}",
                    found.pid
                );
                found.pid
            }
            (None, pid) => pid.unwrap_or_default(),
        };
        if ended(self.row(id).as_ref()) {
            let _ = daemon.close(id, "SIGHUP").await;
            return Err(fail(
                ErrorKind::SessionExited,
                format!("Terminal session \"{id}\" ended during creation."),
            ));
        }
        let created_at = now();
        // The name stays: the update leaves `custom_title` alone, and it is read back. A command
        // session has no row: nothing restores or reaps it by one.
        let custom_title = if opts.command_session {
            None
        } else {
            self.db(|c| {
                c.execute(
                    "insert into terminal_sessions (id, origin_workspace_id, status, created_at)
                     values (?1, ?2, 'active', ?3)
                     on conflict(id) do update set origin_workspace_id = ?2, status = 'active',
                       created_at = ?3, ended_at = null",
                    params![id, opts.workspace_id, created_at],
                )?;
                c.query_row(
                    "select custom_title from terminal_sessions where id = ?1",
                    [id],
                    |r| r.get::<_, Option<String>>(0),
                )
            })
            .map_err(|e| fail(ErrorKind::TerminalStartFailed, e.to_string()))?
        };
        let pty: Arc<dyn Pty> = Arc::new(DaemonPty {
            client: daemon.clone(),
            id: id.to_owned(),
        });
        let session = Session::new(
            NewSession {
                terminal_id: id.to_owned(),
                workspace_id: opts.workspace_id.clone(),
                created_at,
                pid,
                cols,
                rows,
                listed: opts.listed,
                custom_title,
                // An adopted session kept its shell: nothing was restored.
                restored_notice: opts.restored_notice && adopted.is_none(),
                command: opts.command_session,
                mirror: self.hooks.mirror(cols, rows),
                shell: shell::Ready::new(
                    &launch.shell,
                    launch.ready_marker,
                    adopted.is_some(),
                    self.hooks.shell_evidence(),
                ),
            },
            pty,
        );
        self.map().insert(id.to_owned(), session.clone());
        if !opts.command_session {
            self.hooks.watch_ports(id, &opts.workspace_id, pid);
        }
        // Sized to this machine: where the profile never prints the marker, the full wait would
        // be every launch's delay.
        if opts.command_session {
            let weak = Arc::downgrade(self);
            let waiting = Arc::downgrade(&session);
            let wait = Duration::from_millis(self.command_attach_ms.load(Ordering::Relaxed));
            tokio::spawn(async move {
                tokio::time::sleep(wait).await;
                let (Some(me), Some(session)) = (weak.upgrade(), waiting.upgrade()) else {
                    return;
                };
                if me
                    .session(&session.terminal_id)
                    .is_some_and(|s| Arc::ptr_eq(&s, &session))
                    && !session.summary().attached
                {
                    me.dispose(&session.terminal_id);
                }
            });
        }
        if let Some(wait) = session.shell.timeout() {
            let waiting = Arc::downgrade(&session);
            tokio::spawn(async move {
                tokio::time::sleep(wait).await;
                if let Some(session) = waiting.upgrade() {
                    session.shell.time_out_with(|held| session.output(held));
                }
            });
        }

        // The replay carries the screen; the checkpoint after it restores the modes.
        let mut subscription = match daemon.subscribe(id, true, true) {
            Ok(subscription) => subscription,
            Err(error) => {
                let mut map = self.map();
                if map.get(id).is_some_and(|s| Arc::ptr_eq(s, &session)) {
                    map.remove(id);
                }
                drop(map);
                session.left_map();
                self.hooks.forget_ports(id);
                return Err(daemon_error(&error));
            }
        };
        let weak = Arc::downgrade(self);
        let reading = session.clone();
        let reader = tokio::spawn(async move {
            while let Some(event) = subscription.events.recv().await {
                match event {
                    // The ready marker is taken out before anyone sees the output.
                    Event::Output(chunk) => reading.shell.pass(&chunk, |bytes| {
                        if let Some(me) = weak.upgrade() {
                            me.hooks.output(&reading.terminal_id, bytes);
                        }
                        reading.output(bytes);
                    }),
                    Event::ReplayComplete(modes) => reading.restore_modes(&modes),
                    Event::Exit { code, signal } => {
                        if let Some(me) = weak.upgrade() {
                            me.exited(&reading, code.unwrap_or(0), signal.unwrap_or(0));
                        }
                    }
                }
            }
        });
        *session
            .reader
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(reader);
        // shortcut: a daemon without mode snapshots (before protocol 2's checkpoint) is taken
        // as replayed at once; the bundled daemon has them.
        if daemon.mode_snapshots {
            let waiting = daemon.clone();
            let owned = id.to_owned();
            let settled = async move {
                waiting
                    .wait_for_replay(&owned)
                    .await
                    .map_err(|e| (e.to_string(), e.is::<Unavailable>()))
            }
            .boxed()
            .shared();
            *session
                .replay
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(settled);
        }
        if adopted.is_none()
            && !opts.command_session
            && let Some(command) = opts.initial_command.as_deref().filter(|c| !c.is_empty())
        {
            shell::queue_initial_command(&session, command, self.hooks.launch_dir());
        }
        Ok(session)
    }

    fn exited(&self, session: &Arc<Session>, code: i64, signal: i64) {
        let id = session.terminal_id.as_str();
        if !self.session(id).is_some_and(|s| Arc::ptr_eq(&s, session)) {
            return;
        }
        session.shell.cancel();
        let at = now();
        if !self.hooks.chat_port_terminal(id) {
            self.hooks.forget_ports(id);
        }
        let _ = self.db(|c| {
            c.execute(
                "update terminal_sessions set status = 'exited', ended_at = ?2
                  where id = ?1 and status = 'active' and dispose_requested_at is null",
                params![id, at],
            )
        });
        // A shell that exits by itself ran `exit`: the user ended the agent's terminal, so it is
        // not resumed. Signal 0 or unknown (an adopted pty after a daemon handoff reports every
        // exit without a status) counts as such a self-exit. A shell killed by a signal took the
        // agent with it: unless its hook said goodbye, it can be resumed.
        let reason = exit_end_reason(signal);
        if let Err(error) = self.db(|c| mark_agent_ended(c, id, reason, at)) {
            eprintln!("[terminal] failed to mark agent binding ended for {id}: {error}");
        }
        session.exit(code, signal);
        if session.command {
            return;
        }
        self.hooks.exited(&ExitEvent {
            workspace_id: session.workspace_id.clone(),
            terminal_id: id.to_owned(),
            exit_code: code,
            signal,
            occurred_at: at,
        });
    }

    /// Waits for the session's replay; a failed one takes the session out of the map.
    pub async fn wait_for_replay(
        &self,
        session: Arc<Session>,
    ) -> Result<Arc<Session>, TerminalError> {
        let settled = session
            .replay
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let Some(settled) = settled else {
            return Ok(session);
        };
        match settled.await {
            Ok(()) => Ok(session),
            Err((message, transient)) => {
                let mut map = self.map();
                if map
                    .get(&session.terminal_id)
                    .is_some_and(|s| Arc::ptr_eq(s, &session))
                {
                    map.remove(&session.terminal_id);
                    drop(map);
                    session.left_map();
                }
                Err(TerminalError {
                    transient,
                    ..fail(
                        if transient {
                            ErrorKind::DaemonUnavailable
                        } else {
                            ErrorKind::TerminalStartFailed
                        },
                        message,
                    )
                })
            }
        }
    }

    /// The session for headless input or reads: after a host restart the map is empty while the
    /// daemon keeps the shell, so a miss is adopted, by one caller at a time.
    pub async fn get_or_adopt(
        self: &Arc<Self>,
        terminal: &str,
        workspace: &str,
    ) -> Result<Arc<Session>, TerminalError> {
        loop {
            if let Some(existing) = self.session(terminal) {
                if existing.workspace_id != workspace {
                    return Err(fail(
                        ErrorKind::SessionWrongWorkspace,
                        "Terminal session does not belong to this workspace",
                    ));
                }
                return self.wait_for_replay(existing).await;
            }
            let pending = self
                .adoptions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(terminal)
                .cloned();
            if let Some(pending) = pending {
                // Then resolve again, so this caller checks its own workspace.
                let _ = pending.await;
                continue;
            }
            let me = self.clone();
            let mut opts = CreateOptions::new(terminal, workspace);
            opts.adopt_only = true;
            let id = terminal.to_owned();
            // The entry goes before the result is out, so a waiter that resolves again never
            // finds the finished attempt; its own task keeps it going when callers leave.
            let attempt = async move {
                let result = match me.create(opts).await {
                    Ok(session) => me.wait_for_replay(session).await,
                    Err(error) => Err(error),
                };
                me.adoptions
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(&id);
                result
            }
            .boxed()
            .shared();
            self.adoptions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(terminal.to_owned(), attempt.clone());
            tokio::spawn(attempt.clone());
            return attempt.await;
        }
    }

    /// Kills the terminal and marks its row; returns at once (`disposeSession`).
    pub fn dispose(self: &Arc<Self>, terminal: &str) {
        let _ = self.db(|c| mark_agent_ended(c, terminal, "disposed", now()));
        let me = self.clone();
        let terminal = terminal.to_owned();
        tokio::spawn(async move {
            let result = me.dispose_and_wait(&terminal).await;
            if !result.daemon_close_succeeded {
                eprintln!("[terminal] disposeSession daemon close failed for {terminal}");
            }
        });
    }

    /// The row gets its intent to kill first, so a failed kill is retried by the reaper.
    pub async fn dispose_and_wait(self: &Arc<Self>, terminal: &str) -> DisposeResult {
        if self.session(terminal).is_some_and(|s| s.command) {
            return self
                .queue
                .run(terminal, None, self.dispose_unlocked(terminal))
                .await;
        }
        let at = now();
        let _ = self.db(|c| {
            c.execute(
                "insert into terminal_sessions (id, status, created_at, dispose_requested_at)
                 values (?1, 'disposed', ?2, ?2)
                 on conflict(id) do update set dispose_requested_at = ?2
                   where dispose_requested_at is null",
                params![terminal, at],
            )
        });
        self.queue
            .run(terminal, None, self.dispose_unlocked(terminal))
            .await
    }

    async fn dispose_unlocked(self: &Arc<Self>, terminal: &str) -> DisposeResult {
        let session = self.map().remove(terminal);
        let is_unknown = |e: &anyhow::Error| e.to_string().contains("unknown session:");
        let (attempted, succeeded) = match &session {
            Some(session) => {
                session.close_clients(1000, "Session disposed");
                let exited = session.exited();
                session.left_map();
                if exited {
                    (false, true)
                } else {
                    match session.close_pty().await {
                        Ok(()) => (true, true),
                        Err(error) => (true, is_unknown(&error)),
                    }
                }
            }
            None => self.close_by_id(terminal).await,
        };
        if !self.hooks.chat_port_terminal(terminal) {
            self.hooks.forget_ports(terminal);
        }
        if succeeded {
            let ended = now();
            let _ = self.db(|c| {
                c.execute(
                    "update terminal_sessions set status = 'disposed', ended_at = ?2 where id = ?1",
                    params![terminal, ended],
                )
            });
            // The reader is gone, so the exit is announced here.
            if let Some(session) = session.filter(|s| !s.exited() && !s.command) {
                self.hooks.exited(&ExitEvent {
                    workspace_id: session.workspace_id.clone(),
                    terminal_id: terminal.to_owned(),
                    exit_code: 0,
                    signal: 0,
                    occurred_at: ended,
                });
            }
        }
        DisposeResult {
            terminal_id: terminal.to_owned(),
            daemon_close_attempted: attempted,
            daemon_close_succeeded: succeeded,
        }
    }

    /// Kills every command session: at host stop, as nothing restores them (phase 33).
    pub async fn close_command_sessions(self: &Arc<Self>) {
        let ids: Vec<String> = self
            .map()
            .values()
            .filter(|s| s.command)
            .map(|s| s.terminal_id.clone())
            .collect();
        for id in ids {
            self.dispose_and_wait(&id).await;
        }
    }

    /// A session this host never had: closed on a connection of its own, without starting a
    /// daemon. No daemon means nothing to close.
    async fn close_by_id(&self, terminal: &str) -> (bool, bool) {
        let socket = match &self.daemon {
            DaemonSocket::Fixed(path) => Some(path.clone()),
            DaemonSocket::Supervisor(supervisor) => supervisor.reachable_socket(),
        };
        let Some(socket) = socket else {
            return (false, true);
        };
        let connected =
            tokio::time::timeout(Duration::from_secs(1), DaemonClient::connect(&socket)).await;
        let Ok(Ok(client)) = connected else {
            return (true, false);
        };
        let result = client.close(terminal, "SIGHUP").await;
        client.dispose().await;
        match result {
            Ok(()) => (true, true),
            Err(error) => (true, error.to_string().contains("unknown session:")),
        }
    }

    /// Every terminal of the workspace, then the rows of the dead ones; a row still active is a
    /// failed kill the reaper keeps.
    pub async fn dispose_workspace(self: &Arc<Self>, workspace: &str) -> (usize, usize) {
        let ids: Vec<String> = self
            .db(|c| {
                let mut statement = c.prepare(
                    "select id from terminal_sessions
                      where origin_workspace_id = ?1 and status != 'disposed'",
                )?;
                statement.query_map([workspace], |r| r.get(0))?.collect()
            })
            .unwrap_or_default();
        let (mut terminated, mut failed) = (0, 0);
        for id in ids {
            if self.dispose_and_wait(&id).await.daemon_close_succeeded {
                terminated += 1;
            } else {
                failed += 1;
            }
        }
        let _ = self.db(|c| {
            c.execute(
                "delete from terminal_sessions where origin_workspace_id = ?1 and status != 'active'",
                [workspace],
            )
        });
        (terminated, failed)
    }

    pub async fn dispose_worktree(self: &Arc<Self>, worktree: &str) -> (usize, usize) {
        let ids: Vec<String> = self
            .db(|c| {
                let mut statement =
                    c.prepare("select id from workspaces where worktree_path = ?1")?;
                statement.query_map([worktree], |r| r.get(0))?.collect()
            })
            .unwrap_or_default();
        let (mut terminated, mut failed) = (0, 0);
        for id in ids {
            let (t, f) = self.dispose_workspace(&id).await;
            terminated += t;
            failed += f;
        }
        (terminated, failed)
    }

    /// Live daemon sessions with an active row, for the resource monitor. Empty when the daemon
    /// does not answer.
    pub async fn resource_sessions(self: &Arc<Self>) -> Vec<ResourceSession> {
        let listed = match self.daemon().await {
            Ok(daemon) => daemon.list().await,
            Err(error) => Err(error),
        };
        let live: Vec<SessionInfo> = match listed {
            Ok(list) => list
                .into_iter()
                .filter(|s| s.alive && !s.id.is_empty() && s.pid > 0)
                .collect(),
            Err(error) => {
                eprintln!("[terminal] Failed to list resource sessions: {error}");
                return Vec::new();
            }
        };
        let rows = self.db(rows).unwrap_or_default();
        live.into_iter()
            .filter_map(|s| {
                let row = rows.get(&s.id).filter(|r| r.status == "active")?;
                let workspace = row.origin_workspace_id.clone().filter(|w| !w.is_empty())?;
                Some(ResourceSession {
                    title: self.session(&s.id).and_then(|x| x.title()),
                    terminal_id: s.id,
                    workspace_id: workspace,
                    pid: s.pid,
                })
            })
            .collect()
    }

    pub(crate) fn alive_ids(list: &[SessionInfo]) -> HashSet<String> {
        list.iter()
            .filter(|s| s.alive)
            .map(|s| s.id.clone())
            .collect()
    }
}
