//! `organon-next-host stop-daemons` (phase 33-6, from the desktop's `stop-pty-daemons.ts`): on
//! Quit Completely, every pty daemon under the app home and the terminals it owns are killed. It
//! first waits for the hosts the desktop just stopped, as a live host respawns a daemon that dies.
//! A daemon whose host still runs belongs to another app instance and is left alone. An update
//! install never calls it, so the shells survive the update.

use super::probe::hello_with_retry;
use super::process_tree::{is_alive, read_table, signal, targets, wait_for_exit};
use organon_host_client::manifest as host_manifest;
use organon_host_client::pty_daemon::manifest;
use rustix::process::Signal;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
pub struct Timeouts {
    /// The desktop SIGKILLs a host 5 s after SIGTERM.
    pub host_exit: Duration,
    /// The daemon drains its PTY kills for up to 2 s before it exits.
    pub daemon_exit: Duration,
    /// A busy daemon can take seconds to answer.
    pub probe: Duration,
    pub probe_attempt: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            host_exit: Duration::from_secs(6),
            daemon_exit: Duration::from_secs(3),
            probe: Duration::from_secs(3),
            probe_attempt: Duration::from_secs(1),
        }
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Stopped {
    pub stopped: Vec<i32>,
    pub failed: Vec<String>,
}

