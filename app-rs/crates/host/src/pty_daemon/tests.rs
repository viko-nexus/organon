//! A fake daemon for the client, the probes and adoption, and (ignored, needs Node) the real
//! daemon from `app/packages/pty-daemon` on sockets in a temporary folder, never the owner's.

use super::client::{DaemonClient, Event, Unavailable};
use super::framing::{Decoder, encode};
use super::manifest::{Manifest, Namespace};
use super::probe::{self, Attempt};
use super::supervisor::{Options, Supervisor};
use super::{expected_version, is_update_pending};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

#[derive(Clone)]
struct Fake {
    version: &'static str,
    pid: Option<i32>,
    /// Never answers.
    silent: bool,
    /// Answers the hello with an error.
    refuse: bool,
    modes: bool,
    trustd: bool,
    /// Refuses a handoff with this reason, after a pause.
    refuse_upgrade: Option<&'static str>,
    /// Acknowledges a handoff to this pid and ends its own `pid`, yet keeps answering.
    upgrade_to: Option<i32>,
    seen: Arc<Mutex<Vec<Value>>>,
}

impl Default for Fake {
    fn default() -> Self {
        Self {
            version: "9.9.9",
            pid: None,
            silent: false,
            refuse: false,
            modes: true,
            trustd: true,
            refuse_upgrade: None,
            upgrade_to: None,
            seen: Arc::default(),
        }
    }
}

impl Fake {
    fn listen(self, socket: &Path) -> tokio::task::JoinHandle<()> {
        let listener = UnixListener::bind(socket).unwrap();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(self.clone().serve(stream));
            }
        })
    }

    async fn serve(self, mut stream: UnixStream) {
        let mut decoder = Decoder::default();
        let mut chunk = vec![0; 4096];
        loop {
            let Ok(read) = stream.read(&mut chunk).await else {
                return;
            };
            if read == 0 {
                return;
            }
            decoder.push(&chunk[..read]);
            for frame in decoder.drain().unwrap() {
                let m = frame.message;
                self.seen.lock().unwrap().push(m.clone());
                if self.silent {
                    continue;
                }
                let id = m["id"].clone();
                let reply = |message: Value, payload: &[u8]| encode(&message, payload);
                let out = match m["type"].as_str().unwrap_or_default() {
                    "hello" if self.refuse => {
                        reply(json!({"type":"error","message":"EVERSION"}), &[])
                    }
                    "hello" => reply(
                        json!({"type":"hello-ack","protocol":2,"daemonVersion":self.version,
                            "daemonPid":self.pid,"trustdHealthy":self.trustd,"supportsModeSnapshots":self.modes}),
                        &[],
                    ),
                    "list" => reply(
                        json!({"type":"list-reply","sessions":[{"id":"t1","pid":7,"cols":80,"rows":24,"alive":true}]}),
                        &[],
                    ),
                    "open" if id == "taken" => reply(
                        json!({"type":"error","id":id,"message":"session already exists"}),
                        &[],
                    ),
                    "open" => reply(json!({"type":"open-ok","id":id,"pid":4242}), &[]),
                    "close" => reply(json!({"type":"closed","id":id}), &[]),
                    "input" => reply(
                        json!({"type":"output","id":id}),
                        &frame.payload.unwrap_or_default(),
                    ),
                    "subscribe" => {
                        let mut out = Vec::new();
                        if m["replay"] == true {
                            out.extend(reply(json!({"type":"output","id":id}), b"before"));
                        }
                        if m["modeSnapshot"] == true {
                            out.extend(reply(json!({"type":"replay-complete","id":id,"modes":{"bracketedPaste":true}}), &[]));
                        }
                        out
                    }
                    "prepare-upgrade" if self.upgrade_to.is_some() => {
                        let own = rustix::process::Pid::from_raw(self.pid.unwrap()).unwrap();
                        let _ = rustix::process::kill_process(own, rustix::process::Signal::KILL);
                        reply(
                            json!({"type":"upgrade-prepared","result":{"ok":true,"successorPid":self.upgrade_to}}),
                            &[],
                        )
                    }
                    "prepare-upgrade" => {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        let reason = self.refuse_upgrade.unwrap_or("no");
                        reply(
                            json!({"type":"upgrade-prepared","result":{"ok":false,"reason":reason}}),
                            &[],
                        )
                    }
                    _ => Vec::new(),
                };
                if stream.write_all(&out).await.is_err() {
                    return;
                }
            }
        }
    }
}

fn socket_in(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("d.sock")
}

