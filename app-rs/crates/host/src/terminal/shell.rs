//! When a new shell is ready for typed input, and typing the command a terminal starts with
//! (terminal.ts's shell readiness and `queueInitialCommand`, shell-ready-evidence.ts, and the
//! shared OSC 133;A scanner).
//!
//! A shell launched with Organon's wrapper prints OSC 133;A at its first prompt. The marker is
//! taken out of the stream; until it comes (or a timeout passes) the initial command waits. What
//! each shell did is kept per machine in `shell-ready-evidence.json`, so a profile that never
//! prints the marker waits two seconds instead of fifteen. Without a marker the command is typed
//! once the output goes quiet, and its echo is checked: a startup `read` can eat the first bytes.

use super::Session;
use super::launch::{fish_prompt_command, parse_heredoc_prompt, quote_single};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};

pub const READY_TIMEOUT: Duration = Duration::from_secs(15);
/// The wait when this machine's profile is known to never print the marker.
pub const MISSING_MARKER_GRACE: Duration = Duration::from_secs(2);
/// After a timeout, a late marker still counts as evidence for this long after the start.
const LATE_MARKER_OBSERVATION: Duration = READY_TIMEOUT;
const GRACE_ECHO_WINDOW: Duration = Duration::from_millis(1200);
const GRACE_ECHO_QUIET: Duration = Duration::from_millis(250);
const ECHO_MAX_RETYPES: usize = 2;
const UNGATED_QUIESCENT: Duration = Duration::from_millis(500);
const UNGATED_QUIESCENCE_CAP: Duration = Duration::from_secs(8);
const UNGATED_ECHO_WINDOW: Duration = Duration::from_millis(1800);
/// Text and its Enter go in separate writes: plugin init can flush an Enter sent with the text.
pub const ENTER_DELAY: Duration = Duration::from_millis(500);
/// Canonical mode drops typed bytes past MAX_CANON (1024 on macOS); longer commands are staged.
const MAX_TYPED_COMMAND_BYTES: usize = 512;
const LAUNCH_SCRIPT_STALE: Duration = Duration::from_secs(60 * 60);
const EVIDENCE_FILE: &str = "shell-ready-evidence.json";
const FISH_STAGE_FAILED: &[u8] = "\r\n\x1b[31m[organon] Failed to stage the agent prompt for fish — the agent was not started. Retry the launch; see host-service logs for the cause.\x1b[0m\r\n".as_bytes();

const MARKER: &[u8] = b"\x1b]133;A";

/// `scanForShellReady`: finds OSC 133;A (ended by BEL or ST) across chunks and drops it.
#[derive(Default)]
pub struct MarkerScan {
    pos: usize,
    held: Vec<u8>,
    awaiting_st: bool,
}

impl MarkerScan {
    /// The output without the marker, and whether the marker ended in this chunk.
    pub fn scan(&mut self, data: &[u8]) -> (Vec<u8>, bool) {
        let mut out = Vec::with_capacity(data.len());
        for (i, &b) in data.iter().enumerate() {
            if self.pos < MARKER.len() {
                if b == MARKER[self.pos] {
                    self.held.push(b);
                    self.pos += 1;
                } else {
                    out.append(&mut self.held);
                    self.pos = 0;
                    if b == MARKER[0] {
                        self.held.push(b);
                        self.pos = 1;
                    } else {
                        out.push(b);
                    }
                }
            } else {
                if (self.awaiting_st && b == b'\\') || b == 0x07 {
                    self.held.clear();
                    self.pos = 0;
                    self.awaiting_st = false;
                    out.extend_from_slice(&data[i + 1..]);
                    return (out, true);
                }
                self.awaiting_st = b == 0x1b;
                self.held.push(b);
            }
        }
        (out, false)
    }

    /// A marker prefix that never ended is real output.
    fn release(&mut self) -> Vec<u8> {
        self.pos = 0;
        self.awaiting_st = false;
        std::mem::take(&mut self.held)
    }
}

