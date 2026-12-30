//! The port scanner (phase 13, 6-4d-3a): which terminal listens on which port, from each
//! session's process tree and the servers its agents started detached, scanned every 2.5 s,
//! every 30 s for a session quiet for a minute, and 500 ms after a server's startup line. A
//! port of port-scanner's `PortManager` and `DetachedProcessResolver`, and of the `ports`
//! router's `getAll` and `kill`. Nothing starts it yet: the terminal hooks and the routes are
//! joined at the switch, 6-4d-4.
//!
//! Events go out on [`Ports::subscribe`] for the event bus; the `ports.subscribe` procedure,
//! which nothing called, was deleted (R1). `/fwd` (remote port forward) was removed (2026-12-24).

pub mod labels;
pub mod system;

#[cfg(test)]
mod tests;

use regex::Regex;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, Weak};
use std::time::Duration;
use system::{Entry, KillResult, PortInfo, System};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

/// `SCAN_INTERVAL_MS`.
pub const SCAN_INTERVAL: Duration = Duration::from_millis(2500);
/// `IDLE_AFTER_MS`: a session with no output this long is idle.
pub const IDLE_AFTER: Duration = Duration::from_secs(60);
/// `IDLE_SCAN_INTERVAL_MS`: an idle session is still scanned this often, since a server can
/// start without output.
pub const IDLE_SCAN_INTERVAL: Duration = Duration::from_secs(30);
/// `HINT_SCAN_DELAY_MS`.
pub const HINT_SCAN_DELAY: Duration = Duration::from_millis(500);
/// Ports that are rarely a dev server.
const IGNORED_PORTS: [u16; 3] = [22, 80, 443];
/// `MAX_ANCESTOR_DEPTH`: a real process chain is never this deep.
const MAX_ANCESTOR_DEPTH: usize = 64;

/// Phrases that mean a server just started listening. Looser ones (a bare `port 22`, a
/// trailing `:12345`) matched routine logs and caused too many scans.
static PORT_HINTS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"(?i)listening\s+on\s+(?:port\s+)?(\d+)",
        r"(?i)server\s+(?:started|running)\s+(?:on|at)\s+(?:http://)?(?:localhost|127\.0\.0\.1|0\.0\.0\.0)?:?(\d+)",
        r"(?i)ready\s+on\s+(?:http://)?(?:localhost|127\.0\.0\.1|0\.0\.0\.0)?:?(\d+)",
        r"(?i)\bLocal:\s+https?://",
        r"(?i)development\s+server\s+at\s+https?://",
    ]
    .iter()
    .map(|p| Regex::new(p).expect("valid"))
    .collect()
});

pub fn contains_port_hint(text: &str) -> bool {
    PORT_HINTS.iter().any(|p| p.is_match(text))
}

/// `DetectedPort`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedPort {
    pub port: u16,
    pub pid: i32,
    pub process_name: String,
    pub terminal_id: String,
    pub workspace_id: String,
    /// Milliseconds since the epoch.
    pub detected_at: i64,
    pub address: String,
}

/// `EnrichedPort`: with the checkout's label for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnrichedPort {
    #[serde(flatten)]
    pub port: DetectedPort,
    pub label: Option<String>,
}

/// `port:add` and `port:remove`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortEvent {
    Add(DetectedPort),
    Remove(DetectedPort),
}

fn address_rank(address: &str) -> u8 {
    let address = address.to_lowercase();
    match address.as_str() {
        "127.0.0.1" | "localhost" => 0,
        "0.0.0.0" | "*" => 1,
        a if !a.contains(':') => 2,
        "::1" | "0:0:0:0:0:0:0:1" => 3,
        "::" | "0:0:0:0:0:0:0:0" => 4,
        _ => 5,
    }
}