async fn next(events: &mut tokio::sync::mpsc::UnboundedReceiver<Event>) -> Event {
    tokio::time::timeout(Duration::from_secs(2), events.recv())
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn the_client_opens_streams_and_closes() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let seen = fake.seen.clone();
    fake.listen(&socket_in(&dir));
    let client = DaemonClient::connect(&socket_in(&dir)).await.unwrap();
    assert_eq!(
        (
            client.version.as_str(),
            client.protocol,
            client.mode_snapshots
        ),
        ("9.9.9", 2, true)
    );
    assert_eq!(
        client
            .open(
                "t1",
                json!({"shell":"/bin/sh","argv":[],"cols":80,"rows":24})
            )
            .await
            .unwrap(),
        4242
    );
    let mut first = client.subscribe("t1", true, true).unwrap();
    assert_eq!(
        next(&mut first.events).await,
        Event::Output(b"before".to_vec())
    );
    assert_eq!(
        next(&mut first.events).await,
        Event::ReplayComplete(json!({"bracketedPaste":true}))
    );
    client.wait_for_replay("t1").await.unwrap();
    // A later subscriber joins the live stream only.
    let mut second = client.subscribe("t1", true, false).unwrap();
    client.input("t1", b"\x03hi").unwrap();
    assert_eq!(
        next(&mut first.events).await,
        Event::Output(b"\x03hi".to_vec())
    );
    assert_eq!(
        next(&mut second.events).await,
        Event::Output(b"\x03hi".to_vec())
    );
    let error = client.open("taken", json!({})).await.unwrap_err();
    assert!(!error.is::<Unavailable>() && error.to_string().contains("session already exists"));
    assert_eq!(client.list().await.unwrap()[0].id, "t1");
    client.close("t1", "SIGHUP").await.unwrap();
    drop(first);
    drop(second);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let kinds: Vec<String> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|m| m["type"].as_str().unwrap().to_owned())
        .collect();
    // One wire subscription for two subscribers, and one unsubscribe when the last one goes.
    assert_eq!(kinds.iter().filter(|k| *k == "subscribe").count(), 1);
    assert_eq!(kinds.iter().filter(|k| *k == "unsubscribe").count(), 1);
    client.dispose().await;
    assert!(!client.is_connected());
    assert!(client.input("t1", b"x").unwrap_err().is::<Unavailable>());
}

#[tokio::test]
async fn a_lost_daemon_fails_requests_as_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        DaemonClient::connect(&socket_in(&dir))
            .await
            .err()
            .unwrap()
            .is::<Unavailable>()
    );
    Fake {
        refuse: true,
        ..Fake::default()
    }
    .listen(&socket_in(&dir));
    let refused = DaemonClient::connect(&socket_in(&dir)).await.err().unwrap();
    assert!(!refused.is::<Unavailable>() && refused.to_string().contains("EVERSION"));

    let dir = tempfile::tempdir().unwrap();
    let listener = UnixListener::bind(socket_in(&dir)).unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let fake = Fake::default();
        // Answers the hello, then hangs up when asked to open.
        let (mut read, mut write) = stream.into_split();
        let mut decoder = Decoder::default();
        let mut chunk = vec![0; 4096];
        loop {
            let read = read.read(&mut chunk).await.unwrap();
            decoder.push(&chunk[..read]);
            for frame in decoder.drain().unwrap() {
                match frame.message["type"].as_str() {
                    Some("hello") => write
                        .write_all(&encode(
                            &json!({"type":"hello-ack","protocol":2,"daemonVersion":fake.version}),
                            &[],
                        ))
                        .await
                        .unwrap(),
                    _ => return,
                }
            }
        }
    });
    let client = DaemonClient::connect(&socket_in(&dir)).await.unwrap();
    let mut sub = client.subscribe("t1", false, false).unwrap();
    let error = client.open("t2", json!({})).await.unwrap_err();
    assert!(error.is::<Unavailable>(), "{error}");
    server.await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), client.disconnected())
        .await
        .unwrap();
    assert!(sub.events.recv().await.is_none());
}