/// shell-ready-evidence.ts: per shell name, `delivered` or `missing`, in the app home.
pub struct Evidence {
    dir: Option<PathBuf>,
    map: Mutex<Option<HashMap<String, String>>>,
}

impl Evidence {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            map: Mutex::default(),
        }
    }

    fn load(&self) -> MutexGuard<'_, Option<HashMap<String, String>>> {
        let mut map = self
            .map
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if map.is_none() {
            let read = self
                .dir
                .as_ref()
                .and_then(|dir| std::fs::read_to_string(dir.join(EVIDENCE_FILE)).ok())
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
            let mut loaded = HashMap::new();
            if let Some(serde_json::Value::Object(entries)) = read {
                for (shell, value) in entries {
                    if let Some(value @ ("delivered" | "missing")) = value.as_str() {
                        loaded.insert(shell, value.to_owned());
                    }
                }
            }
            *map = Some(loaded);
        }
        map
    }

    pub fn get(&self, shell: &str) -> Option<String> {
        self.load().as_ref()?.get(shell).cloned()
    }

    /// Best effort, written then renamed so another host never reads half a file.
    pub fn record(&self, shell: &str, evidence: &str) {
        let mut map = self.load();
        let Some(entries) = map.as_mut() else { return };
        if entries.get(shell).map(String::as_str) == Some(evidence) {
            return;
        }
        entries.insert(shell.to_owned(), evidence.to_owned());
        let Some(dir) = &self.dir else { return };
        let sorted: serde_json::Map<String, serde_json::Value> = entries
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().into()))
            .collect();
        let text = serde_json::to_string_pretty(&sorted).unwrap_or_default() + "\n";
        let target = dir.join(EVIDENCE_FILE);
        let tmp = dir.join(format!("{EVIDENCE_FILE}.{}.tmp", std::process::id()));
        // Under the lock: writes of this process never share the temporary file. A few bytes,
        // written only when a shell's evidence changes.
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &target);
        }
        drop(map);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Starting; the scanner looks for the marker.
    Pending,
    Ready,
    /// The marker did not come in time; the command runs anyway.
    TimedOut,
    /// This launch has no marker.
    Unsupported,
    /// The session ended first; the command never runs.
    Cancelled,
}

struct Inner {
    state: State,
    scan: MarkerScan,
    used_grace: bool,
    late_recorded: bool,
    seen_output: bool,
    command_queued: bool,
    /// Every output chunk, while a launch waits for its echo or for quiet.
    probe: Option<mpsc::UnboundedSender<Vec<u8>>>,
}

/// One session's shell readiness.
pub struct Ready {
    inner: Mutex<Inner>,
    settled: watch::Sender<bool>,
    pub shell_name: String,
    started: Instant,
    evidence: Option<Arc<Evidence>>,
}

impl Ready {
    /// A new shell waits for its marker when its launch prints one; an adopted shell is past
    /// its start, and its initial command ran in an earlier host's lifetime.
    pub fn new(shell: &str, marker: bool, adopted: bool, evidence: Option<Arc<Evidence>>) -> Self {
        let state = match (marker && !adopted, adopted) {
            (true, _) => State::Pending,
            (false, true) => State::Ready,
            (false, false) => State::Unsupported,
        };
        Self {
            inner: Mutex::new(Inner {
                state,
                scan: MarkerScan::default(),
                used_grace: false,
                late_recorded: false,
                seen_output: false,
                command_queued: adopted,
                probe: None,
            }),
            settled: watch::Sender::new(state != State::Pending),
            shell_name: super::launch::shell_name(shell).to_owned(),
            started: Instant::now(),
            evidence,
        }
    }