/// `comparePortInfo`. shortcut: names compare by code point where Node's `localeCompare` uses
/// the locale; process names and addresses are ASCII.
fn compare(a: &PortInfo, b: &PortInfo) -> std::cmp::Ordering {
    a.port
        .cmp(&b.port)
        .then(a.pid.cmp(&b.pid))
        .then_with(|| a.process_name.cmp(&b.process_name))
        .then_with(|| address_rank(&a.address).cmp(&address_rank(&b.address)))
        .then_with(|| a.address.cmp(&b.address))
}

/// `dedupePortInfosByPort`: one listener per port, the loopback one first.
fn dedupe_by_port(infos: Vec<PortInfo>) -> Vec<PortInfo> {
    let mut by_port: HashMap<u16, PortInfo> = HashMap::new();
    for info in infos {
        match by_port.get(&info.port) {
            Some(existing) if compare(&info, existing) != std::cmp::Ordering::Less => {}
            _ => {
                by_port.insert(info.port, info);
            }
        }
    }
    let mut out: Vec<PortInfo> = by_port.into_values().collect();
    out.sort_by(compare);
    out
}

/// `DetachedProcessResolver.resolve`: pid to terminal for every process outside `exclude`
/// whose environment, or its nearest readable ancestor's, names one of `terminals`. Read afresh
/// each time, since a pid can be reused under the same parent.
pub async fn resolve_detached(
    system: &dyn System,
    table: &[Entry],
    exclude: &HashSet<i32>,
    terminals: &HashSet<String>,
) -> anyhow::Result<HashMap<i32, String>> {
    let mut resolved = HashMap::new();
    if terminals.is_empty() {
        return Ok(resolved);
    }
    let ppid_of: HashMap<i32, i32> = table.iter().map(|e| (e.pid, e.ppid)).collect();
    let candidates: Vec<i32> = table
        .iter()
        .map(|e| e.pid)
        .filter(|pid| !exclude.contains(pid))
        .collect();
    let ids = if candidates.is_empty() {
        HashMap::new()
    } else {
        system.terminal_ids(candidates).await?
    };
    let mut memo: HashMap<i32, Option<String>> = HashMap::new();
    for entry in table {
        if exclude.contains(&entry.pid) {
            continue;
        }
        let (mut path, mut pid, mut found) = (Vec::new(), entry.pid, None);
        for _ in 0..MAX_ANCESTOR_DEPTH {
            if let Some(known) = memo.get(&pid) {
                found = known.clone();
                break;
            }
            path.push(pid);
            if let Some(id) = ids.get(&pid).cloned().flatten() {
                found = Some(id);
                break;
            }
            match ppid_of.get(&pid) {
                Some(&ppid) if ppid > 1 && ppid != pid => pid = ppid,
                _ => break,
            }
        }
        for visited in path {
            memo.insert(visited, found.clone());
        }
        if let Some(id) = found.filter(|id| terminals.contains(id)) {
            resolved.insert(entry.pid, id);
        }
    }
    Ok(resolved)
}

struct SessionEntry {
    workspace: String,
    /// None until the terminal is spawned.
    pid: Option<i32>,
    last_activity: Instant,
    last_scanned: Option<Instant>,
    /// Which registration this is: a scan's results only land on the one it read.
    generation: u64,
    /// When the terminal was first registered, kept across new pids: a pid in two trees goes
    /// to the older terminal, as Node's `Map` keeps insertion order.
    order: u64,
}

#[derive(Default)]
struct State {
    sessions: HashMap<String, SessionEntry>,
    /// `terminal:port` to the port.
    ports: HashMap<(String, u16), DetectedPort>,
    next_generation: u64,
    ticker: Option<JoinHandle<()>>,
    /// The pending hint scan, with the generation it was started at.
    hint: Option<(u64, JoinHandle<()>)>,
    scanning: bool,
    scan_requested: bool,
    force_requested: bool,
}

/// One terminal's part of a scan.
struct Owned {
    workspace: String,
    pids: Vec<i32>,
    generation: u64,
}

