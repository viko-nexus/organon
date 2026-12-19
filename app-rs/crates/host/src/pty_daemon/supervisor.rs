//! The daemon's keeper (host-service's `daemon/DaemonSupervisor.ts`), for this host's one
//! organization: it adopts the daemon that is running or starts one, watches it, starts it again
//! after a crash, and updates or restarts it when asked. Adopting is the point: the daemon
//! outlives every host, and with it the owner's shells.

use super::client::DaemonClient;
use super::manifest::{Manifest, Namespace};
use super::probe::{self, Probe, SessionInfo};
use super::process_tree as tree;
use super::{PROTOCOL, expected_version, is_update_pending};
use anyhow::{Result, bail};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};
use rustix::process::Signal;
use serde::Serialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What the daemon keeps of each session for a later host: its own default of 64 KB repaints a
/// screen but says little of what happened.
const REPLAY_BUFFER_BYTES: usize = 512 * 1024;
const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
const SOCKET_READY: Duration = Duration::from_secs(5);
const HANDOFF_PREDECESSOR_EXIT: Duration = Duration::from_secs(3);
const HANDOFF_PROBE_TOTAL: Duration = Duration::from_secs(3);
const TERMINATE: Duration = Duration::from_secs(1);
const ADOPTION_PROBE_TOTAL: Duration = Duration::from_secs(3);
/// For a socket that accepts but did not answer in time: starting a daemon instead would take its
/// path and orphan every shell of the one holding it, so it is worth the wait.
const LIVE_SOCKET_TOTAL: Duration = Duration::from_secs(8);
const LIVE_SOCKET_ATTEMPT: Duration = Duration::from_secs(4);
const CRASH_BUDGET: usize = 3;
const CRASH_WINDOW_MS: i64 = 60_000;
const PID_LIVENESS: Duration = Duration::from_secs(2);
const REACHABILITY: Duration = Duration::from_secs(5);
const REACHABILITY_TOTAL: Duration = Duration::from_secs(3);
const RAISE_FILES: &str =
    r#"ulimit -n 1048576 2>/dev/null || ulimit -n "$(ulimit -Hn)" 2>/dev/null || true; exec "$@""#;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoUpdateFailure {
    pub id: String,
    pub reason: String,
    pub failed_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    pub pid: i32,
    pub socket_path: PathBuf,
    pub started_at: i64,
    /// What its hello said; `unknown` when it did not answer.
    pub running_version: String,
    pub expected_version: String,
    /// Older than the bundled daemon. An unknown version is never pending.
    pub update_pending: bool,
    pub auto_update_failure: Option<AutoUpdateFailure>,
    /// Since when it stopped answering; None while it answers.
    pub unreachable_since: Option<i64>,
    /// macOS: whether its shells can reach `trustd` (`gh` fails without it).
    pub trustd_healthy: Option<bool>,
}

/// `{ok: true, successorPid}` or `{ok: false, reason}`.
pub type UpdateResult = std::result::Result<i32, String>;

pub fn update_json(result: &UpdateResult) -> Value {
    match result {
        Ok(pid) => json!({"ok":true,"successorPid":pid}),
        Err(reason) => json!({"ok":false,"reason":reason}),
    }
}

pub struct Options {
    pub namespace: Namespace,
    /// Node, or Electron run as Node, with any arguments it needs before the script.
    pub node: PathBuf,
    pub node_args: Vec<String>,
    /// `pty-daemon.js`.
    pub script: PathBuf,
    /// Added to this process's environment for the daemon.
    pub env: Vec<(String, String)>,
    /// Hand an older daemon's sessions to the bundled one after adopting it.
    pub auto_update: bool,
    /// Development: end a leftover daemon so code changes show.
    pub kill_stale_for_dev: bool,
    /// Tests: whether this host reaches `trustd`, instead of asking `security`.
    pub host_trustd: Option<bool>,
}

#[derive(Default)]
struct State {
    instance: Option<Instance>,
    crash_times: Vec<i64>,
    stopping: bool,
    circuit_open: bool,
    last_pending_pair: Option<String>,
    health: Option<tokio::task::JoinHandle<()>>,
    update: Option<Shared<BoxFuture<'static, UpdateResult>>>,
    host_trustd: Option<bool>,
}

pub struct Supervisor {
    opts: Options,
    state: Mutex<State>,
    starting: tokio::sync::Mutex<()>,
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
}