    /// For sessions made without a launch (tests).
    pub fn unsupported() -> Self {
        Self::new("sh", false, false, None)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn state(&self) -> State {
        self.lock().state
    }

    /// How long a pending shell waits: short when this machine's profile never printed it.
    pub fn timeout(&self) -> Option<Duration> {
        let mut inner = self.lock();
        if inner.state != State::Pending {
            return None;
        }
        let missing = self
            .evidence
            .as_ref()
            .and_then(|e| e.get(&self.shell_name))
            .is_some_and(|e| e == "missing");
        inner.used_grace = missing;
        Some(if missing {
            MISSING_MARKER_GRACE
        } else {
            READY_TIMEOUT
        })
    }

    fn record(&self, evidence: &str) {
        if let Some(store) = &self.evidence {
            store.record(&self.shell_name, evidence);
        }
    }

    /// The chunk as the session delivers it: without the marker while pending.
    pub fn filter(&self, chunk: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        self.pass(chunk, |bytes| out.extend_from_slice(bytes));
        out
    }

    /// [`Ready::filter`], delivering under this lock so a timeout's held bytes and the stream
    /// keep their order (host-service delivers both on its one thread).
    pub fn pass(&self, chunk: &[u8], deliver: impl FnOnce(&[u8])) {
        let mut inner = self.lock();
        let mut bytes = chunk.to_vec();
        if inner.state == State::Pending {
            let (out, matched) = inner.scan.scan(chunk);
            bytes = out;
            if matched {
                inner.state = State::Ready;
                self.record("delivered");
                self.settled.send_replace(true);
            }
        } else if inner.state == State::TimedOut
            && !inner.late_recorded
            && self.started.elapsed() < LATE_MARKER_OBSERVATION
            // Evidence only: a late marker shows this profile prints it after all.
            && inner.scan.scan(chunk).1
        {
            inner.late_recorded = true;
            self.record("delivered");
        }
        if !bytes.is_empty() {
            inner.seen_output = true;
            if let Some(probe) = &inner.probe {
                let _ = probe.send(bytes.clone());
            }
            deliver(&bytes);
        }
    }

    /// The marker did not come: the held prefix is released as output. Output without a marker
    /// marks this profile `missing`; no output says nothing (the shell may not have started).
    pub fn time_out(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.time_out_with(|held| out.extend_from_slice(held));
        out
    }

    pub fn time_out_with(&self, deliver: impl FnOnce(&[u8])) {
        let mut inner = self.lock();
        if inner.state != State::Pending {
            return;
        }
        inner.state = State::TimedOut;
        let held = inner.scan.release();
        if !held.is_empty() {
            deliver(&held);
        }
        if inner.seen_output || !held.is_empty() {
            self.record("missing");
        }
        self.settled.send_replace(true);
    }

    /// The session ended: waiting commands are dropped.
    pub fn cancel(&self) {
        let mut inner = self.lock();
        if inner.state == State::Pending {
            inner.state = State::Cancelled;
            drop(inner);
            self.settled.send_replace(true);
        }
    }

    async fn settled(&self) {
        let mut rx = self.settled.subscribe();
        let _ = rx.wait_for(|settled| *settled).await;
    }

    fn take_command(&self) -> bool {
        let mut inner = self.lock();
        !std::mem::replace(&mut inner.command_queued, true)
    }

    fn probe(&self) -> mpsc::UnboundedReceiver<Vec<u8>> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.lock().probe = Some(tx);
        rx
    }

    fn end_probe(&self) {
        self.lock().probe = None;
    }
}

/// Removes launch files a crashed host left behind; a file younger than an hour may belong to
/// another host's launch under way.
pub fn sweep_stale_launch_scripts(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with("organon-launch-")
        {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > LAUNCH_SCRIPT_STALE));
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn safe_id(terminal: &str) -> String {
    terminal
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(60)
        .collect()
}

fn random_hex() -> String {
    crate::js::random_uuid()
        .map(|u| u.replace('-', "")[..8].to_owned())
        .unwrap_or_else(|| format!("{:08x}", std::process::id()))
}