pub struct Ports {
    system: Arc<dyn System>,
    state: Mutex<State>,
    events: broadcast::Sender<PortEvent>,
    labels: labels::Labels,
    /// `chatPortTerminalIds`: chats' terminals, which the terminal reaper must not unregister.
    chats: Mutex<HashSet<String>>,
    runtime: tokio::runtime::Handle,
    /// Bumped by [`Ports::stop`]: a scan in flight ends, its children with it.
    stopped: watch::Sender<u64>,
    /// False in tests that scan by hand.
    ticking: bool,
    me: Weak<Ports>,
}

/// Clears `scanning` however the scan ends, an abort included.
struct Scanning<'a>(&'a Ports);

impl Drop for Scanning<'_> {
    fn drop(&mut self) {
        self.0.lock().scanning = false;
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

impl Ports {
    /// Needs a tokio runtime: the scans run on it.
    pub fn new(system: Arc<dyn System>) -> Arc<Self> {
        Self::build(system, true)
    }

    #[cfg(test)]
    fn manual(system: Arc<dyn System>) -> Arc<Self> {
        Self::build(system, false)
    }

    fn build(system: Arc<dyn System>, ticking: bool) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            system,
            state: Mutex::default(),
            events: broadcast::channel(1024).0,
            labels: labels::Labels::default(),
            chats: Mutex::default(),
            runtime: tokio::runtime::Handle::current(),
            stopped: watch::channel(0).0,
            ticking,
            me: me.clone(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `port:add` and `port:remove`. shortcut: a receiver more than 1024 events behind gets
    /// `Lagged` and loses them, where an `EventEmitter` never drops; the 6-4d-4 consumer resends
    /// a `get_all` snapshot then.
    pub fn subscribe(&self) -> broadcast::Receiver<PortEvent> {
        self.events.subscribe()
    }

    fn emit(&self, event: PortEvent) {
        let _ = self.events.send(event);
    }

    /// `upsertSession`: registers a terminal, or its new pid (none before it spawns). The same
    /// pid again, as the reaper's sync sends, keeps the idle clock.
    pub fn upsert_session(&self, terminal: &str, workspace: &str, pid: Option<i32>) {
        let mut state = self.lock();
        let same = state
            .sessions
            .get(terminal)
            .is_some_and(|s| s.pid == pid && s.workspace == workspace);
        if !same {
            self.remove_ports_locked(&mut state, terminal);
            state.next_generation += 1;
            let generation = state.next_generation;
            let order = state.sessions.get(terminal).map_or(generation, |s| s.order);
            state.sessions.insert(
                terminal.to_owned(),
                SessionEntry {
                    workspace: workspace.to_owned(),
                    pid,
                    last_activity: Instant::now(),
                    last_scanned: None,
                    generation,
                    order,
                },
            );
        }
        self.ensure_ticker(&mut state);
    }

    /// `unregisterSession`: forgets a terminal and its ports.
    pub fn unregister_session(&self, terminal: &str) {
        let mut state = self.lock();
        state.sessions.remove(terminal);
        self.remove_ports_locked(&mut state, terminal);
        if state.sessions.is_empty() {
            self.stop_locked(&mut state);
        }
    }

    /// `checkOutputForHint`: any output keeps a session on the fast cadence, and a server's
    /// startup line brings the next scan forward.
    pub fn check_output_for_hint(&self, terminal: &str, text: &str) {
        let mut state = self.lock();
        if let Some(session) = state.sessions.get_mut(terminal) {
            session.last_activity = Instant::now();
        }
        if state.hint.is_some() || state.scan_requested || !contains_port_hint(text) {
            return;
        }
        let me = self.me.clone();
        state.next_generation += 1;
        let id = state.next_generation;
        let task = self.runtime.spawn(async move {
            tokio::time::sleep(HINT_SCAN_DELAY).await;
            let Some(ports) = me.upgrade() else { return };
            {
                let mut state = ports.lock();
                // A stop took this one away; a newer hint is not ours to clear.
                if state.hint.as_ref().is_none_or(|(hint, _)| *hint != id) {
                    return;
                }
                state.hint = None;
            }
            if let Err(error) = ports.scan_all(false).await {
                eprintln!("[PortManager] Hint-triggered scan error: {error}");
            }
        });
        state.hint = Some((id, task));
    }

    /// A chat's terminal (`chatPortTerminalIds.add`, `.delete`).
    pub fn set_chat_terminal(&self, terminal: &str, chat: bool) {
        let mut chats = self.chats.lock().unwrap_or_else(|e| e.into_inner());
        if chat {
            chats.insert(terminal.to_owned());
        } else {
            chats.remove(terminal);
        }
    }

    pub fn is_chat_terminal(&self, terminal: &str) -> bool {
        self.chats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(terminal)
    }

    /// `getRegisteredTerminalIds`.
    pub fn registered_terminals(&self) -> Vec<String> {
        self.lock().sessions.keys().cloned().collect()
    }

    /// `getAllPorts`: newest first.
    pub fn all_ports(&self) -> Vec<DetectedPort> {
        let mut ports: Vec<DetectedPort> = self.lock().ports.values().cloned().collect();
        // shortcut: ports found in the same millisecond come in any order, not insertion order.
        ports.sort_by_key(|p| std::cmp::Reverse(p.detected_at));
        ports
    }

    /// `getPortsByWorkspace`.
    pub fn ports_by_workspace(&self, workspace: &str) -> Vec<DetectedPort> {
        let mut ports = self.all_ports();
        ports.retain(|p| p.workspace_id == workspace);
        ports
    }

    /// `ports.getAll`: the ports of these workspaces, each with its label from the checkout's
    /// `ports.json`.
    pub fn get_all(
        &self,
        workspaces: &[String],
        resolve_worktree: impl Fn(&str) -> Option<PathBuf>,
    ) -> Vec<EnrichedPort> {
        let wanted: HashSet<&str> = workspaces.iter().map(String::as_str).collect();
        let mut by_workspace: HashMap<String, Option<HashMap<u16, String>>> = HashMap::new();
        self.all_ports()
            .into_iter()
            .filter(|p| wanted.contains(p.workspace_id.as_str()))
            .map(|port| {
                let labels = by_workspace
                    .entry(port.workspace_id.clone())
                    .or_insert_with(|| {
                        self.labels
                            .for_workspace(&port.workspace_id, &resolve_worktree)
                    });
                let label = labels.as_ref().and_then(|l| l.get(&port.port).cloned());
                EnrichedPort { port, label }
            })
            .collect()
    }

    /// The label of one port from its checkout's `ports.json`, as `getPortLabel` gives it.
    pub fn label(
        &self,
        port: &DetectedPort,
        resolve_worktree: impl FnOnce(&str) -> Option<PathBuf>,
    ) -> Option<String> {
        self.labels
            .for_workspace(&port.workspace_id, resolve_worktree)?
            .remove(&port.port)
    }

    /// `invalidateLabelCache`.
    pub fn invalidate_labels(&self, workspace: Option<&str>) {
        self.labels.invalidate(workspace);
    }

    fn ensure_ticker(&self, state: &mut State) {
        if state.ticker.is_some() || !self.ticking {
            return;
        }
        let me = self.me.clone();
        state.ticker = Some(self.runtime.spawn(async move {
            let mut tick = tokio::time::interval_at(Instant::now() + SCAN_INTERVAL, SCAN_INTERVAL);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                let Some(ports) = me.upgrade() else { return };
                if let Err(error) = ports.scan_all(false).await {
                    eprintln!("[PortManager] Scan error: {error}");
                }
            }
        }));
    }

    /// `stopPeriodicScan`: the timers and any scan they run end at once, `lsof` with them.
    pub fn stop(&self) {
        self.stop_locked(&mut self.lock());
    }

    fn stop_locked(&self, state: &mut State) {
        self.stopped.send_modify(|n| *n += 1);
        if let Some(ticker) = state.ticker.take() {
            ticker.abort();
        }
        if let Some((_, hint)) = state.hint.take() {
            hint.abort();
        }
        state.scan_requested = false;
        state.force_requested = false;
    }

    /// `forceScan`: every session, idle or not.
    pub async fn force_scan(&self) -> anyhow::Result<()> {
        self.scan_all(true).await
    }

    /// `scanAllSessions`: one scan at a time; one asked for meanwhile runs once after it.
    async fn scan_all(&self, mut force: bool) -> anyhow::Result<()> {
        loop {
            // Subscribed under the same lock a stop takes, so a stop after this is seen.
            let mut stopped = {
                let mut state = self.lock();
                if state.scanning {
                    state.scan_requested = true;
                    state.force_requested |= force;
                    return Ok(());
                }
                if state.sessions.is_empty() {
                    return Ok(());
                }
                state.scanning = true;
                self.stopped.subscribe()
            };
            let guard = Scanning(self);
            let result = tokio::select! {
                result = self.scan_once(force) => result,
                _ = stopped.changed() => return Ok(()),
            };
            drop(guard);
            result?;
            let mut state = self.lock();
            if !(state.scan_requested && !state.sessions.is_empty()) {
                return Ok(());
            }
            state.scan_requested = false;
            force = std::mem::take(&mut state.force_requested);
        }
    }

    async fn scan_once(&self, force: bool) -> anyhow::Result<()> {
        let now = Instant::now();
        let due: Vec<(u64, String, i32, u64)> = self
            .lock()
            .sessions
            .iter()
            .filter_map(|(id, s)| {
                let pid = s.pid?;
                let is_due = force
                    || now.duration_since(s.last_activity) < IDLE_AFTER
                    || s.last_scanned
                        .is_none_or(|at| now.duration_since(at) >= IDLE_SCAN_INTERVAL);
                is_due.then(|| (s.order, id.clone(), pid, s.generation))
            })
            .collect();
        let mut due = due;
        due.sort_unstable_by_key(|d| d.0);
        let due: Vec<(String, i32, u64)> = due
            .into_iter()
            .map(|(_, id, pid, g)| (id, pid, g))
            .collect();
        let mut owned: HashMap<String, Owned> = HashMap::new();
        let mut owner_of: HashMap<i32, String> = HashMap::new();
        let mut all_pids: HashSet<i32> = HashSet::new();
        let mut empty_trees: Vec<(String, u64)> = Vec::new();
        if !due.is_empty() {
            let table = self.system.process_table().await?;
            let roots: Vec<i32> = due.iter().map(|d| d.1).collect();
            let trees = system::build_process_trees(&table, &roots);
            {
                let state = self.lock();
                for (terminal, pid, generation) in due {
                    let Some(entry) = state.sessions.get(&terminal) else {
                        continue;
                    };
                    // Replaced or gone while the table was read: its tree is stale.
                    if entry.generation != generation {
                        continue;
                    }
                    let pids = trees.get(&pid).cloned().unwrap_or_default();
                    if pids.is_empty() {
                        // The root is not in the table: the session exited.
                        empty_trees.push((terminal, generation));
                        continue;
                    }
                    for pid in &pids {
                        all_pids.insert(*pid);
                        owner_of.entry(*pid).or_insert_with(|| terminal.clone());
                    }
                    owned.insert(
                        terminal,
                        Owned {
                            workspace: entry.workspace.clone(),
                            pids,
                            generation,
                        },
                    );
                }
            }
            // Servers an agent started detached are outside every tree but keep the
            // terminal's id in their environment.
            if !owned.is_empty() {
                let terminals: HashSet<String> = owned.keys().cloned().collect();
                let detached =
                    resolve_detached(self.system.as_ref(), &table, &all_pids, &terminals).await?;
                for (pid, terminal) in detached {
                    let Some(owner) = owned.get_mut(&terminal) else {
                        continue;
                    };
                    owner.pids.push(pid);
                    all_pids.insert(pid);
                    owner_of.entry(pid).or_insert(terminal);
                }
            }
        }
        let mut by_terminal: HashMap<String, Vec<PortInfo>> = HashMap::new();
        if !all_pids.is_empty() {
            for info in self.system.listening(all_pids.into_iter().collect()).await {
                if let Some(owner) = owner_of.get(&info.pid) {
                    by_terminal.entry(owner.clone()).or_default().push(info);
                }
            }
        }
        let mut state = self.lock();
        let scanned = Instant::now();
        for (terminal, owner) in owned {
            let Some(entry) = state.sessions.get_mut(&terminal) else {
                continue;
            };
            if entry.generation != owner.generation {
                continue;
            }
            entry.last_scanned = Some(scanned);
            let infos = by_terminal.remove(&terminal).unwrap_or_default();
            self.update_ports_locked(&mut state, &terminal, &owner.workspace, infos);
        }
        for (terminal, generation) in empty_trees {
            let Some(entry) = state.sessions.get_mut(&terminal) else {
                continue;
            };
            if entry.generation != generation {
                continue;
            }
            entry.last_scanned = Some(scanned);
            self.remove_ports_locked(&mut state, &terminal);
        }
        // `cleanupUnregisteredPorts`.
        let orphans: Vec<(String, u16)> = state
            .ports
            .iter()
            .filter(|(_, p)| !state.sessions.contains_key(&p.terminal_id))
            .map(|(k, _)| k.clone())
            .collect();
        for key in orphans {
            if let Some(port) = state.ports.remove(&key) {
                self.emit(PortEvent::Remove(port));
            }
        }
        Ok(())
    }

    /// `updatePortsForTerminal`.
    fn update_ports_locked(
        &self,
        state: &mut State,
        terminal: &str,
        workspace: &str,
        infos: Vec<PortInfo>,
    ) {
        let detected_at = now_ms();
        let infos: Vec<PortInfo> = infos
            .into_iter()
            .filter(|i| !IGNORED_PORTS.contains(&i.port))
            .collect();
        let mut seen = HashSet::new();
        for info in dedupe_by_port(infos) {
            let key = (terminal.to_owned(), info.port);
            seen.insert(info.port);
            match state.ports.get(&key) {
                None => {
                    let port = DetectedPort {
                        port: info.port,
                        pid: info.pid,
                        process_name: info.process_name,
                        terminal_id: terminal.to_owned(),
                        workspace_id: workspace.to_owned(),
                        detected_at,
                        address: info.address,
                    };
                    state.ports.insert(key, port.clone());
                    self.emit(PortEvent::Add(port));
                }
                Some(existing)
                    if existing.pid != info.pid
                        || existing.process_name != info.process_name
                        || existing.address != info.address =>
                {
                    let old = existing.clone();
                    let updated = DetectedPort {
                        pid: info.pid,
                        process_name: info.process_name,
                        address: info.address,
                        ..old.clone()
                    };
                    state.ports.insert(key, updated.clone());
                    self.emit(PortEvent::Remove(old));
                    self.emit(PortEvent::Add(updated));
                }
                Some(_) => {}
            }
        }
        let gone: Vec<(String, u16)> = state
            .ports
            .keys()
            .filter(|(t, p)| t == terminal && !seen.contains(p))
            .cloned()
            .collect();
        for key in gone {
            if let Some(port) = state.ports.remove(&key) {
                self.emit(PortEvent::Remove(port));
            }
        }
    }

    fn remove_ports_locked(&self, state: &mut State, terminal: &str) {
        let keys: Vec<(String, u16)> = state
            .ports
            .keys()
            .filter(|(t, _)| t == terminal)
            .cloned()
            .collect();
        for key in keys {
            if let Some(port) = state.ports.remove(&key) {
                self.emit(PortEvent::Remove(port));
            }
        }
    }

    /// `removePortsForTerminal`.
    pub fn remove_ports_for_terminal(&self, terminal: &str) {
        self.remove_ports_locked(&mut self.lock(), terminal);
    }

    /// `killPort`: ends the process listening on a tracked port, never the terminal's own
    /// shell, and only while the process is still this terminal's and still listening there.
    /// Any failure to inspect refuses.
    pub async fn kill_port(&self, terminal: &str, workspace: &str, port: u16) -> KillResult {
        let key = (terminal.to_owned(), port);
        let epoch = *self.stopped.borrow();
        let (detected, session_pid, generation) = {
            let state = self.lock();
            // Not tracked any more: nothing listens there, which is what a kill is for, and
            // what "Close all" sees when an earlier kill took a shared process tree down.
            let Some(detected) = state.ports.get(&key).cloned() else {
                return KillResult::ok();
            };
            if detected.workspace_id != workspace {
                return KillResult::failed(Some("Port does not belong to the requested workspace"));
            }
            let session = state.sessions.get(terminal);
            if session.and_then(|s| s.pid) == Some(detected.pid) {
                return KillResult::failed(Some("Cannot kill the terminal shell process"));
            }
            let Some(session) = session.filter(|s| s.workspace == workspace) else {
                return KillResult::failed(None);
            };
            let Some(pid) = session.pid else {
                return KillResult::failed(None);
            };
            (detected, pid, session.generation)
        };
        let checked: anyhow::Result<Option<KillResult>> = async {
            let table = self.system.process_table().await?;
            // Another close may already have stopped a shared server.
            if !table.iter().any(|e| e.pid == detected.pid) {
                return Ok(Some(KillResult::ok()));
            }
            let roots: Vec<i32> = self
                .lock()
                .sessions
                .values()
                .filter_map(|s| s.pid)
                .collect();
            if roots.contains(&detected.pid) {
                return Ok(Some(KillResult::failed(None)));
            }
            let trees = system::build_process_trees(&table, &roots);
            let Some(tree) = trees.get(&session_pid) else {
                return Ok(Some(KillResult::failed(None)));
            };
            if !tree.contains(&detected.pid) {
                let exclude: HashSet<i32> = trees.values().flatten().copied().collect();
                let terminals = HashSet::from([terminal.to_owned()]);
                let owners =
                    resolve_detached(self.system.as_ref(), &table, &exclude, &terminals).await?;
                if owners.get(&detected.pid).map(String::as_str) != Some(terminal) {
                    return Ok(Some(KillResult::failed(None)));
                }
            }
            // The kill takes the listener's whole tree: never one that holds another
            // terminal's shell (a deliberate difference; host-service would end it).
            let under = system::build_process_trees(&table, &[detected.pid]);
            if under
                .get(&detected.pid)
                .is_some_and(|t| t.iter().any(|p| *p != session_pid && roots.contains(p)))
            {
                return Ok(Some(KillResult::failed(None)));
            }
            let listeners = self.system.listening(vec![detected.pid]).await;
            let still = listeners.iter().any(|i| {
                i.pid == detected.pid
                    && i.port == port
                    && i.address == detected.address
                    && i.process_name == detected.process_name
            });
            let state = self.lock();
            let same_session = state
                .sessions
                .get(terminal)
                .is_some_and(|s| s.generation == generation);
            if !still
                || !same_session
                || *self.stopped.borrow() != epoch
                || state.ports.get(&key) != Some(&detected)
            {
                return Ok(Some(KillResult::failed(None)));
            }
            Ok(None)
        }
        .await;
        match checked {
            Ok(Some(result)) => result,
            // Inspection failures never authorize a kill.
            Err(_) => KillResult::failed(None),
            // A pid's signal is not atomic with its inspection; this only narrows the window.
            Ok(None) => self.system.kill(detected.pid).await,
        }
    }
}

impl Drop for Ports {
    fn drop(&mut self) {
        let mut state = std::mem::take(&mut *self.lock());
        self.stop_locked(&mut state);
    }
}