async fn wait_all(pids: &[i32], timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while pids.iter().any(|pid| is_alive(*pid)) && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn signal_tree(root: i32, sig: Signal) {
    let own = i32::try_from(std::process::id()).unwrap_or(0);
    signal(&targets(root, &read_table(), own), sig);
}

/// One organization's daemon: `Ok(None)` when there is nothing of ours to stop.
async fn stop_one(dir: &Path, timeouts: Timeouts) -> Result<Option<i32>, String> {
    let Some(found) = manifest::read(dir) else {
        return Ok(None);
    };
    let host_running =
        host_manifest::read(dir).is_some_and(|m| host_manifest::is_process_alive(m.pid));
    if host_running {
        return Ok(None);
    }
    // The manifest pid can be recycled; only the socket proves which process is the daemon.
    let socket = PathBuf::from(&found.socket_path);
    let probe = hello_with_retry(&socket, timeouts.probe, Some(timeouts.probe_attempt), true).await;
    let Some(pid) = probe.and_then(|p| p.pid).filter(|pid| *pid > 0) else {
        return Ok(None);
    };
    let tree = tokio::task::spawn_blocking(move || signal_tree(pid, Signal::TERM));
    let _ = tree.await;
    if !wait_for_exit(pid, timeouts.daemon_exit).await {
        let _ = tokio::task::spawn_blocking(move || signal_tree(pid, Signal::KILL)).await;
        if !wait_for_exit(pid, timeouts.daemon_exit).await {
            return Err(format!(
                "pty-daemon pid={pid} for {} survived SIGKILL",
                found.organization_id
            ));
        }
    }
    // A daemon started meanwhile owns the manifest and the same socket path now.
    if manifest::read(dir)
        .is_some_and(|now| now.pid == found.pid && now.started_at == found.started_at)
    {
        manifest::remove(dir);
        // A fresh daemon unlinks a stale socket on bind anyway.
        let _ = std::fs::remove_file(&socket);
    }
    Ok(Some(pid))
}

/// Every daemon under `<home>/host/*`, after the `stopped_hosts` exit.
pub async fn stop_all(home: &Path, stopped_hosts: &[i32], timeouts: Timeouts) -> Stopped {
    wait_all(stopped_hosts, timeouts.host_exit).await;
    let dirs: Vec<PathBuf> = std::fs::read_dir(home.join("host"))
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default();
    let results =
        futures_util::future::join_all(dirs.iter().map(|dir| stop_one(dir, timeouts))).await;
    let mut out = Stopped::default();
    for result in results {
        match result {
            Ok(Some(pid)) => out.stopped.push(pid),
            Ok(None) => {}
            Err(error) => out.failed.push(error),
        }
    }
    out
}

/// `--home=PATH [--wait-pid=N]...`.
pub fn parse_args(args: &[String]) -> Result<(PathBuf, Vec<i32>), String> {
    let mut home = None;
    let mut pids = Vec::new();
    for arg in args {
        if let Some(value) = arg.strip_prefix("--home=") {
            home = Some(PathBuf::from(value));
        } else if let Some(value) = arg.strip_prefix("--wait-pid=") {
            pids.push(value.parse().map_err(|_| format!("bad pid {value:?}"))?);
        } else {
            return Err(format!("unknown argument {arg:?}"));
        }
    }
    let home = home
        .filter(|h| h.is_absolute())
        .ok_or("stop-daemons needs --home=<absolute app home>")?;
    Ok((home, pids))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pty_daemon::client::DaemonClient;
    use serde_json::json;

    fn fast() -> Timeouts {
        Timeouts {
            host_exit: Duration::from_secs(5),
            daemon_exit: Duration::from_secs(3),
            probe: Duration::from_secs(2),
            probe_attempt: Duration::from_millis(500),
        }
    }

    /// A real daemon with its manifest under `home`, and a shell session in it.
    async fn daemon(
        home: &Path,
        tmp: &Path,
        organization: &str,
    ) -> (std::process::Child, PathBuf, i64) {
        let socket = tmp.join(format!("{organization}.sock"));
        let child = std::process::Command::new(crate::pty_daemon::tests::host_binary())
            .arg("pty-daemon")
            .arg(format!("--socket={}", socket.display()))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        for _ in 0..200 {
            if crate::pty_daemon::probe::is_connectable(&socket, Duration::from_millis(100)).await {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        manifest::write(
            &home.join("host").join(organization),
            &manifest::Manifest {
                pid: i64::from(child.id()),
                socket_path: socket.display().to_string(),
                protocol_versions: vec![2.into()],
                started_at: 1,
                organization_id: organization.into(),
                handoff_in_progress: None,
                handoff_snapshot_path: None,
                handoff_successor_pid: None,
            },
        )
        .unwrap();
        let client = DaemonClient::connect(&socket).await.unwrap();
        let shell = client
            .open(
                "s1",
                json!({"shell":"/bin/sh","argv":["-c","sleep 30"],"cwd":"/tmp","cols":80,"rows":24,"env":{"PATH":"/usr/bin:/bin"}}),
            )
            .await
            .unwrap();
        client.dispose().await;
        (child, socket, shell)
    }

    #[tokio::test]
    async fn stop_daemons_waits_for_the_host_then_kills_the_daemon_and_its_shells() {
        let home = tempfile::tempdir().unwrap();
        let tmp = tempfile::Builder::new()
            .prefix("s")
            .tempdir_in("/tmp")
            .unwrap();
        let (mut child, socket, shell) = daemon(home.path(), tmp.path(), "org-a").await;
        let daemon_pid = i32::try_from(child.id()).unwrap();
        // Reaped as it exits: a zombie child still answers `kill(pid, 0)`.
        let daemon_reaper = std::thread::spawn(move || child.wait());
        // A stopped host that takes a moment to exit.
        let mut host = std::process::Command::new("/bin/sleep")
            .arg("0.5")
            .spawn()
            .unwrap();
        let host_pid = i32::try_from(host.id()).unwrap();
        let reaper = std::thread::spawn(move || host.wait());
        let started = Instant::now();
        let result = stop_all(home.path(), &[host_pid], fast()).await;
        assert!(started.elapsed() >= Duration::from_millis(400), "it waited");
        assert_eq!(
            result,
            Stopped {
                stopped: vec![daemon_pid],
                failed: vec![]
            }
        );
        let _ = reaper.join();
        let _ = daemon_reaper.join();
        assert!(wait_for_exit(i32::try_from(shell).unwrap(), Duration::from_secs(3)).await);
        assert!(manifest::read(&home.path().join("host/org-a")).is_none());
        assert!(!socket.exists());
    }

    #[tokio::test]
    async fn stop_daemons_spares_a_daemon_whose_host_runs_and_skips_a_dead_socket() {
        let home = tempfile::tempdir().unwrap();
        let tmp = tempfile::Builder::new()
            .prefix("s")
            .tempdir_in("/tmp")
            .unwrap();
        let (mut child, _socket, shell) = daemon(home.path(), tmp.path(), "org-b").await;
        // Another app instance: its host's manifest names a live pid (this test).
        let dir = home.path().join("host/org-b");
        std::fs::write(
            dir.join("manifest.json"),
            json!({"pid":std::process::id(),"endpoint":"http://127.0.0.1:1","authToken":"x",
                "startedAt":1,"organizationId":"org-b"})
            .to_string(),
        )
        .unwrap();
        // A manifest whose socket has no listener.
        manifest::write(
            &home.path().join("host/org-c"),
            &manifest::Manifest {
                pid: 1,
                socket_path: tmp.path().join("none.sock").display().to_string(),
                protocol_versions: vec![],
                started_at: 1,
                organization_id: "org-c".into(),
                handoff_in_progress: None,
                handoff_snapshot_path: None,
                handoff_successor_pid: None,
            },
        )
        .unwrap();
        let result = stop_all(home.path(), &[], fast()).await;
        assert_eq!(result, Stopped::default());
        assert!(child.try_wait().unwrap().is_none(), "the daemon runs");
        assert!(is_alive(i32::try_from(shell).unwrap()));
        assert!(manifest::read(&dir).is_some());
        signal_tree(i32::try_from(child.id()).unwrap(), Signal::KILL);
        let _ = child.wait();
    }

    #[test]
    fn stop_daemons_arguments() {
        let args = |a: &[&str]| parse_args(&a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        assert_eq!(
            args(&["--home=/h", "--wait-pid=4", "--wait-pid=5"]),
            Ok((PathBuf::from("/h"), vec![4, 5]))
        );
        assert!(args(&[]).is_err());
        assert!(args(&["--home=relative"]).is_err());
        assert!(args(&["--home=/h", "--wait-pid=x"]).is_err());
        assert!(args(&["--home=/h", "--other"]).is_err());
    }
}
