//! What the port scanner reads from the system: the process table (`pidtree`), the listening
//! sockets (`lsof`, port-scanner's `scanner.ts`), the terminal id in a process's environment
//! (`terminal-env.ts`), and the tree kill with its escalation (host-service `ports/tree-kill.ts`).
//!
//! shortcut: macOS only, as Organon is; port-scanner's Linux `/proc` and Windows `netstat`
//! readers are not ported. Add them if the host ever runs elsewhere.

use anyhow::{Context, bail};
use futures_util::future::BoxFuture;
use regex::Regex;
use rustix::io::Errno;
use rustix::process::{Pid, Signal, kill_process};
use std::collections::{HashMap, HashSet};
use std::process::Stdio;
use std::sync::LazyLock;
use std::time::Duration;

/// `EXEC_TIMEOUT_MS`.
const EXEC_TIMEOUT: Duration = Duration::from_secs(5);
const LSOF_MAX_BUFFER: usize = 10 * 1024 * 1024;
const PS_ENV_MAX_BUFFER: usize = 64 * 1024 * 1024;
/// `ps -p` takes a comma list; each call's argv stays short.
const PS_PID_BATCH: usize = 200;
/// `DEFAULT_ESCALATION_TIMEOUT_MS` and `POLL_INTERVAL_MS`.
const ESCALATION: Duration = Duration::from_secs(2);
const KILL_POLL: Duration = Duration::from_millis(50);

/// The keys that carry a process's terminal, first wins: host-service's terminals set
/// `ORGANON_TERMINAL_ID`, the desktop's own ptys `ORGANON_PANE_ID`.
pub const TERMINAL_ID_ENV_KEYS: [&str; 2] = ["ORGANON_TERMINAL_ID", "ORGANON_PANE_ID"];

static WHITESPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid"));
static ADDRESS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\[([^\]]+)\]|([^:]+)):(\d+)$").expect("valid"));
static PID_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(\d+)\s+(.*)$").expect("valid"));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub pid: i32,
    pub ppid: i32,
}

/// `PortInfo`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortInfo {
    pub port: u16,
    pub pid: i32,
    pub address: String,
    pub process_name: String,
}

/// What `killPort` and its kill function report.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct KillResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl KillResult {
    pub fn ok() -> Self {
        Self {
            success: true,
            error: None,
        }
    }
    pub fn failed(error: Option<&str>) -> Self {
        Self {
            success: false,
            error: error.map(str::to_owned),
        }
    }
}

/// The scanner's view of the system, a seam so tests can stand in for it.
pub trait System: Send + Sync + 'static {
    /// One whole process table. An error keeps the scanner's last state.
    fn process_table(&self) -> BoxFuture<'_, anyhow::Result<Vec<Entry>>>;
    /// Listening TCP sockets of these pids; empty when they cannot be read.
    fn listening(&self, pids: Vec<i32>) -> BoxFuture<'_, Vec<PortInfo>>;
    /// The terminal id in each pid's environment, every pid present. An error keeps the
    /// scanner's last state.
    fn terminal_ids(
        &self,
        pids: Vec<i32>,
    ) -> BoxFuture<'_, anyhow::Result<HashMap<i32, Option<String>>>>;
    /// Ends a process tree, escalating to `SIGKILL`.
    fn kill(&self, pid: i32) -> BoxFuture<'_, KillResult>;
}

/// The real system.
pub struct Os;

impl System for Os {
    fn process_table(&self) -> BoxFuture<'_, anyhow::Result<Vec<Entry>>> {
        Box::pin(read_process_table())
    }
    fn listening(&self, pids: Vec<i32>) -> BoxFuture<'_, Vec<PortInfo>> {
        Box::pin(listening_ports(pids))
    }
    fn terminal_ids(
        &self,
        pids: Vec<i32>,
    ) -> BoxFuture<'_, anyhow::Result<HashMap<i32, Option<String>>>> {
        Box::pin(read_terminal_ids(pids))
    }
    fn kill(&self, pid: i32) -> BoxFuture<'_, KillResult> {
        Box::pin(tree_kill(pid))
    }
}

/// Runs a command and its output, and a child dropped with its future is killed.
async fn run(
    file: &str,
    args: &[&str],
    max_buffer: usize,
) -> anyhow::Result<(Option<i32>, String)> {
    let child = tokio::process::Command::new(file)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("spawn {file}"))?;
    let output = tokio::time::timeout(EXEC_TIMEOUT, child.wait_with_output())
        .await
        .with_context(|| format!("{file} timed out"))??;
    if output.stdout.len() > max_buffer {
        bail!("{file} output over its buffer");
    }
    Ok((
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    ))
}

/// `runTolerant`: a plain non-zero exit still gives its output (`lsof` exits 1 when nothing
/// matched, `ps` when a pid is gone); a signal or a timeout does not.
async fn run_tolerant(file: &str, args: &[&str], max_buffer: usize) -> anyhow::Result<String> {
    match run(file, args, max_buffer).await? {
        (Some(_), stdout) => Ok(stdout),
        (None, _) => bail!("{file} was killed by a signal"),
    }
}

