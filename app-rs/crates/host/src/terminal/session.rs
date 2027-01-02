//! One terminal and the clients attached to it (the session half of host-service's
//! `terminal/terminal.ts`): the output ring that catches a client up byte for byte, the legacy
//! replay buffer, the size taken from the visible clients, focus, colors, titles, and pings.

use super::title::TitleScan;
use futures_util::future::{BoxFuture, Shared};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, mpsc};

/// What a client that attaches without `?seq=` gets while nobody is attached.
pub const MAX_BUFFER_BYTES: usize = 64 * 1024;
/// Output kept for a client that comes back, far under the send cap.
pub const CATCHUP_RING_CAP_BYTES: usize = 2 * 1024 * 1024;
pub const REPAINT_NUDGE_FALLBACK: Duration = Duration::from_secs(2);
const REPAINT_NUDGE_RESTORE: Duration = Duration::from_millis(60);
const SESSION_RESTORED_NOTICE: &str =
    "\r\n\x1b[90m─── Session Contents Restored ───\x1b[0m\r\n\r\n";
/// A client that stops reading is dropped past this, so it cannot hold the host's memory.
pub const WS_SEND_BUFFER_CAP_BYTES: usize = 8 * 1024 * 1024;
pub const CLIENT_PING_INTERVAL: Duration = Duration::from_secs(15);
const CLIENT_PONG_MISS_LIMIT: u32 = 2;
pub const DEFAULT_COLS: u16 = 120;
pub const DEFAULT_ROWS: u16 = 32;
pub const MIN_COLS: u16 = 20;
pub const MIN_ROWS: u16 = 5;
const DSR_CURSOR_QUERY: &[u8] = b"\x1b[6n";

/// A number of columns or rows from a client: at least `min`, `fallback` when not a number.
pub fn dimension(value: Option<&Value>, min: u16, fallback: u16) -> u16 {
    match value.and_then(Value::as_f64).filter(|v| v.is_finite()) {
        // shortcut: saturates at u16::MAX where Node keeps any number; no terminal is that wide.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(v) => (v.floor().max(f64::from(min)).min(f64::from(u16::MAX))) as u16,
        None => fallback,
    }
}

/// The screen mirror (`@xterm/headless` in host-service; [`super::mirror::VtMirror`] here). The
/// defaults mirror nothing: no mode preamble, no focus or paste modes, the cursor at the top left.
pub trait Mirror: Send {
    fn feed(&mut self, _bytes: &[u8]) {}
    fn resize(&mut self, _cols: u16, _rows: u16) {}
    fn restore_modes(&mut self, _modes: &Value) {}
    fn preamble(&self) -> Option<Vec<u8>> {
        None
    }
    fn focus_reporting(&self) -> bool {
        false
    }
    fn bracketed_paste(&self) -> bool {
        false
    }
    /// Column and row, from zero.
    fn cursor(&self) -> (u16, u16) {
        (0, 0)
    }
    /// The buffer as text, its last `max_lines` lines when given.
    fn text(&mut self, _max_lines: Option<usize>) -> String {
        String::new()
    }
}

pub struct NoMirror;
impl Mirror for NoMirror {}

/// Where input, sizes and colors go: the daemon's session.
pub trait Pty: Send + Sync {
    fn write(&self, bytes: &[u8]) -> anyhow::Result<()>;
    fn resize(&self, cols: u16, rows: u16);
    fn set_colors(&self, colors: &Value, reset_overrides: bool);
    /// Ends the daemon's session with SIGHUP.
    fn close(&self) -> BoxFuture<'static, anyhow::Result<()>>;
}

#[derive(Debug, PartialEq)]
pub enum Out {
    Text(String),
    Binary(Vec<u8>),
    Close(u16, String),
    /// Drop the connection without a close handshake: a half-open peer never answers one.
    Terminate,
}

impl Out {
    pub fn queued_bytes(&self) -> usize {
        match self {
            Self::Text(text) => text.len(),
            Self::Binary(bytes) => bytes.len(),
            _ => 0,
        }
    }
}

const CLOSE_TIMEOUT: Duration = Duration::from_secs(30);

static NEXT_CLIENT: AtomicU64 = AtomicU64::new(1);