#[tokio::test]
async fn probes_read_the_hello_and_tell_no_listener_from_silence() {
    let dir = tempfile::tempdir().unwrap();
    let mut attempt = Attempt::default();
    assert_eq!(
        probe::hello(&socket_in(&dir), Duration::from_millis(300), &mut attempt).await,
        None
    );
    assert!(attempt.no_listener && !attempt.connected);
    let started = Instant::now();
    assert_eq!(
        probe::hello_with_retry(&socket_in(&dir), Duration::from_secs(3), None, true).await,
        None
    );
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "a refusal ends the retries"
    );

    Fake {
        silent: true,
        ..Fake::default()
    }
    .listen(&socket_in(&dir));
    let mut attempt = Attempt::default();
    assert_eq!(
        probe::hello(&socket_in(&dir), Duration::from_millis(200), &mut attempt).await,
        None
    );
    assert!(attempt.connected && !attempt.no_listener);
    assert!(probe::is_connectable(&socket_in(&dir), Duration::from_millis(200)).await);

    let dir = tempfile::tempdir().unwrap();
    Fake {
        pid: Some(31),
        ..Fake::default()
    }
    .listen(&socket_in(&dir));
    let found = probe::hello(
        &socket_in(&dir),
        Duration::from_secs(1),
        &mut Attempt::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        (found.version.as_str(), found.pid, found.trustd_healthy),
        ("9.9.9", Some(31), Some(true))
    );
    let sessions = probe::list_sessions(&socket_in(&dir), Duration::from_secs(1))
        .await
        .unwrap();
    assert_eq!((sessions[0].id.as_str(), sessions[0].alive), ("t1", true));
}

#[test]
fn only_an_older_or_unreadable_version_is_pending() {
    assert_eq!(expected_version(), "0.4.0");
    assert!(!is_update_pending(None));
    assert!(!is_update_pending(Some("0.4.0")));
    assert!(!is_update_pending(Some("v0.5.0")));
    assert!(!is_update_pending(Some("0.4.0+build")));
    // The last Node daemon, so an installed one is replaced once its terminals are gone.
    assert!(is_update_pending(Some("0.3.6")));
    assert!(is_update_pending(Some("0.4.1-beta.1")));
    assert!(is_update_pending(Some("unknown")));
    assert!(is_update_pending(Some("01.4.0")));
}

/// A process to stand in for a daemon's pid: never this test's own, so nothing here can signal it.
fn stand_in() -> std::process::Child {
    std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap()
}

fn options(home: &Path, tmp: &Path, script: PathBuf) -> Options {
    Options {
        namespace: Namespace::new(
            "org-test",
            Some(home.to_str().unwrap()),
            "/nonexistent",
            None,
            tmp,
        ),
        daemon: script,
        auto_update: false,
        kill_stale_for_dev: false,
        host_trustd: Some(false),
    }
}

fn manifest(pid: u32, socket: &Path) -> Manifest {
    Manifest {
        pid: pid.into(),
        socket_path: socket.display().to_string(),
        protocol_versions: vec![2.into()],
        started_at: 1,
        organization_id: "org-test".into(),
        handoff_in_progress: None,
        handoff_snapshot_path: None,
        handoff_successor_pid: None,
    }
}

#[tokio::test]
async fn adoption_follows_the_manifest_or_the_socket() {
    let home = tempfile::tempdir().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut daemon = stand_in();
    let pid = i32::try_from(daemon.id()).unwrap();
    let missing = tmp.path().join("missing.script");

    // No manifest, but a live daemon on the expected socket: adopted, manifest written back.
    let sup = Supervisor::new(options(home.path(), tmp.path(), missing.clone()));
    let socket = super::manifest::Namespace::new(
        "org-test",
        home.path().to_str(),
        "/nonexistent",
        None,
        tmp.path(),
    )
    .socket_path();
    let server = Fake {
        pid: Some(pid),
        version: "0.3.5",
        ..Fake::default()
    }
    .listen(&socket);
    let adopted = sup.ensure().await.unwrap();
    assert_eq!(
        (
            adopted.pid,
            adopted.running_version.as_str(),
            adopted.update_pending
        ),
        (pid, "0.3.5", true)
    );
    let ns = Namespace::new(
        "org-test",
        home.path().to_str(),
        "/nonexistent",
        None,
        tmp.path(),
    );
    assert_eq!(ns.read().unwrap().pid, i64::from(pid));
    assert_eq!(
        sup.health().unwrap(),
        json!({"reachable":true,"unreachableForMs":0})
    );
    assert_eq!(sup.update_status().unwrap()["pending"], true);

    // A manifest whose live pid owns no listener: dropped, never signalled, and nothing to adopt.
    server.abort();
    let _ = std::fs::remove_file(&socket);
    ns.write(&manifest(daemon.id(), &tmp.path().join("gone.sock")))
        .unwrap();
    let sup = Supervisor::new(options(home.path(), tmp.path(), missing.clone()));
    let error = sup.ensure().await.unwrap_err().to_string();
    assert!(error.contains("daemon not found"), "{error}");
    assert_eq!(ns.read(), None);
    assert!(super::process_tree::is_alive(pid));

    // A manifest whose socket another daemon serves: the probed pid wins.
    let mut other = stand_in();
    let other_pid = i32::try_from(other.id()).unwrap();
    let live = tmp.path().join("live.sock");
    Fake {
        pid: Some(other_pid),
        ..Fake::default()
    }
    .listen(&live);
    ns.write(&manifest(daemon.id(), &live)).unwrap();
    let sup = Supervisor::new(options(home.path(), tmp.path(), missing));
    let adopted = sup.ensure().await.unwrap();
    assert_eq!((adopted.pid, adopted.update_pending), (other_pid, false));
    assert_eq!(ns.read().unwrap().pid, i64::from(other_pid));
    daemon.kill().unwrap();
    daemon.wait().unwrap();
    other.kill().unwrap();
    other.wait().unwrap();
}