/// A new file only this user reads; fails when the name is taken.
fn write_new(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?
        .write_all(text.as_bytes())
}

/// `stageInitialCommandScript`: a long command sourced from a file that removes itself first.
fn stage_script(
    dir: &Path,
    terminal: &str,
    shell: &str,
    command: &str,
) -> Option<(String, PathBuf)> {
    let path = dir.join(format!(
        "organon-launch-{}-{}.sh",
        safe_id(terminal),
        random_hex()
    ));
    let quoted = quote_single(&path.to_string_lossy());
    let source = if shell == "fish" { "source" } else { "." };
    match write_new(&path, &format!("command rm -f -- {quoted}\n{command}\n")) {
        Ok(()) => Some((format!("{source} {quoted}"), path)),
        Err(error) => {
            eprintln!("[terminal] failed to stage long initial command; typing it: {error}");
            None
        }
    }
}

/// `commandEchoProbe`: the leading printable ASCII (at most 32), when at least 6 long.
pub fn echo_probe(typed: &str) -> Option<String> {
    let probe: String = typed
        .chars()
        .take_while(|c| (' '..='~').contains(c))
        .take(32)
        .collect();
    (probe.len() >= 6).then_some(probe)
}

/// `stripEchoDecorations`: escape sequences and control bytes out, so colors and repaints
/// between the echoed characters do not hide them.
pub fn strip_echo_decorations(raw: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < raw.len() {
        let b = raw[i];
        if b == 0x1b {
            match raw.get(i + 1) {
                // OSC: to BEL or ST, or the next ESC.
                Some(b']') => {
                    i += 2;
                    while i < raw.len() && raw[i] != 0x07 && raw[i] != 0x1b {
                        i += 1;
                    }
                    if raw.get(i) == Some(&0x07) {
                        i += 1;
                    } else if raw.get(i) == Some(&0x1b) && raw.get(i + 1) == Some(&b'\\') {
                        i += 2;
                    }
                }
                // DCS, SOS, PM, APC: to ST or BEL, or the end.
                Some(b'P' | b'X' | b'^' | b'_') => {
                    i += 2;
                    while i < raw.len()
                        && raw[i] != 0x07
                        && !(raw[i] == 0x1b && raw.get(i + 1) == Some(&b'\\'))
                    {
                        i += 1;
                    }
                    i += if raw.get(i) == Some(&0x07) {
                        1
                    } else if i < raw.len() {
                        2
                    } else {
                        0
                    };
                }
                Some(b'[') => {
                    let mut j = i + 2;
                    while raw.get(j).is_some_and(|c| b"0123456789;:?<=>".contains(c)) {
                        j += 1;
                    }
                    while raw.get(j).is_some_and(|c| (0x20..=0x2f).contains(c)) {
                        j += 1;
                    }
                    if raw.get(j).is_some_and(|c| (0x40..=0x7e).contains(c)) {
                        i = j + 1;
                    } else {
                        // Not a whole CSI: the two-byte rule takes ESC and `[`.
                        i += 2;
                    }
                }
                Some(_) => i += 2,
                None => i += 1,
            }
            continue;
        }
        if b >= 0x20 && b != 0x7f {
            // Latin-1, as the original reads the stream.
            out.push(char::from(b));
        }
        i += 1;
    }
    out
}

#[derive(Debug, PartialEq)]
pub enum Echo {
    Absent,
    Intact,
    /// A startup reader took leading bytes, and the editor re-echoed the rest.
    Mangled,
}

/// `judgeCommandEcho`.
pub fn judge_echo(cleaned: &str, probe: &str) -> Echo {
    let Some(last) = cleaned.rfind(probe) else {
        return Echo::Absent;
    };
    let tail = &cleaned[last + probe.len()..];
    for cut in 1..=probe.len().saturating_sub(3) {
        if tail.contains(&probe[cut..]) {
            return Echo::Mangled;
        }
    }
    Echo::Intact
}

