//! The Rust pty daemon (`organon-next-host pty-daemon`), driven by the host's own client, so the
//! tests prove the host can use it in place of the Node daemon.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use organon_next_host::pty_daemon::client::{DaemonClient, Event, Subscription};
use organon_next_host::pty_daemon::framing::{Decoder, encode};
use organon_next_host::pty_daemon::{expected_version, probe};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::timeout;

const WAIT: Duration = Duration::from_secs(3);

struct Daemon {
    child: Child,
    socket: PathBuf,
    _dir: TempDir,
}

impl Daemon {
    async fn start() -> Self {
        Self::start_with(&[]).await
    }

    async fn start_with(flags: &[&str]) -> Self {
        let dir = tempfile::Builder::new().prefix("ptyd").tempdir().unwrap();
        let socket = dir.path().join("d.sock");
        let child = Command::new(env!("CARGO_BIN_EXE_organon-next-host"))
            .arg("pty-daemon")
            .arg(format!("--socket={}", socket.display()))
            .arg("--buffer-bytes=65536")
            .args(flags)
            .env_remove("ORGANON_PTY_DAEMON_VERSION")
            .spawn()
            .unwrap();
        let deadline = Instant::now() + WAIT;
        while !probe::is_connectable(&socket, Duration::from_millis(200)).await {
            assert!(Instant::now() < deadline, "the daemon did not listen");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Self {
            child,
            socket,
            _dir: dir,
        }
    }

    async fn client(&self) -> DaemonClient {
        DaemonClient::connect(&self.socket).await.unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let pid = rustix::process::Pid::from_raw(self.child.id() as i32).unwrap();
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
        let deadline = Instant::now() + WAIT;
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn sh(script: &str) -> Value {
    json!({
        "shell": "/bin/sh",
        "argv": ["-c", script],
        "env": {"PATH": "/usr/bin:/bin"},
        "cols": 80,
        "rows": 24,
    })
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Output until `want` shows up; the bytes read so far stay in `seen`.
async fn read_until(sub: &mut Subscription, seen: &mut Vec<u8>, want: &[u8]) {
    let waited = timeout(WAIT, async {
        while find(seen, want).is_none() {
            match sub.events.recv().await {
                Some(Event::Output(bytes)) => seen.extend(bytes),
                Some(_) => {}
                None => panic!("the subscription ended"),
            }
        }
    })
    .await;
    assert!(
        waited.is_ok(),
        "no {:?} in {:?}",
        String::from_utf8_lossy(want),
        String::from_utf8_lossy(seen)
    );
}

async fn exit_of(sub: &mut Subscription) -> (Option<i64>, Option<i64>) {
    timeout(WAIT, async {
        loop {
            match sub.events.recv().await {
                Some(Event::Exit { code, signal }) => return (code, signal),
                Some(_) => {}
                None => panic!("the subscription ended before the exit"),
            }
        }
    })
    .await
    .expect("no exit")
}

#[tokio::test]
async fn hello_ack_matches_the_node_daemon_and_the_socket_is_private() {
    let daemon = Daemon::start().await;
    let mode = std::fs::metadata(&daemon.socket)
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    let hello = probe::hello(&daemon.socket, WAIT, &mut probe::Attempt::default())
        .await
        .unwrap();
    assert_eq!(hello.version, expected_version());
    assert_eq!(hello.pid, Some(daemon.child.id() as i32));
    // The trustd probe answers after the socket is up; until then the field is left out.
    let deadline = Instant::now() + WAIT;
    let mut probed = hello.trustd_healthy;
    while probed.is_none() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
        probed = probe::hello(&daemon.socket, WAIT, &mut probe::Attempt::default())
            .await
            .unwrap()
            .trustd_healthy;
    }
    assert!(probed.is_some(), "the trustd probe never answered");
    let client = daemon.client().await;
    assert_eq!(client.protocol, 2);
    assert!(client.mode_snapshots && client.color_queries);

    let raw = |frames: Vec<Value>| {
        let socket = daemon.socket.clone();
        async move {
            let mut stream = UnixStream::connect(&socket).await.unwrap();
            for frame in &frames {
                stream.write_all(&encode(frame, &[])).await.unwrap();
            }
            let mut wire = Vec::new();
            timeout(WAIT, stream.read_to_end(&mut wire))
                .await
                .unwrap()
                .unwrap();
            let mut decoder = Decoder::default();
            decoder.push(&wire);
            decoder.drain().unwrap()
        }
    };
    let early = raw(vec![json!({"type": "list"})]).await;
    assert_eq!(
        early[0].message,
        json!({"type": "error", "message": "expected hello", "code": "EPROTO"})
    );
    let old = raw(vec![json!({"type": "hello", "protocols": [1]})]).await;
    assert_eq!(
        old[0].message,
        json!({"type": "error", "message": "no compatible protocol; daemon supports 2", "code": "EVERSION"})
    );
}

#[tokio::test]
async fn bytes_pass_through_exactly() {
    let daemon = Daemon::start().await;
    let client = daemon.client().await;
    client
        .open("raw", sh("stty raw -echo; printf READY; exec cat"))
        .await
        .unwrap();
    let mut sub = client.subscribe("raw", true, false).unwrap();
    let mut seen = Vec::new();
    read_until(&mut sub, &mut seen, b"READY").await;
    // Not UTF-8, and "é" split across two writes.
    client.input("raw", b"\xff\xfe\x80A\xc3").unwrap();
    client.input("raw", b"\xa9Z").unwrap();
    read_until(&mut sub, &mut seen, b"Z").await;
    let after = find(&seen, b"READY").unwrap() + 5;
    assert_eq!(&seen[after..], b"\xff\xfe\x80A\xc3\xa9Z");
    client.close("raw", "SIGKILL").await.unwrap();
}

#[tokio::test]
async fn resize_list_close_and_the_exit_signal() {
    let daemon = Daemon::start().await;
    let client = daemon.client().await;
    let pid = client
        .open("one", sh("read x; stty size; read y"))
        .await
        .unwrap();
    let mut sub = client.subscribe("one", true, false).unwrap();
    let duplicate = client.open("one", sh("true")).await.unwrap_err();
    assert!(
        duplicate
            .to_string()
            .contains("session already exists: one")
    );
    let missing =
        json!({"shell": "/bin/sh", "argv": [], "cwd": "/no/such/dir", "cols": 80, "rows": 24});
    let missing = client.open("two", missing).await.unwrap_err();
    assert!(
        missing
            .to_string()
            .contains("spawn: cwd does not exist: /no/such/dir")
    );

    client.resize("one", 100, 40).unwrap();
    client.input("one", b"\n").unwrap();
    let mut seen = Vec::new();
    read_until(&mut sub, &mut seen, b"40 100").await;
    let listed = client.list().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (
            listed[0].id.as_str(),
            listed[0].pid,
            listed[0].cols,
            listed[0].rows,
            listed[0].alive
        ),
        ("one", pid, 100, 40, true)
    );

    client.close("one", "SIGKILL").await.unwrap();
    assert_eq!(exit_of(&mut sub).await, (Some(0), Some(9)));
    assert!(client.list().await.unwrap().is_empty());
}

#[tokio::test]
async fn an_exit_code_reaches_the_subscriber() {
    let daemon = Daemon::start().await;
    let client = daemon.client().await;
    client.open("code", sh("read x; exit 3")).await.unwrap();
    let mut sub = client.subscribe("code", true, false).unwrap();
    client.input("code", b"\n").unwrap();
    assert_eq!(exit_of(&mut sub).await, (Some(3), Some(0)));
}

#[tokio::test]
async fn a_late_subscriber_gets_the_replay_then_live_output() {
    let daemon = Daemon::start().await;
    let first = daemon.client().await;
    first
        .open(
            "shared",
            sh("printf hello-replay; read x; printf after-input"),
        )
        .await
        .unwrap();
    let mut a = first.subscribe("shared", true, false).unwrap();
    let mut seen_a = Vec::new();
    read_until(&mut a, &mut seen_a, b"hello-replay").await;

    let second = daemon.client().await;
    let mut b = second.subscribe("shared", true, false).unwrap();
    let mut seen_b = Vec::new();
    read_until(&mut b, &mut seen_b, b"hello-replay").await;

    first.input("shared", b"go\n").unwrap();
    read_until(&mut a, &mut seen_a, b"after-input").await;
    read_until(&mut b, &mut seen_b, b"after-input").await;
    assert_eq!(exit_of(&mut b).await, (Some(0), Some(0)));
}

#[tokio::test]
async fn the_shell_leads_its_session_with_a_controlling_tty_and_no_leaked_fds() {
    let daemon = Daemon::start().await;
    let client = daemon.client().await;
    // Another session is open, so its PTY would show up if it leaked.
    client.open("other", sh("read x")).await.unwrap();
    let script = r#"read x; echo hi >/dev/tty && printf CTTY_OK; printf FDS:; if [ -d /proc/$$/fd ]; then ls -1 /proc/$$/fd; else /usr/sbin/lsof -a -p $$ -d 0-9999 -F f; fi; printf :END; yes | head -n 1; printf DONE"#;
    client.open("probe", sh(script)).await.unwrap();
    let mut sub = client.subscribe("probe", true, false).unwrap();
    client.input("probe", b"\n").unwrap();
    let mut seen = Vec::new();
    read_until(&mut sub, &mut seen, b"DONE").await;
    let text = String::from_utf8_lossy(&seen).into_owned();
    assert!(text.contains("CTTY_OK"), "{text}");
    assert!(
        !text.contains("Broken pipe"),
        "the shell must start with SIGPIPE at its default, not ignored: {text}"
    );
    let fds = text
        .split("FDS:")
        .nth(1)
        .and_then(|t| t.split(":END").next())
        .unwrap();
    // `lsof -F f` prints `p<pid>` and then `f<fd>` lines; `/proc` lists bare numbers.
    let fds: Vec<u32> = fds
        .split_whitespace()
        .filter(|line| !line.starts_with('p'))
        .map(|line| line.trim_start_matches('f').parse().unwrap())
        .collect();
    assert_eq!(fds, [0, 1, 2], "{text}");
    client.close("other", "SIGKILL").await.unwrap();
}

fn alive(pid: i32) -> bool {
    rustix::process::Pid::from_raw(pid)
        .is_some_and(|p| rustix::process::test_kill_process(p).is_ok())
}

#[tokio::test]
async fn close_kills_a_detached_background_group_that_ignores_sighup() {
    let daemon = Daemon::start().await;
    let client = daemon.client().await;
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("helper.pid");
    let script = format!(
        r#"set -m; /bin/sh -c 'trap "" HUP TERM; while :; do sleep 1; done' >/dev/null 2>&1 & echo $! > {}; sleep 60"#,
        pid_file.display()
    );
    let meta = json!({
        "shell": "/bin/bash",
        "argv": ["-c", script],
        "env": {"PATH": "/usr/bin:/bin"},
        "cols": 80,
        "rows": 24,
    });
    client.open("tree", meta).await.unwrap();
    let mut sub = client.subscribe("tree", false, false).unwrap();
    let deadline = Instant::now() + WAIT;
    let helper = loop {
        let read = std::fs::read_to_string(&pid_file).unwrap_or_default();
        if let Ok(pid) = read.trim().parse::<i32>() {
            break pid;
        }
        assert!(Instant::now() < deadline, "the helper never started");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert!(alive(helper));
    client.close("tree", "SIGHUP").await.unwrap();
    exit_of(&mut sub).await;
    // SIGHUP is ignored, so only the SIGKILL round after a second ends it.
    let deadline = Instant::now() + WAIT;
    while alive(helper) && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let survived = alive(helper);
    if survived {
        let _ = rustix::process::kill_process_group(
            rustix::process::Pid::from_raw(helper).unwrap(),
            rustix::process::Signal::KILL,
        );
    }
    assert!(!survived, "the detached group outlived the close");
}

#[tokio::test]
async fn modes_come_with_the_replay_and_colour_queries_are_answered_and_cut() {
    let daemon = Daemon::start().await;
    let client = daemon.client().await;
    // The reply is 25 bytes: ESC ] 11;rgb:1515/1111/1010 ESC \
    let script = r#"stty raw -echo; printf 'Q\033]11;?\007\033[?2004h\033[?1049h'; r=$(dd bs=1 count=25 2>/dev/null); printf 'GOT:%s:END' "$r"; read x"#;
    let mut meta = sh(script);
    meta["colors"] = json!({"foreground": "#eeeeee", "background": "#151110", "cursor": "#ffffff"});
    client.open("tui", meta).await.unwrap();
    let mut sub = client.subscribe("tui", true, true).unwrap();
    let mut seen = Vec::new();
    read_until(&mut sub, &mut seen, b":END").await;
    let answer = b"GOT:\x1b]11;rgb:1515/1111/1010\x1b\\:END";
    assert!(
        find(&seen, answer).is_some(),
        "{:?}",
        String::from_utf8_lossy(&seen)
    );
    let query = find(&seen, b"Q").unwrap();
    assert_eq!(
        &seen[query..query + 4],
        b"Q\x1b]\x07",
        "the query is cut to an empty OSC"
    );

    let late = daemon.client().await;
    let mut replay = late.subscribe("tui", true, true).unwrap();
    let modes = timeout(WAIT, async {
        loop {
            match replay.events.recv().await {
                Some(Event::ReplayComplete(modes)) => return modes,
                Some(_) => {}
                None => panic!("the replay ended"),
            }
        }
    })
    .await
    .expect("no replay-complete");
    assert_eq!(modes["version"], 1);
    assert_eq!(modes["alternate"], true);
    assert!(modes["decModes"].as_array().unwrap().contains(&json!(2004)));
    client.close("tui", "SIGKILL").await.unwrap();
}

#[tokio::test]
async fn a_subscriber_that_never_reads_is_dropped_and_the_flood_goes_on() {
    let daemon = Daemon::start_with(&[
        "--outbound-pause-threshold=65536",
        "--outbound-buffer-cap=4194304",
        "--paused-conn-timeout-ms=300",
    ])
    .await;
    let live = daemon.client().await;
    live.open("flood", sh("yes flood-line-0123456789abcdefghij"))
        .await
        .unwrap();
    let mut flow = live.subscribe("flood", false, false).unwrap();

    let mut stuck = UnixStream::connect(&daemon.socket).await.unwrap();
    let hello = json!({"type": "hello", "protocols": [2]});
    let subscribe = json!({"type": "subscribe", "id": "flood", "replay": false});
    stuck.write_all(&encode(&hello, &[])).await.unwrap();
    stuck.write_all(&encode(&subscribe, &[])).await.unwrap();

    // A pause without the timeout would hold the shell for good after a few hundred KB.
    let mut received = 0;
    timeout(WAIT, async {
        while received < 4 * 1024 * 1024 {
            if let Some(Event::Output(bytes)) = flow.events.recv().await {
                received += bytes.len();
            }
        }
    })
    .await
    .expect("the flood stalled behind the stuck subscriber");
    let mut rest = Vec::new();
    timeout(WAIT, stuck.read_to_end(&mut rest))
        .await
        .expect("the stuck subscriber was never disconnected")
        .unwrap();
    live.close("flood", "SIGKILL").await.unwrap();
}