#[tokio::test]
async fn a_refused_update_is_shared_and_puts_everything_back() {
    let home = tempfile::tempdir().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut daemon = stand_in();
    let pid = i32::try_from(daemon.id()).unwrap();
    let sup = Supervisor::new(options(home.path(), tmp.path(), tmp.path().join("none")));
    let ns = Namespace::new(
        "org-test",
        home.path().to_str(),
        "/nonexistent",
        None,
        tmp.path(),
    );
    let fake = Fake {
        pid: Some(pid),
        refuse_upgrade: Some("busy"),
        ..Fake::default()
    };
    let seen = fake.seen.clone();
    fake.listen(&ns.socket_path());
    sup.ensure().await.unwrap();
    let (a, b) = tokio::join!(sup.update(), sup.update());
    assert_eq!((a, b), (Err("busy".to_owned()), Err("busy".to_owned())));
    let asked = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|m| m["type"] == "prepare-upgrade")
        .count();
    assert_eq!(asked, 1, "concurrent updates share one handoff");
    assert_eq!(sup.instance().unwrap().pid, pid);
    let manifest = ns.read().unwrap();
    assert_eq!(
        (manifest.pid, manifest.handoff_in_progress),
        (i64::from(pid), None)
    );
    assert!(super::process_tree::is_alive(pid));
    daemon.kill().unwrap();
    daemon.wait().unwrap();
}

#[tokio::test]
async fn a_successor_still_reporting_an_old_version_is_a_failed_update() {
    let home = tempfile::tempdir().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut old = stand_in();
    let old_pid = i32::try_from(old.id()).unwrap();
    let mut new = stand_in();
    let new_pid = i32::try_from(new.id()).unwrap();
    // Reaped as soon as the fake ends it, so the supervisor sees the predecessor exit.
    let reaper = std::thread::spawn(move || old.wait());
    let sup = Supervisor::new(options(home.path(), tmp.path(), tmp.path().join("none")));
    let ns = Namespace::new(
        "org-test",
        home.path().to_str(),
        "/nonexistent",
        None,
        tmp.path(),
    );
    Fake {
        pid: Some(old_pid),
        version: "0.3.6",
        upgrade_to: Some(new_pid),
        ..Fake::default()
    }
    .listen(&ns.socket_path());
    assert!(sup.ensure().await.unwrap().update_pending);
    assert_eq!(sup.update().await, Ok(new_pid));
    let now = sup.instance().unwrap();
    assert_eq!((now.pid, now.update_pending), (new_pid, true));
    let failure = now.auto_update_failure.unwrap();
    assert!(failure.reason.contains("0.3.6"), "{}", failure.reason);
    reaper.join().unwrap().unwrap();
    new.kill().unwrap();
    new.wait().unwrap();
}

#[tokio::test]
async fn an_adopted_daemon_without_trustd_is_replaced_when_the_host_has_it() {
    let home = tempfile::tempdir().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut daemon = stand_in();
    let pid = i32::try_from(daemon.id()).unwrap();
    let mut opts = options(home.path(), tmp.path(), tmp.path().join("none"));
    opts.host_trustd = Some(true);
    let sup = Supervisor::new(opts);
    let ns = Namespace::new(
        "org-test",
        home.path().to_str(),
        "/nonexistent",
        None,
        tmp.path(),
    );
    Fake {
        pid: Some(pid),
        trustd: false,
        ..Fake::default()
    }
    .listen(&ns.socket_path());
    // Killed, then the respawn fails here for want of a daemon binary.
    let error = sup.ensure().await.unwrap_err().to_string();
    assert!(error.contains("daemon not found"), "{error}");
    assert!(daemon.wait().unwrap().code().is_none(), "ended by a signal");
    assert_eq!(ns.read(), None);
}

