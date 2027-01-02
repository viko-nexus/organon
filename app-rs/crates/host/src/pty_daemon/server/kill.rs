//! Closing a session ends its whole process tree (`Pty.ts`'s `TreeKiller` with
//! `process-tree.ts`): the shell, its descendants, their process groups and anything left on its
//! terminal, then SIGKILL rounds for whatever survives, from fresh process tables, because a
//! descendant that ignored the first signal may have forked or lost its parent meanwhile.

use super::spawn::spawn_lock;
use rustix::process::{Pid, Signal, kill_process, kill_process_group};
use std::collections::HashSet;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;

const ESCALATION: Duration = Duration::from_millis(1_000);
/// Verify rounds after the SIGKILL escalation; they stop as soon as nothing is left.
const VERIFY: [u64; 4] = [300, 700, 1_500, 2_500];
const PS_TIMEOUT: Duration = Duration::from_secs(5);
const PS_ARGS: [&str; 2] = ["-axo", "pid=,ppid=,pgid=,tty=,stat="];

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub pid: i32,
    pub ppid: i32,
    pub pgid: i32,
    pub tty: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Group(i32),
    Pid(i32),
}

fn tty(raw: Option<&str>) -> Option<String> {
    raw.filter(|t| !matches!(*t, "??" | "?" | "-"))
        .map(str::to_owned)
}

/// `parseProcessTable`: zombies and junk lines skipped.
pub fn parse(stdout: &str) -> Vec<Row> {
    stdout
        .lines()
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            let (pid, ppid, pgid) = (cols.next()?, cols.next()?, cols.next()?);
            let tty_col = cols.next();
            if cols.next().is_some_and(|stat| stat.starts_with('Z')) {
                return None;
            }
            let (pid, ppid, pgid) = (pid.parse().ok()?, ppid.parse().ok()?, pgid.parse().ok()?);
            (pid > 0 && ppid >= 0 && pgid > 0).then(|| Row {
                pid,
                ppid,
                pgid,
                tty: tty(tty_col),
            })
        })
        .collect()
}

fn ps_command(args: &[&str]) -> std::process::Command {
    let mut command = std::process::Command::new("ps");
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    command
}

/// `readProcessTable`: blocking, as Node's `spawnSync`, so a close signals the tree before the
/// shell can die and orphan it. Empty when ps fails.
pub(super) fn table_now() -> Vec<Row> {
    let spawned = {
        let _spawning = spawn_lock();
        ps_command(&PS_ARGS).spawn()
    };
    let Ok(mut child) = spawned else {
        return Vec::new();
    };
    let stdout = child.stdout.take();
    // Read while ps runs: a table larger than the pipe buffer would block it otherwise.
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        if let Some(mut stdout) = stdout {
            let _ = std::io::Read::read_to_string(&mut stdout, &mut out);
        }
        out
    });
    let deadline = Instant::now() + PS_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Vec::new();
            }
        }
    }
    parse(&reader.join().unwrap_or_default())
}