/// `unexpectedEchoTail`: output after the echo that the typed command does not explain.
pub fn unexpected_tail(tail: &str, expected: &str) -> String {
    let seen: String = tail.chars().filter(|c| !c.is_whitespace()).collect();
    let expected: String = expected.chars().filter(|c| !c.is_whitespace()).collect();
    if expected.starts_with(&seen) {
        String::new()
    } else if let Some(rest) = seen.strip_prefix(&expected) {
        rest.to_owned()
    } else {
        seen
    }
}

/// `waitForCommandEcho`: true once the probe echoed intact and the stream then stayed quiet.
async fn wait_for_echo(
    ready: &Ready,
    mut rx: mpsc::UnboundedReceiver<Vec<u8>>,
    probe: &str,
    window: Duration,
    quiet: Duration,
    expected: Option<&str>,
) -> bool {
    let deadline = tokio::time::Instant::now() + window;
    let mut raw: Vec<u8> = Vec::new();
    let mut quiet_until: Option<tokio::time::Instant> = None;
    let verdict = loop {
        let wake = quiet_until.map_or(deadline, |q| q.min(deadline));
        tokio::select! {
            chunk = rx.recv() => {
                let Some(chunk) = chunk else { break false };
                raw.extend_from_slice(&chunk);
                if raw.len() > 65_536 {
                    raw.drain(..raw.len() - 32_768);
                }
                quiet_until = None;
                let cleaned = strip_echo_decorations(&raw);
                match judge_echo(&cleaned, probe) {
                    Echo::Mangled => break false,
                    Echo::Intact => {
                        if let Some(expected) = expected {
                            let at = cleaned.rfind(probe).unwrap_or_default() + probe.len();
                            if !unexpected_tail(&cleaned[at..], expected).is_empty() {
                                break false;
                            }
                        }
                        quiet_until = Some(tokio::time::Instant::now() + quiet);
                    }
                    Echo::Absent => {}
                }
            }
            () = tokio::time::sleep_until(wake) => break quiet_until.is_some_and(|q| q <= deadline),
        }
    };
    ready.end_probe();
    verdict
}

/// `waitForOutputQuiescence`: until the output is quiet for `quiet`, at most `cap`.
async fn wait_for_quiet(ready: &Ready, quiet: Duration, cap: Duration) {
    let mut rx = ready.probe();
    let cap = tokio::time::Instant::now() + cap;
    loop {
        let wake = (tokio::time::Instant::now() + quiet).min(cap);
        tokio::select! {
            chunk = rx.recv() => if chunk.is_none() { break },
            () = tokio::time::sleep_until(wake) => break,
        }
    }
    ready.end_probe();
}

/// `queueInitialCommand`: types the command once the shell is ready, at most once per session.
pub fn queue_initial_command(session: &Arc<Session>, command: &str, tmp: PathBuf) {
    if session.exited() || !session.shell.take_command() {
        return;
    }
    let command = command.trim_end_matches(['\r', '\n']).to_owned();
    // host-service sweeps when it loads; this host, before its first staging.
    static SWEPT: std::sync::Once = std::sync::Once::new();
    let dir = tmp.clone();
    SWEPT.call_once(|| {
        tokio::task::spawn_blocking(move || sweep_stale_launch_scripts(&dir));
    });
    let session = session.clone();
    tokio::spawn(async move {
        session.shell.settled().await;
        type_initial_command(&session, &command, &tmp).await;
    });
}