/// One WebSocket, as the session sees it. Its writer task drains the [`Outbox`].
pub struct Client {
    pub id: u64,
    tx: mpsc::UnboundedSender<Out>,
    queued: Arc<AtomicUsize>,
    open: AtomicBool,
    /// Fired to drop the connection: at once on terminate, 30 s after a close (as `ws` does).
    pub cut: Arc<Notify>,
}

pub struct Outbox {
    pub rx: mpsc::UnboundedReceiver<Out>,
    queued: Arc<AtomicUsize>,
}

impl Outbox {
    /// After a message went out: it no longer counts as buffered.
    pub fn sent(&self, out: &Out) {
        self.queued.fetch_sub(out.queued_bytes(), Ordering::SeqCst);
    }
}

impl Client {
    pub fn new() -> (Arc<Self>, Outbox) {
        let (tx, rx) = mpsc::unbounded_channel();
        let queued = Arc::new(AtomicUsize::new(0));
        let client = Arc::new(Self {
            id: NEXT_CLIENT.fetch_add(1, Ordering::SeqCst),
            tx,
            queued: queued.clone(),
            open: AtomicBool::new(true),
            cut: Arc::default(),
        });
        (client, Outbox { rx, queued })
    }

    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst) && !self.tx.is_closed()
    }

    /// Its connection ended.
    pub fn gone(&self) {
        self.open.store(false, Ordering::SeqCst);
    }

    fn send(&self, out: Out) {
        if !self.is_open() {
            return;
        }
        let len = out.queued_bytes();
        self.queued.fetch_add(len, Ordering::SeqCst);
        if self.tx.send(out).is_err() {
            self.queued.fetch_sub(len, Ordering::SeqCst);
            self.gone();
        }
    }

    pub fn send_json(&self, message: &Value) {
        self.send(Out::Text(message.to_string()));
    }

    pub fn send_bytes(&self, bytes: Vec<u8>) {
        self.send(Out::Binary(bytes));
    }

    pub fn close(&self, code: u16, reason: &str) {
        if self.is_open() {
            let _ = self.tx.send(Out::Close(code, reason.to_owned()));
            // A peer that never answers the close (or a writer stuck behind its backlog).
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                let cut = self.cut.clone();
                runtime.spawn(async move {
                    tokio::time::sleep(CLOSE_TIMEOUT).await;
                    cut.notify_one();
                });
            }
        }
        self.gone();
    }

    fn terminate(&self) {
        let _ = self.tx.send(Out::Terminate);
        self.cut.notify_one();
        self.gone();
    }

    /// Bytes handed to the connection and not yet written.
    pub fn buffered(&self) -> usize {
        self.queued.load(Ordering::SeqCst)
    }
}

/// `?seq=` on the attach URL.
#[derive(Clone, Debug, PartialEq)]
pub enum SeqRequest {
    /// No `seq`: a client from before seq, served from the legacy buffer.
    Legacy,
    /// A fresh screen: wants the ring's tail.
    New,
    /// A screen with content but no position it can trust.
    None,
    Anchor {
        epoch: String,
        seq: u64,
    },
}

pub fn parse_seq(value: Option<&str>) -> SeqRequest {
    match value {
        None => SeqRequest::Legacy,
        Some("new") => SeqRequest::New,
        Some("none") => SeqRequest::None,
        Some(value) => value
            .split_once(':')
            .filter(|(epoch, _)| !epoch.is_empty())
            .and_then(|(epoch, seq)| {
                let seq = seq.trim();
                // `Number("")` is 0 in the original.
                let seq = if seq.is_empty() {
                    Some(0)
                } else {
                    seq.parse().ok()
                };
                seq.filter(|s| *s < (1u64 << 53))
                    .map(|seq| SeqRequest::Anchor {
                        epoch: epoch.to_owned(),
                        seq,
                    })
            })
            // Malformed: reanchor, never dump bytes into its screen.
            .unwrap_or(SeqRequest::None),
    }
}