/// `ps` without blocking the daemon; None when it fails.
async fn ps(args: &[&str]) -> Option<String> {
    let spawned = {
        let _spawning = spawn_lock();
        tokio::process::Command::from(ps_command(args))
            .kill_on_drop(true)
            .spawn()
    };
    let output = tokio::time::timeout(PS_TIMEOUT, spawned.ok()?.wait_with_output())
        .await
        .ok()?
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `collectProcessSignalTargets(root, {includeRoot: false, ttyName, knownPgids})`: the root's
/// descendants, processes on its terminal or in a group it was seen with, and their groups, but
/// never the root itself, its own group, this process or its ancestors and their groups.
/// `root` None: the shell was reaped and its pid may be reused, so no descendant walk.
pub fn targets(
    root: Option<i32>,
    table: &[Row],
    own: i32,
    tty: Option<&str>,
    known: &HashSet<i32>,
) -> Vec<Target> {
    let root = root.filter(|pid| *pid > 0);
    let row = |pid: i32| table.iter().find(|r| r.pid == pid);
    let (mut protected, mut protected_groups) = (HashSet::new(), HashSet::new());
    let mut cursor = own;
    while cursor > 1 && protected.insert(cursor) {
        let Some(r) = row(cursor) else { break };
        if r.pgid > 1 {
            protected_groups.insert(r.pgid);
        }
        cursor = r.ppid;
    }
    let root_group = root.and_then(row).map(|r| r.pgid);
    let mut pids: Vec<i32> = root.into_iter().collect();
    let mut at = 0;
    while at < pids.len() {
        let parent = pids[at];
        for child in table.iter().filter(|r| r.ppid == parent) {
            if !pids.contains(&child.pid) {
                pids.push(child.pid);
            }
        }
        at += 1;
    }
    pids.retain(|pid| !protected.contains(pid));
    for r in table {
        if pids.contains(&r.pid)
            || r.pid == own
            || protected.contains(&r.pid)
            || protected_groups.contains(&r.pgid)
        {
            continue;
        }
        let on_tty = tty.is_some() && r.tty.as_deref() == tty;
        if on_tty || known.contains(&r.pgid) {
            pids.push(r.pid);
        }
    }
    let mut groups = Vec::new();
    for pid in pids.iter().filter(|pid| Some(**pid) != root) {
        let Some(r) = row(*pid) else { continue };
        if r.pgid <= 1 || protected_groups.contains(&r.pgid) || Some(r.pgid) == root_group {
            continue;
        }
        if !groups.contains(&r.pgid) {
            groups.push(r.pgid);
        }
    }
    groups
        .into_iter()
        .map(Target::Group)
        .chain(
            pids.into_iter()
                .filter(|pid| Some(*pid) != root)
                .map(Target::Pid),
        )
        .collect()
}

fn pid(raw: i32) -> Option<Pid> {
    Pid::from_raw(raw).filter(|_| raw > 0)
}

#[derive(Default)]
struct Identity {
    tty: Option<String>,
    known: HashSet<i32>,
    chain: bool,
}

/// One session's killer. It outlives the session: the rounds go on after the shell's exit.
#[derive(Clone)]
pub struct TreeKiller {
    root: i32,
    /// False once the shell is reaped, so its pid is never signalled again.
    pub alive: Arc<AtomicBool>,
    identity: Arc<Mutex<Identity>>,
}

impl TreeKiller {
    /// Learns the shell's group and terminal now and once more after its setsid surely ran:
    /// once the shell is gone nothing else can tell them.
    pub fn new(root: i32) -> Self {
        let killer = Self {
            root,
            alive: Arc::new(AtomicBool::new(true)),
            identity: Arc::default(),
        };
        let capture = killer.clone();
        tokio::spawn(async move {
            capture.capture().await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            if capture.alive.load(Ordering::Relaxed) {
                capture.capture().await;
            }
        });
        killer
    }

    fn identity(&self) -> std::sync::MutexGuard<'_, Identity> {
        self.identity.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn capture(&self) {
        let root = self.root.to_string();
        let Some(out) = ps(&["-o", "pgid=,tty=", "-p", &root]).await else {
            return;
        };
        let mut cols = out.split_whitespace();
        let group = cols
            .next()
            .and_then(|g| g.parse::<i32>().ok())
            .filter(|g| *g > 0);
        let tty = tty(cols.next());
        let mut identity = self.identity();
        if tty.is_some() {
            identity.tty = tty;
        }
        if let Some(group) = group {
            identity.known.insert(group);
        }
    }

    fn live_root(&self) -> Option<i32> {
        self.alive.load(Ordering::Relaxed).then_some(self.root)
    }

    fn signal_root(&self, signal: Signal) {
        if self.alive.load(Ordering::Relaxed)
            && let Some(p) = pid(self.root)
        {
            let _ = kill_process(p, signal);
        }
    }

    /// One pass over `table`. True when processes other than the shell were still found.
    fn volley(&self, signal: Signal, table: &[Row]) -> bool {
        let own = i32::try_from(std::process::id()).unwrap_or(0);
        let hit = {
            let mut identity = self.identity();
            let root = self.live_root();
            let root_row = root.and_then(|pid| table.iter().find(|r| r.pid == pid));
            if let Some(r) = root_row {
                if r.tty.is_some() {
                    identity.tty.clone_from(&r.tty);
                }
                identity.known.insert(r.pgid);
            }
            // The terminal is recycled once the shell is gone; it then names someone else.
            let tty = root_row.and(identity.tty.as_deref());
            let hit = targets(root, table, own, tty, &identity.known);
            for target in &hit {
                if let Target::Group(group) = target {
                    identity.known.insert(*group);
                }
            }
            hit
        };
        for target in &hit {
            let sent = match *target {
                Target::Group(id) => pid(id).map(|p| kill_process_group(p, signal)),
                Target::Pid(id) => pid(id).map(|p| kill_process(p, signal)),
            };
            if let Some(Err(error)) = sent
                && error != rustix::io::Errno::SRCH
            {
                eprintln!("[pty-daemon] failed to signal {target:?}: {error}");
            }
        }
        hit.iter().any(|t| matches!(t, Target::Pid(_)))
    }

    /// `signal` None: a name the daemon does not know, so only the escalation acts. Returns the
    /// escalation's task when this call started one.
    pub fn kill(&self, signal: Option<Signal>) -> Option<JoinHandle<()>> {
        let table = signal.map(|_| table_now()).unwrap_or_default();
        self.kill_in(signal, &table)
    }

    /// `kill` with a process table taken once for many sessions, as at shutdown.
    pub fn kill_in(&self, signal: Option<Signal>, table: &[Row]) -> Option<JoinHandle<()>> {
        if let Some(signal) = signal {
            self.volley(signal, table);
            self.signal_root(signal);
        }
        if signal == Some(Signal::KILL) {
            return None;
        }
        {
            let mut identity = self.identity();
            if identity.chain {
                return None;
            }
            identity.chain = true;
        }
        let killer = self.clone();
        Some(tokio::spawn(async move {
            killer.escalate().await;
            killer.identity().chain = false;
        }))
    }

    async fn escalate(&self) {
        tokio::time::sleep(ESCALATION).await;
        for round in 0.. {
            let table = ps(&PS_ARGS).await.map(|out| parse(&out));
            let root_alive = self.alive.load(Ordering::Relaxed);
            if let Some(table) = &table
                && !self.volley(Signal::KILL, table)
                && !root_alive
            {
                return;
            }
            // No table: the state is unknown, so the round is spent rather than ended.
            if root_alive {
                self.signal_root(Signal::KILL);
            }
            let Some(next) = VERIFY.get(round) else { break };
            tokio::time::sleep(Duration::from_millis(*next)).await;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        let Some(table) = ps(&PS_ARGS).await.map(|out| parse(&out)) else {
            eprintln!(
                "[pty-daemon] kill escalation for pid {}: final ps failed, survivor state unknown",
                self.root
            );
            return;
        };
        let own = i32::try_from(std::process::id()).unwrap_or(0);
        let left: Vec<i32> = {
            let identity = self.identity();
            let root = self.live_root();
            let tty = root
                .is_some_and(|pid| table.iter().any(|r| r.pid == pid))
                .then_some(identity.tty.as_deref())
                .flatten();
            targets(root, &table, own, tty, &identity.known)
                .into_iter()
                .filter_map(|t| match t {
                    Target::Pid(pid) => Some(pid),
                    Target::Group(_) => None,
                })
                .collect()
        };
        let root_alive = self.alive.load(Ordering::Relaxed);
        if !left.is_empty() || root_alive {
            eprintln!(
                "[pty-daemon] kill escalation for pid {} left survivors: root={root_alive} pids={left:?}",
                self.root
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(pid: i32, ppid: i32, pgid: i32, tty: Option<&str>) -> Row {
        Row {
            pid,
            ppid,
            pgid,
            tty: tty.map(str::to_owned),
        }
    }

    #[test]
    fn ps_rows_keep_the_terminal_and_skip_zombies() {
        let table =
            parse("  10     1    10 ??       Ss\n 11 10 10 ttys001 S+\n 12 10 12 ?? Z\nbad\n");
        assert_eq!(
            table,
            vec![r(10, 1, 10, None), r(11, 10, 10, Some("ttys001"))]
        );
    }

    #[test]
    fn targets_reach_detached_groups_and_terminal_stragglers_but_not_us() {
        // 100 is the daemon under 50. The shell 200 leads group 200 on ttys009; 201 is a job in
        // its own group, 300 an orphan on the same terminal, 400 an orphan of a group seen before.
        let table = [
            r(50, 1, 50, None),
            r(100, 50, 50, None),
            r(200, 100, 200, Some("ttys009")),
            r(201, 200, 201, Some("ttys009")),
            r(210, 200, 200, Some("ttys009")),
            r(300, 1, 300, Some("ttys009")),
            r(400, 1, 400, None),
            r(500, 1, 500, Some("ttys010")),
        ];
        let known = HashSet::from([400]);
        assert_eq!(
            targets(Some(200), &table, 100, Some("ttys009"), &known),
            vec![
                Target::Group(201),
                Target::Group(300),
                Target::Group(400),
                Target::Pid(201),
                Target::Pid(210),
                Target::Pid(300),
                Target::Pid(400),
            ]
        );
        // The daemon's own group is never a target, even if a straggler shares it.
        let mine = [r(100, 50, 50, None), r(600, 1, 50, Some("ttys009"))];
        assert_eq!(
            targets(Some(200), &mine, 100, Some("ttys009"), &HashSet::new()),
            vec![]
        );
        // A reaped shell's pid now belongs to 200's new owner: its children are left alone, the
        // groups seen before are still reached.
        let reused = [
            r(100, 50, 50, None),
            r(200, 1, 200, None),
            r(201, 200, 201, None),
            r(400, 1, 400, None),
        ];
        assert_eq!(
            targets(None, &reused, 100, None, &HashSet::from([400])),
            vec![Target::Group(400), Target::Pid(400)]
        );
    }
}