/// `readProcessTable` (`pidtree(-1, {advanced: true})`, which runs `ps -A -o ppid,pid`).
pub async fn read_process_table() -> anyhow::Result<Vec<Entry>> {
    match run("ps", &["-A", "-o", "ppid=,pid="], LSOF_MAX_BUFFER).await? {
        (Some(0), stdout) => Ok(parse_process_table(&stdout)),
        _ => bail!("ps could not read the process table"),
    }
}

pub fn parse_process_table(stdout: &str) -> Vec<Entry> {
    stdout
        .lines()
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            let ppid = cols.next()?.parse().ok()?;
            let pid = cols.next()?.parse().ok()?;
            Some(Entry { pid, ppid })
        })
        .collect()
}

/// `buildProcessTrees`: each running root with its descendants, root first.
pub fn build_process_trees(table: &[Entry], roots: &[i32]) -> HashMap<i32, Vec<i32>> {
    let mut trees = HashMap::new();
    if roots.is_empty() {
        return trees;
    }
    let mut children: HashMap<i32, Vec<i32>> = HashMap::new();
    let mut alive = HashSet::new();
    for entry in table {
        alive.insert(entry.pid);
        children.entry(entry.ppid).or_default().push(entry.pid);
    }
    for &root in roots {
        if !alive.contains(&root) {
            continue;
        }
        let (mut pids, mut seen, mut stack) = (Vec::new(), HashSet::new(), vec![root]);
        while let Some(pid) = stack.pop() {
            if !seen.insert(pid) {
                continue;
            }
            pids.push(pid);
            if let Some(kids) = children.get(&pid) {
                stack.extend(kids);
            }
        }
        trees.insert(root, pids);
    }
    trees
}

/// `getListeningPortsLsof`.
pub async fn listening_ports(pids: Vec<i32>) -> Vec<PortInfo> {
    if pids.is_empty() {
        return Vec::new();
    }
    let list = pids
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    // -a ANDs the selectors; without it lsof walks every process on the machine.
    let args = ["-a", "-p", &list, "-iTCP", "-sTCP:LISTEN", "-P", "-n"];
    match run_tolerant("lsof", &args, LSOF_MAX_BUFFER).await {
        Ok(output) => parse_lsof(&output, &pids.into_iter().collect()),
        Err(_) => Vec::new(),
    }
}

/// The rows of `lsof -P -n` output that are these pids' listening TCP sockets.
pub fn parse_lsof(output: &str, pids: &HashSet<i32>) -> Vec<PortInfo> {
    let output = output.trim();
    if output.is_empty() {
        return Vec::new();
    }
    let mut ports = Vec::new();
    for line in output.split('\n').skip(1) {
        if line.trim().is_empty() {
            continue;
        }
        // COMMAND PID USER FD TYPE DEVICE SIZE/OFF NODE NAME (LISTEN)
        let columns: Vec<&str> = WHITESPACE.split(line).collect();
        if columns.len() < 10 {
            continue;
        }
        let Ok(pid) = columns[1].parse::<i32>() else {
            continue;
        };
        // A stray line must never give another process's port to a session.
        if !pids.contains(&pid) {
            continue;
        }
        let Some(found) = ADDRESS.captures(columns[columns.len() - 2]) else {
            continue;
        };
        let Some(port) = found[3]
            .parse::<u32>()
            .ok()
            .filter(|p| (1..=65535).contains(p))
        else {
            continue;
        };
        let address = found.get(1).or(found.get(2)).map_or("*", |m| m.as_str());
        ports.push(PortInfo {
            port: port as u16,
            pid,
            address: if address == "*" { "0.0.0.0" } else { address }.to_owned(),
            process_name: columns[0].to_owned(),
        });
    }
    ports
}

/// `readTerminalIdsFromEnv` on macOS: `ps -E` appends the environment to the command, so the
/// command read on its own is cut off first.
pub async fn read_terminal_ids(pids: Vec<i32>) -> anyhow::Result<HashMap<i32, Option<String>>> {
    let mut values = HashMap::new();
    if pids.is_empty() {
        return Ok(values);
    }
    // The output of a failed read can hold whole environments; it never reaches a log.
    let read = read_terminal_ids_darwin(&pids)
        .await
        .map_err(|_| anyhow::anyhow!("Process environment inspection failed"))?;
    for pid in pids {
        values.insert(pid, read.get(&pid).cloned().flatten());
    }
    Ok(values)
}