/// The host binary `cargo test` builds in `target/<profile>/`, above this test binary: in
/// `deps/`, or deeper under `build/` with a newer cargo's build-dir layout. Build the
/// integration tests first (`cargo test -p organon-next-host`, not `--lib` alone).
pub(crate) fn host_binary() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    exe.ancestors()
        .skip(1)
        .map(|dir| dir.join("organon-next-host"))
        .find(|binary| binary.is_file())
        .unwrap_or_else(|| {
            panic!(
                "no host binary above {}: run `cargo test -p organon-next-host`, not `--lib`",
                exe.display()
            )
        })
}

/// The real daemon: spawn, open a shell, adopt it from a second supervisor, keep it through a
/// refused update, respawn after a crash, and restart: `cargo test pty_daemon -- --ignored`.
#[tokio::test]
#[ignore]
async fn the_real_daemon_is_spawned_adopted_updated_and_restarted() {
    let home = tempfile::tempdir().unwrap();
    let tmp = tempfile::Builder::new()
        .prefix("p")
        .tempdir_in("/tmp")
        .unwrap();
    let sup = Supervisor::new(options(home.path(), tmp.path(), host_binary()));
    let spawned = sup.ensure().await.unwrap();
    assert_eq!(
        (spawned.running_version.as_str(), spawned.update_pending),
        (expected_version(), false)
    );

    let client = DaemonClient::connect(&spawned.socket_path).await.unwrap();
    let shell = client
        .open("s1", json!({"shell":"/bin/sh","argv":[],"cwd":"/tmp","env":{"PS1":"$ "},"cols":80,"rows":24}))
        .await
        .unwrap();
    let mut sub = client.subscribe("s1", true, true).unwrap();
    client.input("s1", b"echo mark-$((40+2))\n").unwrap();
    let mut seen = String::new();
    while !seen.contains("mark-42") {
        if let Event::Output(bytes) = next(&mut sub.events).await {
            seen.push_str(&String::from_utf8_lossy(&bytes));
        }
    }
    drop(sub);
    client.dispose().await;

    // A second keeper (the next host) adopts it from the manifest, and the shell is still there.
    // The first one goes, so its child's exit is not taken for a crash.
    let other = Supervisor::new(options(home.path(), tmp.path(), host_binary()));
    let adopted = other.ensure().await.unwrap();
    assert_eq!(adopted.pid, spawned.pid);
    drop(sup);
    let sessions = other.list_sessions(Duration::from_secs(2)).await.unwrap();
    assert!(
        sessions
            .iter()
            .any(|s| s.id == "s1" && s.pid == shell && s.alive)
    );

    // The Rust daemon refuses a handoff: the update keeps it and its shell.
    let successor = spawned.pid;
    assert!(other.update().await.is_err());
    assert_eq!(other.instance().unwrap().pid, successor);
    let sessions = other.list_sessions(Duration::from_secs(2)).await.unwrap();
    assert!(sessions.iter().any(|s| s.id == "s1" && s.pid == shell));

    // A restart ends the shells and starts a fresh daemon.
    other.restart().await.unwrap();
    let after = other.instance().unwrap();
    assert_ne!(after.pid, successor);
    assert!(!super::process_tree::is_alive(successor));
    assert!(
        other
            .list_sessions(Duration::from_secs(2))
            .await
            .unwrap()
            .is_empty()
    );

    // Killed again and again: respawned three times in a minute, then the circuit opens.
    let mut pid = after.pid;
    for crash in 1..=4 {
        super::process_tree::signal_pid(pid, rustix::process::Signal::KILL);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let now = other.instance().map(|i| i.pid);
            if crash == 4 && other.is_circuit_open() {
                break;
            }
            if crash < 4 && now.is_some_and(|p| p != pid) {
                pid = now.unwrap();
                break;
            }
            assert!(Instant::now() < deadline, "crash {crash}");
        }
    }
    assert!(other.instance().is_none());
    assert!(
        other
            .ensure()
            .await
            .unwrap_err()
            .to_string()
            .contains("crash circuit open")
    );
    other.clear_crash_circuit();
    let fresh = other.ensure().await.unwrap();
    other.stop().await;
    assert!(!super::process_tree::is_alive(fresh.pid));
}