fn is_rgb(value: &Value) -> bool {
    value.as_str().is_some_and(|s| {
        s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// `terminalColorsSchema`: the three colors and 16 optional ANSI ones; other keys are dropped.
pub fn parse_colors(value: &Value) -> Option<Value> {
    let mut colors = serde_json::Map::new();
    for key in ["foreground", "background", "cursor"] {
        let color = value.get(key).filter(|c| is_rgb(c))?;
        colors.insert(key.to_owned(), color.clone());
    }
    match value.get("ansi") {
        None => {}
        Some(Value::Array(ansi)) if ansi.len() == 16 && ansi.iter().all(is_rgb) => {
            colors.insert("ansi".to_owned(), Value::Array(ansi.clone()));
        }
        _ => return None,
    }
    Some(Value::Object(colors))
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub terminal_id: String,
    pub workspace_id: String,
    pub created_at: i64,
    pub exited: bool,
    pub exit_code: i64,
    pub attached: bool,
    pub title: Option<String>,
    pub custom_title: Option<String>,
}

#[derive(Default)]
struct Liveness {
    answered: bool,
    unanswered: u32,
}

struct State {
    cols: u16,
    rows: u16,
    clients: Vec<Arc<Client>>,
    /// Each client's colors in the order they first sent them; the first one's apply.
    colors: Vec<(u64, Value, bool)>,
    buffer: VecDeque<Vec<u8>>,
    buffer_bytes: usize,
    restored_notice_pending: bool,
    exited: bool,
    exit_code: i64,
    exit_signal: i64,
    listed: bool,
    title: Option<String>,
    custom_title: Option<String>,
    title_scan: TitleScan,
    output_seq: u64,
    retained: VecDeque<Vec<u8>>,
    retained_bytes: usize,
    retained_start_seq: u64,
    pending_nudge: Option<tokio::task::JoinHandle<()>>,
    resize_generation: u64,
    /// Where the size last changed: older positions cannot be caught up exactly.
    last_resize_seq: Option<u64>,
    focused: HashSet<u64>,
    dims: HashMap<u64, (u16, u16)>,
    /// Off-screen clients, and where their copy stopped matching (a size change).
    hidden: HashMap<u64, Option<u64>>,
    liveness: HashMap<u64, Liveness>,
    seq_clients: HashSet<u64>,
    dsr_carry: Vec<u8>,
    mirror: Box<dyn Mirror>,
}

impl State {
    fn display_title(&self) -> Option<String> {
        self.custom_title.clone().or_else(|| self.title.clone())
    }

    fn open_clients(&mut self, pty: &dyn Pty) -> usize {
        let gone: Vec<u64> = self
            .clients
            .iter()
            .filter(|c| !c.is_open())
            .map(|c| c.id)
            .collect();
        for id in gone {
            self.detach(pty, id);
        }
        self.clients.len()
    }

    fn broadcast(&mut self, pty: &dyn Pty, message: &Value) -> usize {
        let mut sent = 0;
        for client in &self.clients {
            if client.is_open() {
                client.send_json(message);
                sent += 1;
            }
        }
        self.open_clients(pty);
        sent
    }

    fn set_display(&mut self, pty: &dyn Pty, before: Option<String>) {
        let after = self.display_title();
        if before != after {
            self.broadcast(pty, &json!({"type":"title","title":after}));
        }
    }

    /// The only way out of `clients`, so a client never leaves while holding the size down.
    fn detach(&mut self, pty: &dyn Pty, id: u64) {
        self.clients.retain(|c| c.id != id);
        self.remove_colors(pty, id);
        if self.focused.remove(&id) {
            self.sync_focus(pty);
        }
        let had_dims = self.dims.remove(&id).is_some();
        let was_hidden = self.hidden.remove(&id).is_some();
        self.liveness.remove(&id);
        self.seq_clients.remove(&id);
        if had_dims && !was_hidden {
            self.apply_dims(pty, false);
        }
    }

    fn update_colors(&mut self, pty: &dyn Pty, id: u64, colors: Value, reset: bool) {
        if let Some(entry) = self.colors.iter_mut().find(|e| e.0 == id) {
            entry.1 = colors;
            entry.2 = entry.2 || reset;
        } else {
            self.colors.push((id, colors, reset));
        }
        if self.colors.first().is_some_and(|e| e.0 == id) {
            self.apply_colors(pty);
        }
    }

    fn remove_colors(&mut self, pty: &dyn Pty, id: u64) {
        let owner = self.colors.first().is_some_and(|e| e.0 == id);
        self.colors.retain(|e| e.0 != id);
        if owner {
            self.apply_colors(pty);
        }
    }

    fn apply_colors(&mut self, pty: &dyn Pty) {
        if let Some(owner) = self.colors.first_mut() {
            pty.set_colors(&owner.1, owner.2);
            owner.2 = false;
        }
    }

    /// The aggregate, every time: a program's belief drifts with each client's own reports.
    fn sync_focus(&self, pty: &dyn Pty) {
        if self.exited || !self.mirror.focus_reporting() {
            return;
        }
        let report: &[u8] = if self.focused.is_empty() {
            b"\x1b[O"
        } else {
            b"\x1b[I"
        };
        let _ = pty.write(report);
    }

    /// The smallest box across the visible clients; None when none has said its size.
    fn effective_dims(&self) -> Option<(u16, u16)> {
        let visible = self
            .dims
            .iter()
            .filter(|(id, _)| !self.hidden.contains_key(id));
        let cols = visible.clone().map(|(_, d)| d.0).min()?;
        let rows = visible.map(|(_, d)| d.1).min()?;
        Some((cols, rows))
    }

    fn size_message(&self) -> Value {
        json!({"type":"size","cols":self.cols,"rows":self.rows})
    }

    fn apply_dims(&mut self, pty: &dyn Pty, force: bool) -> bool {
        if self.exited {
            return false;
        }
        let Some((cols, rows)) = self.effective_dims() else {
            return false;
        };
        let changed = (cols, rows) != (self.cols, self.rows);
        if !changed && !force {
            return false;
        }
        if changed {
            self.last_resize_seq = Some(self.output_seq);
            let at = self.output_seq;
            for diverged in self.hidden.values_mut() {
                diverged.get_or_insert(at);
            }
        }
        self.resize_generation += 1;
        pty.resize(cols, rows);
        self.mirror.resize(cols, rows);
        (self.cols, self.rows) = (cols, rows);
        if changed {
            let size = self.size_message();
            self.broadcast(pty, &size);
        }
        changed
    }

    fn retain(&mut self, bytes: &[u8]) {
        self.retained.push_back(bytes.to_vec());
        self.retained_bytes += bytes.len();
        self.output_seq += bytes.len() as u64;
        while self.retained_bytes > CATCHUP_RING_CAP_BYTES && self.retained.len() > 1 {
            if let Some(removed) = self.retained.pop_front() {
                self.retained_bytes -= removed.len();
                self.retained_start_seq += removed.len() as u64;
            }
        }
    }

    fn read_retained_from(&self, from: u64) -> Vec<u8> {
        let mut skip =
            usize::try_from(from.saturating_sub(self.retained_start_seq)).unwrap_or(usize::MAX);
        let mut out = Vec::new();
        for chunk in &self.retained {
            if skip >= chunk.len() {
                skip -= chunk.len();
                continue;
            }
            out.extend_from_slice(&chunk[skip..]);
            skip = 0;
        }
        out
    }

    fn broadcast_bytes(&mut self, pty: &dyn Pty, bytes: &[u8]) -> usize {
        let mut sent = 0;
        let mut stalled = Vec::new();
        for client in &self.clients {
            if !client.is_open() || matches!(self.hidden.get(&client.id), Some(Some(_))) {
                continue;
            }
            if client.buffered() > WS_SEND_BUFFER_CAP_BYTES {
                stalled.push(client.clone());
                continue;
            }
            client.send_bytes(bytes.to_vec());
            sent += 1;
        }
        for client in stalled {
            // A client that stopped reading may never finish a close either: its size goes now.
            self.detach(pty, client.id);
            client.close(1013, "terminal output back-pressure");
        }
        self.open_clients(pty);
        sent
    }

    /// The one place output goes through, so the seq counters stay in step.
    fn deliver(&mut self, pty: &dyn Pty, bytes: &[u8]) {
        self.mirror.feed(bytes);
        self.retain(bytes);
        if self.broadcast_bytes(pty, bytes) == 0 && self.clients.is_empty() {
            self.buffer.push_back(bytes.to_vec());
            self.buffer_bytes += bytes.len();
            while self.buffer_bytes > MAX_BUFFER_BYTES && self.buffer.len() > 1 {
                if let Some(removed) = self.buffer.pop_front() {
                    self.buffer_bytes -= removed.len();
                }
            }
        }
    }

    /// `ESC[6n` in this chunk, with the last chunk's tail for one split across them.
    fn count_dsr(&mut self, chunk: &[u8]) -> usize {
        let carried = self.dsr_carry.len();
        let joined = [std::mem::take(&mut self.dsr_carry).as_slice(), chunk].concat();
        let start = carried.saturating_sub(DSR_CURSOR_QUERY.len() - 1);
        let count = joined[start..]
            .windows(DSR_CURSOR_QUERY.len())
            .filter(|w| *w == DSR_CURSOR_QUERY)
            .count();
        self.dsr_carry = joined[joined.len().saturating_sub(DSR_CURSOR_QUERY.len() - 1)..].to_vec();
        count
    }

    /// The mode preamble and, once, the restored notice: not part of the stream's count.
    fn take_synthesized(&mut self) -> Option<Vec<u8>> {
        let mut bytes = self.mirror.preamble().unwrap_or_default();
        if std::mem::take(&mut self.restored_notice_pending) {
            bytes.extend_from_slice(SESSION_RESTORED_NOTICE.as_bytes());
        }
        (!bytes.is_empty()).then_some(bytes)
    }

    fn ping(&mut self, client: &Client) {
        if let Some(liveness) = self.liveness.get_mut(&client.id) {
            liveness.unanswered += 1;
            client.send_json(&json!({"type":"ping"}));
        }
    }

    fn synced(&self, seq: u64, mode: &str, epoch: &str) -> Value {
        json!({"type":"synced","epoch":epoch,"seq":seq,"mode":mode})
    }
}

/// What a client's message leaves for the caller.
#[derive(Debug, PartialEq)]
pub enum Followup {
    None,
    Dispose,
}

pub type ReplaySettled = Shared<BoxFuture<'static, Result<(), (String, bool)>>>;

pub struct Session {
    pub terminal_id: String,
    pub workspace_id: String,
    pub created_at: i64,
    pub pid: i64,
    /// A one-off command session (phase 33): no workspace, no row, killed when its last client
    /// goes.
    pub command: bool,
    /// Fresh for every session object: a client anchored to another epoch cannot be caught up.
    pub epoch: String,
    pty: Arc<dyn Pty>,
    state: Mutex<State>,
    /// Still the map's session for this terminal.
    current: AtomicBool,
    /// Sends with a delayed Enter take turns, so no other text lands before that Enter.
    pub(super) writes: tokio::sync::Mutex<()>,
    pub(super) replay: Mutex<Option<ReplaySettled>>,
    pub(super) reader: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// When the shell is ready for the initial command.
    pub shell: super::shell::Ready,
}

pub struct NewSession {
    pub terminal_id: String,
    pub workspace_id: String,
    pub created_at: i64,
    pub pid: i64,
    pub cols: u16,
    pub rows: u16,
    pub listed: bool,
    pub custom_title: Option<String>,
    pub restored_notice: bool,
    pub command: bool,
    pub mirror: Box<dyn Mirror>,
    pub shell: super::shell::Ready,
}

fn random_epoch() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    format!("{:016x}", hasher.finish())
}

impl Session {
    pub fn new(new: NewSession, pty: Arc<dyn Pty>) -> Arc<Self> {
        Arc::new(Self {
            terminal_id: new.terminal_id,
            workspace_id: new.workspace_id,
            created_at: new.created_at,
            pid: new.pid,
            command: new.command,
            epoch: random_epoch(),
            pty,
            state: Mutex::new(State {
                cols: new.cols,
                rows: new.rows,
                clients: Vec::new(),
                colors: Vec::new(),
                buffer: VecDeque::new(),
                buffer_bytes: 0,
                restored_notice_pending: new.restored_notice,
                exited: false,
                exit_code: 0,
                exit_signal: 0,
                listed: new.listed,
                title: None,
                custom_title: new.custom_title,
                title_scan: TitleScan::default(),
                output_seq: 0,
                retained: VecDeque::new(),
                retained_bytes: 0,
                retained_start_seq: 0,
                pending_nudge: None,
                resize_generation: 0,
                last_resize_seq: None,
                focused: HashSet::new(),
                dims: HashMap::new(),
                hidden: HashMap::new(),
                liveness: HashMap::new(),
                seq_clients: HashSet::new(),
                dsr_carry: Vec::new(),
                mirror: new.mirror,
            }),
            current: AtomicBool::new(true),
            writes: tokio::sync::Mutex::new(()),
            replay: Mutex::new(None),
            reader: Mutex::new(None),
            shell: new.shell,
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn exited(&self) -> bool {
        self.lock().exited
    }

    pub fn listed(&self) -> bool {
        self.lock().listed
    }

    pub fn set_listed(&self) {
        self.lock().listed = true;
    }

    pub fn title(&self) -> Option<String> {
        self.lock().title.clone()
    }

    pub fn size(&self) -> (u16, u16) {
        let state = self.lock();
        (state.cols, state.rows)
    }

    /// `snapshotSession`: the mirrored screen and recent scrollback as text.
    pub fn snapshot(&self, max_lines: Option<usize>) -> super::mirror::Snapshot {
        let mut state = self.lock();
        let text = state.mirror.text(max_lines);
        super::mirror::Snapshot {
            cols: state.cols,
            rows: state.rows,
            text,
        }
    }

    /// The catch-up ring: the newest output this session kept (`readRetainedFrom` at its start).
    pub fn retained(&self) -> Vec<u8> {
        self.lock().retained.iter().flatten().copied().collect()
    }

    pub fn bracketed_paste(&self) -> bool {
        self.lock().mirror.bracketed_paste()
    }

    pub fn summary(&self) -> Summary {
        let mut state = self.lock();
        let attached = state.open_clients(&*self.pty) > 0;
        Summary {
            terminal_id: self.terminal_id.clone(),
            workspace_id: self.workspace_id.clone(),
            created_at: self.created_at,
            exited: state.exited,
            exit_code: state.exit_code,
            attached,
            title: state.display_title(),
            custom_title: state.custom_title.clone(),
        }
    }

    pub fn write(&self, bytes: &[u8]) -> anyhow::Result<()> {
        self.pty.write(bytes)
    }

    pub(super) fn close_pty(&self) -> BoxFuture<'static, anyhow::Result<()>> {
        self.pty.close()
    }

    pub(super) fn left_map(&self) {
        self.current.store(false, Ordering::SeqCst);
        self.shell.cancel();
        if let Some(nudge) = self.lock().pending_nudge.take() {
            nudge.abort();
        }
        if let Some(reader) = self
            .reader
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            reader.abort();
        }
    }

    pub(super) fn live(&self) -> bool {
        self.current.load(Ordering::SeqCst) && !self.exited()
    }

    /// Closes every client, as a dispose or a lost daemon does.
    pub fn close_clients(&self, code: u16, reason: &str) {
        let mut state = self.lock();
        for client in std::mem::take(&mut state.clients) {
            client.close(code, reason);
        }
    }

    pub fn rename(&self, custom_title: Option<String>) {
        let mut state = self.lock();
        if state.custom_title == custom_title {
            return;
        }
        let before = state.display_title();
        state.custom_title = custom_title;
        state.set_display(&*self.pty, before);
    }

    pub fn restore_modes(&self, modes: &Value) {
        self.lock().mirror.restore_modes(modes);
    }

    /// Output from the daemon: titles, then the ring and the clients, then a cursor query
    /// answered when nobody attached can answer it.
    pub fn output(&self, chunk: &[u8]) {
        let mut state = self.lock();
        let pty = &*self.pty;
        for title in state.title_scan.scan(chunk) {
            if state.title != title {
                let before = state.display_title();
                state.title = title;
                state.set_display(pty, before);
            }
        }
        let queries = state.count_dsr(chunk);
        state.deliver(pty, chunk);
        // A program like nushell's reedline waits for the answer before it draws its prompt.
        if queries > 0 && !state.exited && state.open_clients(pty) == 0 {
            let (x, y) = state.mirror.cursor();
            let answer = format!("\x1b[{};{}R", y + 1, x + 1);
            for _ in 0..queries {
                let _ = pty.write(answer.as_bytes());
            }
        }
    }

    pub fn exit(&self, code: i64, signal: i64) {
        let mut state = self.lock();
        state.exited = true;
        state.exit_code = code;
        state.exit_signal = signal;
        state.broadcast(
            &*self.pty,
            &json!({"type":"exit","exitCode":code,"signal":signal}),
        );
    }

    /// Adds a client and sends what it needs to start; false when it was attached already.
    pub fn attach(
        self: &Arc<Self>,
        client: &Arc<Client>,
        request: &SeqRequest,
        replay: bool,
    ) -> bool {
        let mut state = self.lock();
        if state.clients.iter().any(|c| c.id == client.id) {
            return false;
        }
        state.clients.push(client.clone());
        client.send_json(&json!({"type":"attached","terminalId":self.terminal_id}));
        // At once, so a client that answers declares itself within a round trip.
        state.liveness.insert(client.id, Liveness::default());
        state.ping(client);
        client.send_json(&json!({"type":"title","title":state.display_title()}));
        if *request == SeqRequest::Legacy {
            // `?replay=0`: its screen has the scrollback already.
            if !replay {
                state.buffer.clear();
                state.buffer_bytes = 0;
            }
            if let Some(bytes) = state.take_synthesized() {
                client.send_bytes(bytes);
            }
            if state.buffer_bytes > 0 {
                client.send_bytes(state.buffer.iter().flatten().copied().collect());
            }
            state.buffer.clear();
            state.buffer_bytes = 0;
        } else {
            state.seq_clients.insert(client.id);
            self.send_seq_attach(&mut state, client, request);
        }
        if state.exited {
            client.send_json(
                &json!({"type":"exit","exitCode":state.exit_code,"signal":state.exit_signal}),
            );
        }
        true
    }

    /// Synthesized bytes first (not counted), then `synced`, then the stream bytes it counts.
    fn send_seq_attach(self: &Arc<Self>, state: &mut State, client: &Client, request: &SeqRequest) {
        if let Some(bytes) = state.take_synthesized() {
            client.send_bytes(bytes);
        }
        if let SeqRequest::Anchor { epoch, seq } = request
            && *epoch == self.epoch
            && *seq >= state.retained_start_seq
            && state.last_resize_seq.is_none_or(|at| *seq > at)
            && *seq <= state.output_seq
        {
            client.send_json(&state.synced(*seq, "exact", &self.epoch));
            if *seq < state.output_seq {
                client.send_bytes(state.read_retained_from(*seq));
            }
            return;
        }
        if *request == SeqRequest::New {
            client.send_json(&state.synced(state.retained_start_seq, "tail", &self.epoch));
            if state.retained_bytes > 0 {
                client.send_bytes(state.read_retained_from(state.retained_start_seq));
            }
            return;
        }
        // Its own screen beats anything made up here: re-anchor at the head and let the program
        // repaint.
        client.send_json(&state.synced(state.output_seq, "reanchor", &self.epoch));
        if !state.exited && state.pending_nudge.is_none() {
            let me = self.clone();
            state.pending_nudge = Some(tokio::spawn(async move {
                tokio::time::sleep(REPAINT_NUDGE_FALLBACK).await;
                me.lock().pending_nudge = None;
                me.nudge();
            }));
        }
    }

    /// Two real SIGWINCHes (a row less, then back) so the program redraws itself.
    pub fn nudge(self: &Arc<Self>) {
        if !self.live() {
            return;
        }
        let (cols, rows, generation) = {
            let state = self.lock();
            (state.cols, state.rows, state.resize_generation)
        };
        let toggled = if rows > MIN_ROWS { rows - 1 } else { rows + 1 };
        self.pty.resize(cols, toggled);
        let me = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(REPAINT_NUDGE_RESTORE).await;
            // A client's resize in between owns the size now.
            if me.live() && me.lock().resize_generation == generation {
                me.pty.resize(cols, rows);
            }
        });
    }

    /// True when the client was attached.
    pub fn detach(&self, client: &Client) -> bool {
        let mut state = self.lock();
        let attached = state.clients.iter().any(|c| c.id == client.id);
        state.detach(&*self.pty, client.id);
        attached
    }

    /// Drops a client that answered pings once and has missed two since; pings the rest.
    pub fn sweep(&self) {
        let mut state = self.lock();
        let pty = &*self.pty;
        let clients: Vec<Arc<Client>> = state.clients.clone();
        for client in clients {
            if !client.is_open() || !state.liveness.contains_key(&client.id) {
                continue;
            }
            if state.hidden.contains_key(&client.id) {
                if let Some(l) = state.liveness.get_mut(&client.id) {
                    l.unanswered = 0;
                }
                continue;
            }
            let silent = state
                .liveness
                .get(&client.id)
                .is_some_and(|l| l.answered && l.unanswered >= CLIENT_PONG_MISS_LIMIT);
            if silent {
                eprintln!(
                    "[terminal] dropping unresponsive client on {}: {CLIENT_PONG_MISS_LIMIT} pings unanswered",
                    self.terminal_id
                );
                state.detach(pty, client.id);
                client.terminate();
                continue;
            }
            state.ping(&client);
        }
    }

    /// A message from a client. Anything proves it alive; only a pong proves it answers pings.
    pub fn message(self: &Arc<Self>, client: &Client, text: &str) -> Followup {
        let Ok(message) = serde_json::from_str::<Value>(text) else {
            client.send_json(&json!({"type":"error","message":"Invalid terminal message payload"}));
            return Followup::None;
        };
        let mut nudge = false;
        {
            let mut state = self.lock();
            let pty = &*self.pty;
            if !state.clients.iter().any(|c| c.id == client.id) {
                return Followup::None;
            }
            if let Some(liveness) = state.liveness.get_mut(&client.id) {
                liveness.unanswered = 0;
                if message["type"] == "pong" {
                    liveness.answered = true;
                }
            }
            match message["type"].as_str().unwrap_or_default() {
                "pong" => {}
                "dispose" => return Followup::Dispose,
                _ if state.exited => {}
                "colors" => {
                    if let Some(colors) = parse_colors(&message["colors"]) {
                        let reset = message["resetOverrides"] == true;
                        state.update_colors(pty, client.id, colors, reset);
                    }
                }
                "input" => {
                    if let Some(data) = message["data"].as_str() {
                        let _ = pty.write(data.as_bytes());
                    }
                }
                "focus" => {
                    if is_truthy(&message["focused"]) {
                        state.focused.insert(client.id);
                    } else {
                        state.focused.remove(&client.id);
                    }
                    state.sync_focus(pty);
                }
                "visible" => {
                    if is_truthy(&message["visible"]) {
                        if let Some(Some(_)) = state.hidden.remove(&client.id) {
                            // Its output was withheld since a size change: tell it where the
                            // stream is now, and let the program repaint.
                            if state.seq_clients.contains(&client.id) {
                                client.send_json(&state.synced(
                                    state.output_seq,
                                    "reanchor",
                                    &self.epoch,
                                ));
                            }
                            let unchanged = state
                                .effective_dims()
                                .is_none_or(|d| d == (state.cols, state.rows));
                            state.apply_dims(pty, false);
                            nudge = unchanged;
                        } else {
                            state.apply_dims(pty, false);
                        }
                    } else {
                        state.hidden.entry(client.id).or_insert(None);
                        state.apply_dims(pty, false);
                    }
                }
                "resize" => {
                    let cols = dimension(message.get("cols"), MIN_COLS, DEFAULT_COLS);
                    let rows = dimension(message.get("rows"), MIN_ROWS, DEFAULT_ROWS);
                    state.dims.insert(client.id, (cols, rows));
                    // A changed size repaints by itself; an unchanged one after a reanchor
                    // needs the nudge now.
                    let unchanged = state
                        .effective_dims()
                        .is_none_or(|d| d == (state.cols, state.rows));
                    let pending = state.pending_nudge.take();
                    if let Some(timer) = &pending {
                        timer.abort();
                    }
                    if !state.apply_dims(pty, true) {
                        client.send_json(&state.size_message());
                    }
                    nudge = pending.is_some() && unchanged;
                }
                _ => {}
            }
        }
        if nudge {
            self.nudge();
        }
        Followup::None
    }
}

fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|v| v != 0.0 && !v.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}