async fn read_terminal_ids_darwin(pids: &[i32]) -> anyhow::Result<HashMap<i32, Option<String>>> {
    if pids.len() > PS_PID_BATCH {
        let wanted: HashSet<i32> = pids.iter().copied().collect();
        let commands =
            run_tolerant("ps", &["-ww", "-axo", "pid=,command="], PS_ENV_MAX_BUFFER).await?;
        let output =
            run_tolerant("ps", &["-Eww", "-axo", "pid=,command="], PS_ENV_MAX_BUFFER).await?;
        let mut values = parse_ps_env_output(&output, &commands);
        values.retain(|pid, _| wanted.contains(pid));
        return Ok(values);
    }
    let mut values = HashMap::new();
    for batch in pids.chunks(PS_PID_BATCH) {
        let list = batch
            .iter()
            .map(i32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let commands = run_tolerant(
            "ps",
            &["-ww", "-o", "pid=,command=", "-p", &list],
            PS_ENV_MAX_BUFFER,
        )
        .await?;
        let output = run_tolerant(
            "ps",
            &["-Eww", "-o", "pid=,command=", "-p", &list],
            PS_ENV_MAX_BUFFER,
        )
        .await?;
        values.extend(parse_ps_env_output(&output, &commands));
    }
    Ok(values)
}

/// `parsePsEnvOutput`: the environment after each pid's observed command; a command that
/// changed in between reads as none, so an argument naming a terminal never counts.
pub fn parse_ps_env_output(output: &str, command_output: &str) -> HashMap<i32, Option<String>> {
    let mut commands = HashMap::new();
    for line in command_output.split('\n') {
        if let Some(found) = PID_LINE.captures(line)
            && !found[2].is_empty()
            && let Ok(pid) = found[1].parse::<i32>()
        {
            commands.insert(pid, found[2].to_owned());
        }
    }
    let mut values = HashMap::new();
    for line in output.split('\n') {
        let Some(found) = PID_LINE.captures(line) else {
            continue;
        };
        let Ok(pid) = found[1].parse::<i32>() else {
            continue;
        };
        let rest = &found[2];
        let environment = commands
            .get(&pid)
            .and_then(|command| rest.strip_prefix(command.as_str()))
            .and_then(|tail| tail.strip_prefix(' '))
            .unwrap_or("");
        values.insert(
            pid,
            pick_env_value(WHITESPACE.split(environment), &TERMINAL_ID_ENV_KEYS),
        );
    }
    values
}

/// `pickEnvValue`: the first key in `keys` order with a non-empty value; a key's first
/// non-empty occurrence wins.
pub fn pick_env_value<'a>(
    entries: impl IntoIterator<Item = &'a str>,
    keys: &[&str],
) -> Option<String> {
    let mut found: HashMap<&str, &str> = HashMap::new();
    for entry in entries {
        let Some(eq) = entry.find('=').filter(|eq| *eq > 0) else {
            continue;
        };
        let key = &entry[..eq];
        if !keys.contains(&key) || found.contains_key(key) {
            continue;
        }
        let value = &entry[eq + 1..];
        if !value.is_empty() {
            found.insert(key, value);
        }
    }
    keys.iter()
        .find_map(|key| found.get(key).map(|v| (*v).to_owned()))
}

/// The tree under `pid`, children before their parent, as `tree-kill` signals it.
fn kill_order(table: &[Entry], pid: i32) -> Vec<i32> {
    let mut tree = build_process_trees(table, &[pid])
        .remove(&pid)
        .unwrap_or_else(|| vec![pid]);
    tree.reverse();
    tree
}

/// `tree-kill`: signals the whole tree; a process already gone is no error.
async fn signal_tree(pid: i32, signal: Signal) -> Result<(), Errno> {
    let table = read_process_table().await.unwrap_or_default();
    for target in kill_order(&table, pid) {
        let Some(id) = Pid::from_raw(target).filter(|_| target > 0) else {
            continue;
        };
        match kill_process(id, signal) {
            Ok(()) | Err(Errno::SRCH) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// `treeKillWithEscalation`: `SIGTERM` to the tree, then `SIGKILL` if the process is still
/// there after two seconds.
pub async fn tree_kill(pid: i32) -> KillResult {
    use crate::pty_daemon::process_tree::is_alive;
    if let Err(error) = signal_tree(pid, Signal::TERM).await {
        eprintln!("[treeKillWithEscalation] Failed to SIGTERM pid {pid}: {error}");
    }
    let deadline = tokio::time::Instant::now() + ESCALATION;
    while tokio::time::Instant::now() < deadline {
        if !is_alive(pid) {
            return KillResult::ok();
        }
        tokio::time::sleep(KILL_POLL).await;
    }
    if !is_alive(pid) {
        return KillResult::ok();
    }
    eprintln!(
        "[treeKillWithEscalation] Process {pid} still alive after SIGTERM, escalating to SIGKILL"
    );
    match signal_tree(pid, Signal::KILL).await {
        Ok(()) => KillResult::ok(),
        Err(error) => {
            eprintln!("[treeKillWithEscalation] Failed to SIGKILL pid {pid}: {error}");
            KillResult::failed(Some(&error.to_string()))
        }
    }
}