/// The same event names host-service logs.
fn log_event(event: &str, props: Value) {
    let mut line = json!({"component":"pty-daemon-supervisor","event":event});
    if let (Some(line), Value::Object(props)) = (line.as_object_mut(), props) {
        line.extend(props);
    }
    println!("{line}");
}

impl Supervisor {
    pub fn new(opts: Options) -> Arc<Self> {
        Arc::new(Self {
            opts,
            state: Mutex::default(),
            starting: tokio::sync::Mutex::new(()),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn org(&self) -> &str {
        &self.opts.namespace.organization
    }

    pub fn instance(&self) -> Option<Instance> {
        self.lock().instance.clone()
    }

    pub fn socket_path(&self) -> Option<PathBuf> {
        self.lock().instance.as_ref().map(|i| i.socket_path.clone())
    }

    /// The socket of a daemon whose manifest pid is alive, without starting one
    /// (`reachableDaemonSocketPath`).
    pub fn reachable_socket(&self) -> Option<PathBuf> {
        let manifest = self.opts.namespace.read()?;
        let pid = i32::try_from(manifest.pid).ok()?;
        tree::is_alive(pid).then(|| PathBuf::from(manifest.socket_path))
    }

    pub fn is_circuit_open(&self) -> bool {
        self.lock().circuit_open
    }

    pub fn clear_crash_circuit(&self) {
        let mut state = self.lock();
        state.circuit_open = false;
        state.crash_times.clear();
    }

    /// `daemon.getUpdateStatus`.
    pub fn update_status(&self) -> Option<Value> {
        self.lock().instance.as_ref().map(|i| {
            json!({"pending":i.update_pending,"running":i.running_version,
                "expected":i.expected_version,"autoUpdateFailure":i.auto_update_failure})
        })
    }

    /// `daemon.getHealth`.
    pub fn health(&self) -> Option<Value> {
        self.lock()
            .instance
            .as_ref()
            .map(|i| match i.unreachable_since {
                None => json!({"reachable":true,"unreachableForMs":0}),
                Some(since) => json!({"reachable":false,"unreachableForMs":now() - since}),
            })
    }

    /// None when there is no daemon or it does not answer in time, unlike an empty list.
    pub async fn list_sessions(&self, timeout: Duration) -> Option<Vec<SessionInfo>> {
        probe::list_sessions(&self.socket_path()?, timeout).await
    }

    async fn host_trustd(&self) -> bool {
        if let Some(known) = self.opts.host_trustd.or(self.lock().host_trustd) {
            return known;
        }
        let healthy = super::trustd::healthy().await;
        self.lock().host_trustd = Some(healthy);
        healthy
    }

    /// The running daemon, adopted or started. Fails while the crash circuit is open.
    pub async fn ensure(self: &Arc<Self>) -> Result<Instance> {
        let circuit = || {
            format!(
                "[pty-daemon:{}] crash circuit open: {CRASH_BUDGET} crashes within {}s. Restart the host-service to retry.",
                self.org(),
                CRASH_WINDOW_MS / 1000
            )
        };
        if self.is_circuit_open() {
            bail!(circuit());
        }
        if let Some(instance) = self.instance() {
            return Ok(instance);
        }
        let _start = self.starting.lock().await;
        if let Some(instance) = self.instance() {
            return Ok(instance);
        }
        self.start().await
    }

    async fn start(self: &Arc<Self>) -> Result<Instance> {
        if self.opts.kill_stale_for_dev {
            self.kill_stale_for_dev().await;
        }
        let mut adopted = self.try_adopt().await;
        if let Some(found) = adopted.as_ref().filter(|a| a.trustd_healthy == Some(false))
            && self.host_trustd().await
        {
            log_event(
                "pty_daemon_trustd_degraded_respawn",
                json!({"organizationId":self.org(),"pid":found.pid,"runningVersion":found.running_version}),
            );
            self.kill_adopted(found).await;
            adopted = None;
        }
        if let Some(adopted) = adopted {
            self.lock().instance = Some(adopted.clone());
            println!(
                "[pty-daemon:{}] adopted existing daemon pid={} runningVersion={} updatePending={}",
                self.org(),
                adopted.pid,
                adopted.running_version,
                adopted.update_pending
            );
            log_event(
                "pty_daemon_adopt",
                json!({"organizationId":self.org(),"pid":adopted.pid,
                    "ageSeconds":(now() - adopted.started_at) / 1000,
                    "runningVersion":adopted.running_version,"expectedVersion":adopted.expected_version,
                    "updatePending":adopted.update_pending}),
            );
            self.maybe_fire_update_pending(&adopted);
            self.start_health(adopted.pid, true);
            if adopted.update_pending && self.opts.auto_update {
                self.kickoff_auto_update(adopted.clone());
            }
            return Ok(adopted);
        }
        let instance = self.spawn().await?;
        log_event(
            "pty_daemon_spawn",
            json!({"organizationId":self.org(),"pid":instance.pid,
                "socketPath":instance.socket_path,"daemonVersion":instance.running_version}),
        );
        self.lock().last_pending_pair = None;
        Ok(instance)
    }

    fn maybe_fire_update_pending(&self, instance: &Instance) {
        let mut state = self.lock();
        if !instance.update_pending {
            state.last_pending_pair = None;
            return;
        }
        let pair = format!("{}:{}", instance.running_version, instance.expected_version);
        if state.last_pending_pair.as_ref() == Some(&pair) {
            return;
        }
        state.last_pending_pair = Some(pair);
        log_event(
            "pty_daemon_update_pending",
            json!({"organizationId":self.org(),"runningVersion":instance.running_version,
                "expectedVersion":instance.expected_version}),
        );
    }

    fn adopted(
        &self,
        pid: i32,
        socket: PathBuf,
        started_at: i64,
        probe: Option<&Probe>,
    ) -> Instance {
        Instance {
            pid,
            socket_path: socket,
            started_at,
            running_version: probe.map_or_else(|| "unknown".to_owned(), |p| p.version.clone()),
            expected_version: expected_version().to_owned(),
            update_pending: is_update_pending(probe.map(|p| p.version.as_str())),
            auto_update_failure: None,
            // The health poll clears it the moment the daemon answers.
            unreachable_since: probe.is_none().then(now),
            trustd_healthy: probe.and_then(|p| p.trustd_healthy),
        }
    }

    async fn try_adopt(&self) -> Option<Instance> {
        let ns = &self.opts.namespace;
        let expected = ns.socket_path();
        let Some(manifest) = ns.read() else {
            return self
                .try_adopt_from_socket(&expected, "manifest_missing")
                .await;
        };
        let pid = i32::try_from(manifest.pid).unwrap_or(0);
        if !tree::is_alive(pid) {
            ns.remove();
            return self
                .try_adopt_from_socket(&expected, "manifest_pid_dead")
                .await;
        }
        // A live pid may still hold the owner's shells: adopt it, never kill it. A failed probe
        // only means its version is unknown.
        let socket = PathBuf::from(&manifest.socket_path);
        let probe = probe::hello_with_retry(&socket, ADOPTION_PROBE_TOTAL, None, false).await;
        if probe.is_none() && !probe::is_connectable(&socket, Duration::from_secs(1)).await {
            // A live daemon keeps its listener however busy it is: this pid is someone else's,
            // most likely reused after a reboot. Never signal it.
            log_event(
                "pty_daemon_manifest_stale",
                json!({"organizationId":self.org(),"pid":manifest.pid,"socketPath":manifest.socket_path}),
            );
            ns.remove();
            return self
                .try_adopt_from_socket(&expected, "manifest_socket_unreachable")
                .await;
        }
        if let Some(found) = probe.as_ref().filter(|p| p.pid.is_some_and(|p| p != pid)) {
            // Another daemon serves the socket: trust it, not the manifest's pid.
            log_event(
                "pty_daemon_manifest_pid_mismatch",
                json!({"organizationId":self.org(),"manifestPid":manifest.pid,
                    "probedPid":found.pid,"socketPath":manifest.socket_path}),
            );
            ns.remove();
            if let Some(adopted) = self.adopt_from_probe(&socket, found, "manifest_pid_mismatch") {
                return Some(adopted);
            }
            return self
                .try_adopt_from_socket(&expected, "manifest_pid_mismatch")
                .await;
        }
        Some(self.adopted(pid, socket, manifest.started_at, probe.as_ref()))
    }

    async fn try_adopt_from_socket(&self, socket: &Path, reason: &str) -> Option<Instance> {
        if !probe::is_connectable(socket, Duration::from_secs(1)).await {
            return None;
        }
        let mut found = probe::hello_with_retry(socket, ADOPTION_PROBE_TOTAL, None, false).await;
        if found.is_none() {
            // It accepted a moment ago, so most likely a daemon too busy to answer. Starting one
            // now would unlink its path and orphan its shells.
            log_event(
                "pty_daemon_socket_adopt_escalated",
                json!({"organizationId":self.org(),"socketPath":socket,"sourceReason":reason,
                    "timeoutMs":LIVE_SOCKET_TOTAL.as_millis()}),
            );
            found =
                probe::hello_with_retry(socket, LIVE_SOCKET_TOTAL, Some(LIVE_SOCKET_ATTEMPT), true)
                    .await;
        }
        let Some(found) = found else {
            log_event(
                "pty_daemon_socket_adopt_rejected",
                json!({"organizationId":self.org(),"socketPath":socket,
                    "reason":"version_probe_failed","sourceReason":reason}),
            );
            return None;
        };
        self.adopt_from_probe(socket, &found, reason)
    }

    fn adopt_from_probe(&self, socket: &Path, found: &Probe, reason: &str) -> Option<Instance> {
        let Some(pid) = found.pid.filter(|pid| tree::is_alive(*pid)) else {
            log_event(
                "pty_daemon_socket_adopt_rejected",
                json!({"organizationId":self.org(),"socketPath":socket,"reason":"pid_unavailable",
                    "sourceReason":reason,"probedPid":found.pid}),
            );
            return None;
        };
        let started_at = now();
        self.write_manifest(pid, socket, started_at, None);
        log_event(
            "pty_daemon_socket_adopt_manifest_recovered",
            json!({"organizationId":self.org(),"pid":pid,"socketPath":socket,
                "sourceReason":reason,"runningVersion":found.version}),
        );
        let mut instance = self.adopted(pid, socket.to_owned(), started_at, Some(found));
        instance.unreachable_since = None;
        Some(instance)
    }

    fn write_manifest(
        &self,
        pid: i32,
        socket: &Path,
        started_at: i64,
        versions: Option<Vec<Value>>,
    ) {
        let manifest = Manifest {
            pid: pid.into(),
            socket_path: socket.display().to_string(),
            protocol_versions: versions.unwrap_or_else(|| vec![PROTOCOL.into()]),
            started_at,
            organization_id: self.org().to_owned(),
            handoff_in_progress: None,
            handoff_snapshot_path: None,
            handoff_successor_pid: None,
        };
        if let Err(error) = self.opts.namespace.write(&manifest) {
            eprintln!(
                "[pty-daemon:{}] the manifest was not written: {error}",
                self.org()
            );
        }
    }

    /// An adopted daemon has no child handle: end its tree and clear its manifest and socket.
    async fn kill_adopted(&self, instance: &Instance) {
        tree::terminate_tree(instance.pid, Signal::TERM).await;
        self.opts.namespace.remove();
        let _ = std::fs::remove_file(&instance.socket_path);
    }

    async fn kill_stale_for_dev(&self) {
        let ns = &self.opts.namespace;
        let Some(manifest) = ns.read() else { return };
        let pid = i32::try_from(manifest.pid).unwrap_or(0);
        if tree::is_alive(pid) {
            println!(
                "[pty-daemon:{}] DEV: killing leftover daemon pid={pid} so the next bootstrap picks up fresh bundle code",
                self.org()
            );
            tree::terminate_tree(pid, Signal::TERM).await;
        }
        ns.remove();
    }

    fn open_log(path: &Path) -> Option<std::fs::File> {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        let dir = path.parent()?;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .ok()?;
        if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
            let _ = std::fs::write(path, "");
        }
        std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o600)
            .open(path)
            .ok()
    }

    async fn spawn(self: &Arc<Self>) -> Result<Instance> {
        let host_trustd = self.host_trustd().await;
        let ns = &self.opts.namespace;
        let socket = ns.socket_path();
        let log = ns.dir().join("pty-daemon.log");
        if probe::is_connectable(&socket, Duration::from_secs(1)).await {
            log_event(
                "pty_daemon_spawn_over_live_socket",
                json!({"organizationId":self.org(),"socketPath":socket,
                    "reason":"adoption conceded but the socket is still accepting"}),
            );
        }
        if !script_exists(&self.opts.script) {
            bail!(
                "[pty-daemon:{}] script not found at {} — has the daemon binary been bundled?",
                self.org(),
                self.opts.script.display()
            );
        }
        let output = Self::open_log(&log);
        let stdio = |file: &Option<std::fs::File>| {
            file.as_ref()
                .and_then(|f| f.try_clone().ok())
                .map_or_else(std::process::Stdio::null, std::process::Stdio::from)
        };
        println!(
            "[pty-daemon:{}] spawning {} → {} (log: {})",
            self.org(),
            self.opts.script.display(),
            socket.display(),
            log.display()
        );
        let mut command = tokio::process::Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(RAISE_FILES)
            .arg("sh")
            .arg(&self.opts.node)
            .args(&self.opts.node_args)
            .arg(&self.opts.script)
            .arg(format!("--socket={}", socket.display()))
            .arg(format!("--buffer-bytes={REPLAY_BUFFER_BYTES}"))
            .envs(self.opts.env.iter().map(|(k, v)| (k, v)))
            .env("ORGANIZATION_ID", self.org())
            .env("ORGANON_PTY_DAEMON_VERSION", expected_version())
            .stdin(std::process::Stdio::null())
            .stdout(stdio(&output))
            .stderr(stdio(&output))
            // Its own group, so a signal to this host's group never reaches the shells.
            .process_group(0);
        let mut child = command.spawn()?;
        let Some(pid) = child.id().and_then(|id| i32::try_from(id).ok()) else {
            bail!("[pty-daemon:{}] failed to spawn", self.org());
        };
        if !wait_for_socket(&socket, SOCKET_READY).await {
            let early = child.try_wait().ok().flatten();
            tree::terminate_tree(pid, Signal::TERM).await;
            let tail = std::fs::read(&log).map_or_else(
                |_| "(no log file written)".to_owned(),
                |bytes| {
                    let text = String::from_utf8_lossy(&bytes);
                    let start = text.char_indices().rev().nth(1999).map_or(0, |(at, _)| at);
                    text[start..].to_owned()
                },
            );
            log_event(
                "pty_daemon_spawn_failed",
                json!({"organizationId":self.org(),"reason":"socket-not-ready",
                    "timeoutMs":SOCKET_READY.as_millis(),"earlyExitCode":early.and_then(|s| s.code())}),
            );
            bail!(
                "[pty-daemon:{}] socket did not become ready within {}ms (childPid={pid}, earlyExit={}). Log tail:\n{tail}",
                self.org(),
                SOCKET_READY.as_millis(),
                early.map_or_else(|| "still alive".to_owned(), |s| s.to_string())
            );
        }
        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            let code = child.wait().await.ok().and_then(|s| s.code());
            if let Some(me) = weak.upgrade() {
                me.on_child_exit(pid, code);
            }
        });
        let started_at = now();
        self.write_manifest(pid, &socket, started_at, None);
        let instance = Instance {
            pid,
            socket_path: socket.clone(),
            started_at,
            running_version: expected_version().to_owned(),
            expected_version: expected_version().to_owned(),
            update_pending: false,
            auto_update_failure: None,
            unreachable_since: None,
            // It inherits this host's bootstrap.
            trustd_healthy: Some(host_trustd),
        };
        {
            let mut state = self.lock();
            state.instance = Some(instance.clone());
            // A stop before this start is over: its daemon has ended.
            state.stopping = false;
        }
        self.start_health(pid, false);
        println!(
            "[pty-daemon:{}] spawned pid={pid} socket={}",
            self.org(),
            socket.display()
        );
        Ok(instance)
    }

    fn on_child_exit(self: &Arc<Self>, pid: i32, code: Option<i32>) {
        println!("[pty-daemon:{}] exited with code {code:?}", self.org());
        let mut state = self.lock();
        // Stopped or handed off on purpose: `stop` already cleared it, and an update keeps the
        // predecessor until its successor is known, so `ensure` never starts a daemon over it.
        if state.stopping {
            return;
        }
        let Some(current) = state.instance.take_if(|i| i.pid == pid) else {
            return;
        };
        self.opts.namespace.remove();
        let at = now();
        state.crash_times.retain(|t| at - t < CRASH_WINDOW_MS);
        state.crash_times.push(at);
        let crashes = state.crash_times.len();
        log_event(
            "pty_daemon_crash",
            json!({"organizationId":self.org(),"exitCode":code,"crashesInWindow":crashes,
                "windowSeconds":CRASH_WINDOW_MS / 1000,"ageSeconds":(at - current.started_at) / 1000}),
        );
        if crashes > CRASH_BUDGET {
            state.circuit_open = true;
            eprintln!(
                "[pty-daemon:{}] crash circuit OPEN — {crashes} crashes in {}s; refusing further respawns until clearCrashCircuit() is called",
                self.org(),
                CRASH_WINDOW_MS / 1000
            );
            log_event(
                "pty_daemon_circuit_open",
                json!({"organizationId":self.org(),"crashesInWindow":crashes}),
            );
            return;
        }
        drop(state);
        eprintln!(
            "[pty-daemon:{}] auto-respawning after unexpected exit ({crashes}/{CRASH_BUDGET} in window)",
            self.org()
        );
        let me = self.clone();
        tokio::spawn(async move {
            if let Err(error) = me.ensure().await {
                eprintln!("[pty-daemon:{}] auto-respawn failed: {error:#}", me.org());
            }
        });
    }

    fn stop_health(&self) {
        if let Some(poll) = self.lock().health.take() {
            poll.abort();
        }
    }

    /// The pid every 2 s, and whether the socket answers every 5 s. An adopted daemon has no child
    /// to say it ended, so this notices instead and clears it for the next `ensure`.
    fn start_health(self: &Arc<Self>, pid: i32, adopted: bool) {
        self.stop_health();
        let weak = Arc::downgrade(self);
        let poll = tokio::spawn(async move {
            let probing = Arc::new(AtomicBool::new(false));
            let mut last_probe: Option<Instant> = None;
            let mut tick = tokio::time::interval(PID_LIVENESS);
            tick.tick().await;
            loop {
                tick.tick().await;
                let Some(me) = weak.upgrade() else { return };
                if !tree::is_alive(pid) {
                    me.lock().health = None;
                    if adopted {
                        println!(
                            "[pty-daemon:{}] adopted process {pid} died — clearing instance for next-ensure respawn",
                            me.org()
                        );
                        if me.lock().instance.take_if(|i| i.pid == pid).is_some() {
                            me.opts.namespace.remove();
                        }
                    }
                    return;
                }
                if probing.load(Ordering::SeqCst)
                    || last_probe.is_some_and(|at| at.elapsed() < REACHABILITY)
                {
                    continue;
                }
                probing.store(true, Ordering::SeqCst);
                last_probe = Some(Instant::now());
                let probing = probing.clone();
                tokio::spawn(async move {
                    me.refresh_reachability(pid).await;
                    probing.store(false, Ordering::SeqCst);
                });
            }
        });
        self.lock().health = Some(poll);
    }

    async fn refresh_reachability(self: &Arc<Self>, pid: i32) {
        let Some(socket) = self
            .instance()
            .filter(|i| i.pid == pid)
            .map(|i| i.socket_path)
        else {
            return;
        };
        let found = probe::hello_with_retry(&socket, REACHABILITY_TOTAL, None, false).await;
        let late_trustd = {
            let mut state = self.lock();
            let Some(current) = state.instance.as_mut().filter(|i| i.pid == pid) else {
                return;
            };
            let Some(found) = found else {
                current.unreachable_since.get_or_insert_with(now);
                return;
            };
            current.unreachable_since = None;
            let mut stale = None;
            if current.running_version == "unknown" {
                current.running_version = found.version.clone();
                current.update_pending = is_update_pending(Some(&found.version));
                stale = Some(current.clone());
            }
            let late =
                (current.trustd_healthy.is_none() && found.trustd_healthy.is_some()).then(|| {
                    current.trustd_healthy = found.trustd_healthy;
                    current.clone()
                });
            drop(state);
            if let Some(stale) = stale {
                self.maybe_fire_update_pending(&stale);
                if stale.update_pending && self.opts.auto_update {
                    self.kickoff_auto_update(stale);
                }
            }
            late
        };
        // Only ever filled in while unknown, so a long-adopted daemon is never killed mid-life.
        let Some(current) = late_trustd.filter(|c| c.trustd_healthy == Some(false)) else {
            return;
        };
        if !self.host_trustd().await || self.instance().as_ref() != Some(&current) {
            return;
        }
        log_event(
            "pty_daemon_trustd_degraded_respawn",
            json!({"organizationId":self.org(),"pid":current.pid,
                "runningVersion":current.running_version,"lateReport":true}),
        );
        self.stop_health();
        self.kill_adopted(&current).await;
        let _ = self.lock().instance.take_if(|i| i.pid == pid);
        let me = self.clone();
        tokio::spawn(async move {
            if let Err(error) = me.ensure().await {
                eprintln!(
                    "[pty-daemon:{}] respawn after late degraded report failed: {error:#}",
                    me.org()
                );
            }
        });
    }

    fn kickoff_auto_update(self: &Arc<Self>, instance: Instance) {
        log_event(
            "pty_daemon_auto_update_attempt",
            json!({"organizationId":self.org(),"runningVersion":instance.running_version,
                "expectedVersion":instance.expected_version,"pid":instance.pid}),
        );
        let me = self.clone();
        tokio::spawn(async move {
            let (update, started) = me.start_update();
            match update.await {
                Ok(successor) => log_event(
                    "pty_daemon_auto_update_ok",
                    json!({"organizationId":me.org(),"previousPid":instance.pid,
                        "successorPid":successor,"previousVersion":instance.running_version}),
                ),
                Err(reason) => {
                    let pending = started
                        && instance.update_pending
                        && me.instance().is_some_and(|i| i.pid == instance.pid);
                    log_event(
                        "pty_daemon_auto_update_failed",
                        json!({"organizationId":me.org(),"pid":instance.pid,
                            "runningVersion":instance.running_version,
                            "expectedVersion":instance.expected_version,"reason":reason,"leftPending":pending}),
                    );
                    if pending {
                        me.record_auto_update_failure(&instance, reason);
                    }
                }
            }
        });
    }

    fn record_auto_update_failure(&self, instance: &Instance, reason: String) {
        let mut state = self.lock();
        let Some(current) = state
            .instance
            .as_mut()
            .filter(|c| c.pid == instance.pid && c.update_pending)
        else {
            return;
        };
        let failed_at = now();
        current.auto_update_failure = Some(AutoUpdateFailure {
            id: format!(
                "{}:{}:{}:{failed_at}",
                current.pid, current.running_version, current.expected_version
            ),
            reason,
            failed_at,
        });
    }

    /// Hands the daemon's sessions to the bundled daemon, keeping every shell. Concurrent callers
    /// share one run.
    pub async fn update(self: &Arc<Self>) -> UpdateResult {
        self.start_update().0.await
    }

    fn start_update(self: &Arc<Self>) -> (Shared<BoxFuture<'static, UpdateResult>>, bool) {
        let mut state = self.lock();
        if let Some(running) = state.update.clone() {
            return (running, false);
        }
        let me = self.clone();
        // Spawned, so a caller that stops waiting does not leave the handoff half done.
        let task = tokio::spawn(async move {
            let result = me.run_update().await;
            me.lock().update = None;
            result
        });
        let run = async move {
            task.await
                .unwrap_or_else(|error| Err(format!("update task failed: {error}")))
        }
        .boxed()
        .shared();
        state.update = Some(run.clone());
        (run, true)
    }

    async fn run_update(self: &Arc<Self>) -> UpdateResult {
        let Some(instance) = self.instance() else {
            return Err("no daemon running for this org".into());
        };
        let ns = &self.opts.namespace;
        // Its exit is expected now, not a crash.
        self.lock().stopping = true;
        self.stop_health();
        let existing = ns.read();
        if let Some(existing) = &existing {
            let mut marked = existing.clone();
            marked.handoff_in_progress = Some(true);
            let _ = ns.write(&marked);
        }
        let restore = || {
            self.lock().stopping = false;
            if let Some(existing) = &existing {
                let _ = ns.write(existing);
            }
            self.start_health(instance.pid, true);
        };
        let answer = match DaemonClient::connect(&instance.socket_path).await {
            Ok(client) => {
                let answer = client.prepare_upgrade().await;
                client.dispose().await;
                answer
            }
            Err(error) => Err(error),
        };
        let successor = match answer {
            Err(error) => {
                restore();
                return Err(format!("prepareUpgrade transport: {error}"));
            }
            Ok(result) if result["ok"] == true => {
                let Some(pid) = probe::positive_pid(&result["successorPid"]) else {
                    restore();
                    return Err("handoff acknowledged without a successor pid".into());
                };
                pid
            }
            Ok(result) => {
                restore();
                return Err(result["reason"].as_str().unwrap_or("unknown").to_owned());
            }
        };
        // The probe must not reach the predecessor and take its old version for the successor's.
        if !tree::wait_for_exit(instance.pid, HANDOFF_PREDECESSOR_EXIT).await {
            log_event(
                "pty_daemon_update_predecessor_escalate",
                json!({"organizationId":self.org(),"predecessorPid":instance.pid,
                    "successorPid":successor,"timeoutMs":HANDOFF_PREDECESSOR_EXIT.as_millis()}),
            );
            tree::signal_pid(instance.pid, Signal::KILL);
            if !tree::wait_for_exit(instance.pid, TERMINATE).await {
                restore();
                return Err(format!(
                    "predecessor pid {} did not exit within {}ms after handoff ack",
                    instance.pid,
                    (HANDOFF_PREDECESSOR_EXIT + TERMINATE).as_millis()
                ));
            }
        }
        let found =
            probe::hello_with_retry(&instance.socket_path, HANDOFF_PROBE_TOTAL, None, false).await;
        let started_at = now();
        let version = found.as_ref().map(|p| p.version.clone());
        {
            let mut state = self.lock();
            state.instance = Some(Instance {
                pid: successor,
                socket_path: instance.socket_path.clone(),
                started_at,
                running_version: version.clone().unwrap_or_else(|| "unknown".into()),
                expected_version: expected_version().to_owned(),
                update_pending: is_update_pending(version.as_deref()),
                auto_update_failure: None,
                unreachable_since: found.is_none().then(now),
                trustd_healthy: None,
            });
            state.stopping = false;
            state.last_pending_pair = None;
        }
        // Always, so the next start adopts the successor from its manifest.
        self.write_manifest(
            successor,
            &instance.socket_path,
            started_at,
            existing.map(|m| m.protocol_versions),
        );
        self.start_health(successor, true);
        log_event(
            "pty_daemon_update",
            json!({"organizationId":self.org(),"previousPid":instance.pid,"successorPid":successor,
                "previousVersion":instance.running_version,
                "successorVersion":version.unwrap_or_else(|| "unknown".into())}),
        );
        Ok(successor)
    }

    /// The owner asked for it: the shells end and a fresh daemon starts, crash circuit cleared.
    pub async fn restart(self: &Arc<Self>) -> Result<()> {
        let previous = self.instance();
        let had_circuit_open = self.is_circuit_open();
        // A start or an update under way finishes before anything is stopped.
        drop(self.starting.lock().await);
        let update = self.lock().update.clone();
        if let Some(update) = update {
            let _ = update.await;
        }
        self.stop().await;
        self.clear_crash_circuit();
        log_event(
            "pty_daemon_user_restart",
            json!({"organizationId":self.org(),"hadCircuitOpen":had_circuit_open,
                "previousRunningVersion":previous.as_ref().map(|p| &p.running_version),
                "previousExpectedVersion":previous.as_ref().map(|p| &p.expected_version),
                "previousUpdatePending":previous.as_ref().map(|p| p.update_pending)}),
        );
        self.ensure().await.map(|_| ())
    }

    pub async fn stop(&self) {
        let instance = self.lock().instance.take();
        self.stop_health();
        let Some(instance) = instance else { return };
        self.lock().stopping = true;
        tree::terminate_tree(instance.pid, Signal::TERM).await;
        self.opts.namespace.remove();
    }
}

async fn wait_for_socket(socket: &Path, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if socket.exists() && probe::is_connectable(socket, Duration::from_millis(200)).await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

/// The daemon runs under Electron as Node, which reads files inside `app.asar`; the
/// archive is one file to the OS, so a script in it counts when the archive exists.
fn script_exists(script: &std::path::Path) -> bool {
    script.exists()
        || script
            .ancestors()
            .skip(1)
            .any(|dir| dir.extension().is_some_and(|e| e == "asar") && dir.is_file())
}

#[cfg(test)]
mod script_exists_tests {
    #[test]
    fn a_script_inside_an_asar_archive_counts() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("app.asar");
        assert!(!super::script_exists(
            &archive.join("dist/main/pty-daemon.js")
        ));
        std::fs::write(&archive, b"x").unwrap();
        assert!(super::script_exists(
            &archive.join("dist/main/pty-daemon.js")
        ));
        assert!(!super::script_exists(
            &dir.path().join("dist/main/pty-daemon.js")
        ));
    }
}