async fn type_initial_command(session: &Arc<Session>, command: &str, tmp: &Path) {
    // Only the map says for sure the session is gone: a dispose never sees an exit.
    let defunct = || !session.live() || session.shell.state() == State::Cancelled;
    if defunct() {
        return;
    }
    let shell = session.shell.shell_name.clone();
    let mut staged: Vec<PathBuf> = Vec::new();
    // Enter never sent: a staged file is never run, so it cannot remove itself.
    let drop_staged = |staged: &[PathBuf]| {
        for path in staged {
            let _ = std::fs::remove_file(path);
        }
    };
    let mut effective = command.to_owned();
    if shell == "fish"
        && let Some(parsed) = parse_heredoc_prompt(command)
    {
        let path = tmp.join(format!(
            "organon-launch-prompt-{}-{}.txt",
            safe_id(&session.terminal_id),
            random_hex()
        ));
        if let Err(error) = write_new(&path, &format!("{}\n", parsed.prompt)) {
            eprintln!(
                "[terminal] failed to stage fish prompt file; aborting agent launch ({}): {error}",
                session.terminal_id
            );
            session.output(FISH_STAGE_FAILED);
            return;
        }
        effective = fish_prompt_command(&parsed, &path.to_string_lossy());
        staged.push(path);
    }
    let mut typed = effective.clone();
    if effective.len() > MAX_TYPED_COMMAND_BYTES
        && let Some((line, path)) = stage_script(tmp, &session.terminal_id, &shell, &effective)
    {
        typed = line;
        staged.push(path);
    }
    let write = |data: &str| session.write(data.as_bytes()).is_ok();
    let state = session.shell.state();
    let grace = state == State::TimedOut && session.shell.lock().used_grace;
    if grace && let Some(probe) = echo_probe(&typed) {
        // A grace timeout typed on evidence alone: startup may still read stdin.
        for attempt in 0..=ECHO_MAX_RETYPES {
            // Listening before the write: the reader runs on another thread and may echo first.
            let rx = session.shell.probe();
            if defunct() || (attempt > 0 && !write("\x15")) || !write(&typed) {
                session.shell.end_probe();
                return drop_staged(&staged);
            }
            if wait_for_echo(
                &session.shell,
                rx,
                &probe,
                GRACE_ECHO_WINDOW,
                GRACE_ECHO_QUIET,
                None,
            )
            .await
            {
                break;
            }
        }
        tokio::time::sleep(ENTER_DELAY).await;
        if defunct() || !write("\r") {
            drop_staged(&staged);
        }
        return;
    }
    if state == State::Unsupported {
        // No marker will come: wait for quiet, type, and check the echo.
        let probe = echo_probe(&typed);
        let expected = probe.as_ref().map(|p| {
            typed.as_bytes()[p.len()..]
                .iter()
                .map(|&b| char::from(b))
                .collect::<String>()
        });
        let retypes = if probe.is_some() { ECHO_MAX_RETYPES } else { 0 };
        for attempt in 0..=retypes {
            wait_for_quiet(&session.shell, UNGATED_QUIESCENT, UNGATED_QUIESCENCE_CAP).await;
            let rx = probe.as_ref().map(|_| session.shell.probe());
            // Ctrl-U after the quiet, or the reader that ate the command eats it too.
            if defunct() || (attempt > 0 && !write("\x15")) || !write(&typed) {
                session.shell.end_probe();
                return drop_staged(&staged);
            }
            let (Some(probe), Some(rx)) = (&probe, rx) else {
                break;
            };
            if wait_for_echo(
                &session.shell,
                rx,
                probe,
                UNGATED_ECHO_WINDOW,
                ENTER_DELAY,
                expected.as_deref(),
            )
            .await
            {
                if defunct() || !write("\r") {
                    drop_staged(&staged);
                }
                return;
            }
        }
        tokio::time::sleep(ENTER_DELAY).await;
        if defunct() || !write("\r") {
            drop_staged(&staged);
        }
        return;
    }
    if !write(&typed) {
        return drop_staged(&staged);
    }
    tokio::time::sleep(ENTER_DELAY).await;
    if defunct() || !write("\r") {
        drop_staged(&staged);
    }
}
