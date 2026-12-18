//! Ending a daemon with everything it started (`pty-daemon/src/process-tree.ts`): its process
//! tree and their groups, never this host's own ancestors or group.

use rustix::io::Errno;
use rustix::process::{Pid, Signal, kill_process, kill_process_group, test_kill_process};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// `DAEMON_TERMINATE_TIMEOUT_MS`.
const TERMINATE: Duration = Duration::from_millis(1_000);
const PS_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Process {
    pub pid: i32,
    pub ppid: i32,
    pub pgid: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Group(i32),
    Pid(i32),
}

fn pid(raw: i32) -> Option<Pid> {
    Pid::from_raw(raw).filter(|_| raw > 0)
}

/// Alive, or alive and someone else's (`EPERM`).
pub fn is_alive(raw: i32) -> bool {
    pid(raw).is_some_and(|p| matches!(test_kill_process(p), Ok(()) | Err(Errno::PERM)))
}

/// `ps -axo pid=,ppid=,pgid=,tty=,stat=` without zombies. Empty when ps fails.
pub fn read_table() -> Vec<Process> {
    let mut child = match std::process::Command::new("ps")
        .args(["-axo", "pid=,ppid=,pgid=,tty=,stat="])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return Vec::new(),
    };
    // Read while ps runs: a table larger than the pipe buffer would block it otherwise.
    let stdout = child.stdout.take();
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
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Vec::new();
            }
        }
    }
    parse_table(&reader.join().unwrap_or_default())
}

pub fn parse_table(stdout: &str) -> Vec<Process> {
    stdout
        .lines()
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            let (pid, ppid, pgid) = (cols.next()?, cols.next()?, cols.next()?);
            let _tty = cols.next();
            if cols.next().is_some_and(|stat| stat.starts_with('Z')) {
                return None;
            }
            let (pid, ppid, pgid) = (pid.parse().ok()?, ppid.parse().ok()?, pgid.parse().ok()?);
            (pid > 0 && ppid >= 0 && pgid > 0).then_some(Process { pid, ppid, pgid })
        })
        .collect()
}

/// `collectProcessSignalTargets` with its defaults: the root, its descendants and their groups,
/// minus this process and its ancestors and their groups.
pub fn targets(root: i32, table: &[Process], own: i32) -> Vec<Target> {
    if root <= 0 {
        return Vec::new();
    }
    let by_pid: HashMap<i32, Process> = table.iter().map(|p| (p.pid, *p)).collect();
    let (mut protected, mut protected_groups) = (HashSet::new(), HashSet::new());
    let mut cursor = Some(own);
    while let Some(at) = cursor.filter(|at| *at > 1 && !protected.contains(at)) {
        protected.insert(at);
        let Some(row) = by_pid.get(&at) else { break };
        if row.pgid > 1 {
            protected_groups.insert(row.pgid);
        }
        cursor = Some(row.ppid);
    }
    let mut children: HashMap<i32, Vec<i32>> = HashMap::new();
    for row in table {
        children.entry(row.ppid).or_default().push(row.pid);
    }
    let mut tree = vec![root];
    let mut seen = HashSet::from([root]);
    let mut at = 0;
    while at < tree.len() {
        for child in children.get(&tree[at]).into_iter().flatten() {
            if seen.insert(*child) {
                tree.push(*child);
            }
        }
        at += 1;
    }
    tree.retain(|pid| !protected.contains(pid));
    let mut groups = Vec::new();
    for pid in &tree {
        let Some(row) = by_pid.get(pid) else { continue };
        if row.pgid > 1 && !protected_groups.contains(&row.pgid) && !groups.contains(&row.pgid) {
            groups.push(row.pgid);
        }
    }
    groups
        .into_iter()
        .map(Target::Group)
        .chain(tree.into_iter().map(Target::Pid))
        .collect()
}

pub fn signal(targets: &[Target], signal: Signal) {
    for target in targets {
        let _ = match *target {
            Target::Group(id) => pid(id).map(|p| kill_process_group(p, signal)),
            Target::Pid(id) => pid(id).map(|p| kill_process(p, signal)),
        };
    }
}

/// Only the one pid, as `terminatePidOnly`.
pub fn signal_pid(raw: i32, sig: Signal) {
    if let Some(p) = pid(raw) {
        let _ = kill_process(p, sig);
    }
}

/// True when the pid was seen gone before the deadline.
pub async fn wait_for_exit(raw: i32, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match pid(raw).map(test_kill_process) {
            None | Some(Err(Errno::SRCH)) => return true,
            _ => tokio::time::sleep(Duration::from_millis(25)).await,
        }
    }
    false
}

/// `terminateProcessTreeAndGroups`: the signal, then KILL if it is still there after a second.
pub async fn terminate_tree(root: i32, first: Signal) {
    if root <= 0 {
        return;
    }
    let own = i32::try_from(std::process::id()).unwrap_or(0);
    let read = move || async move {
        let table = tokio::task::spawn_blocking(read_table)
            .await
            .unwrap_or_default();
        targets(root, &table, own)
    };
    let mut hit = read().await;
    signal(&hit, first);
    if wait_for_exit(root, TERMINATE).await {
        return;
    }
    // The first pass's targets too: children of a root that died are no longer under it.
    hit.extend(read().await);
    signal(&hit, Signal::KILL);
    wait_for_exit(root, TERMINATE).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: i32, ppid: i32, pgid: i32) -> Process {
        Process { pid, ppid, pgid }
    }

    #[test]
    fn ps_output_skips_zombies_and_junk() {
        let table = parse_table(
            "  10     1    10 ??       Ss\n 11 10 10 ttys001 S+\n 12 10 12 ?? Z\nbad line\n",
        );
        assert_eq!(table, vec![p(10, 1, 10), p(11, 10, 10)]);
    }

    #[test]
    fn the_tree_and_its_groups_without_our_own_line() {
        // 100 is us, started by 50 in group 50. The daemon 200 shares our group by mistake.
        let table = [
            p(50, 1, 50),
            p(100, 50, 50),
            p(200, 100, 50),
            p(201, 200, 201),
            p(202, 201, 202),
            p(300, 1, 300),
        ];
        assert_eq!(
            targets(200, &table, 100),
            vec![
                Target::Group(201),
                Target::Group(202),
                Target::Pid(200),
                Target::Pid(201),
                Target::Pid(202)
            ]
        );
        assert_eq!(targets(0, &table, 100), vec![]);
        assert_eq!(
            targets(100, &table, 100),
            vec![
                Target::Group(201),
                Target::Group(202),
                Target::Pid(200),
                Target::Pid(201),
                Target::Pid(202)
            ]
        );
    }
}
