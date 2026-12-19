//! port-scanner's `port-manager`, `scanner`, `detached` and `terminal-env` tests, and
//! `static-ports`, against a fake system; and a few against the real one.

use super::labels::{Labels, parse_static_ports_config};
use super::system::{
    self, Entry, KillResult, PortInfo, System, build_process_trees, parse_lsof,
    parse_ps_env_output, pick_env_value,
};
use super::*;
use futures_util::future::BoxFuture;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

type Hook = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Fake {
    table: Mutex<Vec<Entry>>,
    listening: Mutex<Vec<PortInfo>>,
    env: Mutex<HashMap<i32, String>>,
    env_fails: AtomicBool,
    table_fails: AtomicBool,
    tables: AtomicUsize,
    lsofs: AtomicUsize,
    env_reads: Mutex<Vec<Vec<i32>>>,
    killed: Mutex<Vec<i32>>,
    /// Runs inside the next table read, as if it happened while `ps` ran.
    during_table: Mutex<Option<Hook>>,
    during_env: Mutex<Option<Hook>>,
}

impl Fake {
    fn set_table(&self, entries: &[(i32, i32)]) {
        *self.table.lock().unwrap() = entries
            .iter()
            .map(|&(pid, ppid)| Entry { pid, ppid })
            .collect();
    }
    fn listen(&self, port: u16, pid: i32, address: &str, name: &str) {
        self.listening
            .lock()
            .unwrap()
            .push(info(port, pid, address, name));
    }
}

fn info(port: u16, pid: i32, address: &str, name: &str) -> PortInfo {
    PortInfo {
        port,
        pid,
        address: address.into(),
        process_name: name.into(),
    }
}

impl System for Fake {
    fn process_table(&self) -> BoxFuture<'_, anyhow::Result<Vec<Entry>>> {
        self.tables.fetch_add(1, Ordering::SeqCst);
        if let Some(hook) = self.during_table.lock().unwrap().take() {
            hook();
        }
        let result = if self.table_fails.load(Ordering::SeqCst) {
            Err(anyhow::anyhow!("ps failed"))
        } else {
            Ok(self.table.lock().unwrap().clone())
        };
        Box::pin(async move { result })
    }
    fn listening(&self, pids: Vec<i32>) -> BoxFuture<'_, Vec<PortInfo>> {
        self.lsofs.fetch_add(1, Ordering::SeqCst);
        let out = self
            .listening
            .lock()
            .unwrap()
            .iter()
            .filter(|i| pids.contains(&i.pid))
            .cloned()
            .collect();
        Box::pin(async move { out })
    }
    fn terminal_ids(
        &self,
        pids: Vec<i32>,
    ) -> BoxFuture<'_, anyhow::Result<HashMap<i32, Option<String>>>> {
        self.env_reads.lock().unwrap().push(pids.clone());
        if let Some(hook) = self.during_env.lock().unwrap().take() {
            hook();
        }
        let result = if self.env_fails.load(Ordering::SeqCst) {
            Err(anyhow::anyhow!("Process environment inspection failed"))
        } else {
            let env = self.env.lock().unwrap();
            Ok(pids.iter().map(|p| (*p, env.get(p).cloned())).collect())
        };
        Box::pin(async move { result })
    }
    fn kill(&self, pid: i32) -> BoxFuture<'_, KillResult> {
        self.killed.lock().unwrap().push(pid);
        Box::pin(async { KillResult::ok() })
    }
}

/// Scans by hand: no ticker runs between the steps.
fn setup() -> (Arc<Ports>, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    (Ports::manual(fake.clone()), fake)
}

fn drain(rx: &mut broadcast::Receiver<PortEvent>) -> Vec<String> {
    let mut out = Vec::new();
    while let Ok(event) = rx.try_recv() {
        out.push(match event {
            PortEvent::Add(p) => format!("+{}:{}@{}/{}", p.terminal_id, p.port, p.address, p.pid),
            PortEvent::Remove(p) => {
                format!("-{}:{}@{}/{}", p.terminal_id, p.port, p.address, p.pid)
            }
        });
    }
    out
}

fn ports_of(ports: &Ports) -> Vec<(String, u16, i32)> {
    let mut out: Vec<_> = ports
        .all_ports()
        .into_iter()
        .map(|p| (p.terminal_id, p.port, p.pid))
        .collect();
    out.sort();
    out
}

#[test]
fn lsof_output_is_read_as_host_service_does() {
    let all: HashSet<i32> = [12345, 54321, 1, 2].into_iter().collect();
    let header = "COMMAND   PID USER   FD   TYPE DEVICE SIZE/OFF NODE NAME\n";
    let parse = |rows: &str| parse_lsof(&format!("{header}{rows}"), &all);
    assert_eq!(
        parse("node    12345 user   23u  IPv4 0x1234      0t0  TCP *:3000 (LISTEN)"),
        vec![info(3000, 12345, "0.0.0.0", "node")]
    );
    assert_eq!(
        parse("node    12345 user   23u  IPv4 0x1234      0t0  TCP 127.0.0.1:8080 (LISTEN)")[0]
            .address,
        "127.0.0.1"
    );
    assert_eq!(
        parse("node    12345 user   23u  IPv6 0x1234      0t0  TCP [::1]:3000 (LISTEN)")[0].address,
        "::1"
    );
    assert_eq!(
        parse("node    12345 user   23u  IPv6 0x1234      0t0  TCP [::]:3000 (LISTEN)")[0].address,
        "::"
    );
    let many = parse(
        "node    12345 user   23u  IPv4 0x1  0t0  TCP *:3000 (LISTEN)\n\
         python  54321 user   5u   IPv4 0x2  0t0  TCP 127.0.0.1:8000 (LISTEN)\n\
         com.docker.backend 1 user 5u IPv6 0x3 0t0 TCP *:5432 (LISTEN)",
    );
    assert_eq!(
        many.iter()
            .map(|i| (i.port, i.pid, i.process_name.as_str()))
            .collect::<Vec<_>>(),
        vec![
            (3000, 12345, "node"),
            (8000, 54321, "python"),
            (5432, 1, "com.docker.backend")
        ]
    );
    assert!(parse_lsof("", &all).is_empty());
    assert!(parse_lsof(header, &all).is_empty());
    assert!(
        parse("node 12345 user 23u IPv4 0x1 TCP").is_empty(),
        "too few columns"
    );
    assert!(parse("node 12345 user 23u IPv4 0x1 0t0 TCP *:0 (LISTEN)").is_empty());
    assert!(parse("node 12345 user 23u IPv4 0x1 0t0 TCP *:99999 (LISTEN)").is_empty());
    assert!(parse("node 12345 user 23u IPv4 0x1 0t0 TCP *:abc (LISTEN)").is_empty());
    assert!(
        parse("node 99999 user 23u IPv4 0x1 0t0 TCP *:3000 (LISTEN)").is_empty(),
        "a pid not asked for is dropped even when lsof returns it"
    );
}

#[test]
fn the_environment_names_the_terminal_after_the_observed_command() {
    let keys = &system::TERMINAL_ID_ENV_KEYS;
    assert_eq!(
        pick_env_value(["ORGANON_PANE_ID=p", "ORGANON_TERMINAL_ID=t"], keys).as_deref(),
        Some("t"),
        "priority order"
    );
    assert_eq!(
        pick_env_value(["ORGANON_PANE_ID=p"], keys).as_deref(),
        Some("p")
    );
    assert_eq!(
        pick_env_value(
            [
                "ORGANON_TERMINAL_ID=",
                "OTHER=x",
                "=y",
                "ORGANON_TERMINAL_ID=late"
            ],
            keys
        )
        .as_deref(),
        Some("late"),
        "an empty value does not count"
    );
    let commands = "  101 node server.js\n  102 bash -c echo ORGANON_TERMINAL_ID=fake\n  103 zsh\n";
    let output = "  101 node server.js PATH=/bin ORGANON_TERMINAL_ID=t-1\n  102 bash -c echo ORGANON_TERMINAL_ID=fake HOME=/h\n  103 -zsh ORGANON_TERMINAL_ID=t-3\n  104 sleep 1 ORGANON_TERMINAL_ID=t-4\n";
    let values = parse_ps_env_output(output, commands);
    assert_eq!(values[&101].as_deref(), Some("t-1"));
    assert_eq!(values[&102], None, "an argument is not the environment");
    assert_eq!(values[&103], None, "a changed command fails closed");
    assert_eq!(values[&104], None, "a command not observed fails closed");
    assert!(parse_ps_env_output("", "").is_empty());
}

#[test]
fn process_trees_come_from_one_table() {
    let table: Vec<Entry> = [(10, 1), (11, 10), (12, 11), (20, 1), (21, 20)]
        .into_iter()
        .map(|(pid, ppid)| Entry { pid, ppid })
        .collect();
    assert!(build_process_trees(&table, &[]).is_empty());
    let trees = build_process_trees(&table, &[10, 20, 99]);
    let mut ten = trees[&10].clone();
    ten.sort();
    assert_eq!(ten, vec![10, 11, 12]);
    assert_eq!(trees[&20][0], 20, "root first");
    assert!(
        !trees.contains_key(&99),
        "a root that is not running is left out"
    );
    assert_eq!(
        system::parse_process_table(" PPID   PID\n    1   10\n   10   11\n"),
        vec![Entry { pid: 10, ppid: 1 }, Entry { pid: 11, ppid: 10 }]
    );
}

#[tokio::test]
async fn detached_processes_are_given_to_the_terminal_in_their_environment() {
    let fake = Fake::default();
    // 50 is an orphan root with t-1, 51 its child with an unreadable environment; 60 has
    // t-2 under 61 with t-1 (nearest wins); 70 names a terminal not registered; 80 is in a tree.
    fake.set_table(&[(50, 1), (51, 50), (61, 1), (60, 61), (70, 1), (80, 1)]);
    fake.env.lock().unwrap().extend([
        (50, "t-1".to_owned()),
        (61, "t-1".to_owned()),
        (60, "t-2".to_owned()),
        (70, "t-9".to_owned()),
        (80, "t-1".to_owned()),
    ]);
    let table = fake.table.lock().unwrap().clone();
    let exclude = HashSet::from([80]);
    let terminals: HashSet<String> = ["t-1".into(), "t-2".into()].into_iter().collect();
    let resolved = resolve_detached(&fake, &table, &exclude, &terminals)
        .await
        .unwrap();
    let mut got: Vec<_> = resolved.into_iter().collect();
    got.sort();
    assert_eq!(
        got,
        vec![
            (50, "t-1".into()),
            (51, "t-1".into()),
            (60, "t-2".into()),
            (61, "t-1".into())
        ]
    );
    assert!(
        !fake.env_reads.lock().unwrap()[0].contains(&80),
        "a tree pid's environment is never read"
    );
    // An unreadable listener whose readable ancestor is gone is nobody's.
    fake.set_table(&[(51, 1)]);
    let table = fake.table.lock().unwrap().clone();
    assert!(
        resolve_detached(&fake, &table, &HashSet::new(), &terminals)
            .await
            .unwrap()
            .is_empty()
    );
    // No terminals: nothing is read.
    let reads = fake.env_reads.lock().unwrap().len();
    assert!(
        resolve_detached(&fake, &table, &HashSet::new(), &HashSet::new())
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(fake.env_reads.lock().unwrap().len(), reads);
}

#[test]
fn port_labels_are_read_and_checked() {
    let ok = parse_static_ports_config(
        r#"{"ports":[{"port":3000,"label":" Web "},{"port":5432.0,"label":"DB"}]}"#,
    )
    .unwrap();
    assert_eq!(
        ok.iter()
            .map(|l| (l.port, l.label.as_str()))
            .collect::<Vec<_>>(),
        vec![(3000, "Web"), (5432, "DB")]
    );
    for (content, error) in [
        ("{", "Invalid JSON in ports.json"),
        ("[]", "ports.json is missing required field 'ports'"),
        ("1", "ports.json must contain a JSON object"),
        ("{}", "ports.json is missing required field 'ports'"),
        (r#"{"ports":{}}"#, "'ports' field must be an array"),
        (r#"{"ports":[1]}"#, "ports[0] must be an object"),
        (
            r#"{"ports":[{"label":"a"}]}"#,
            "ports[0] is missing required field 'port'",
        ),
        (
            r#"{"ports":[{"port":1}]}"#,
            "ports[0] is missing required field 'label'",
        ),
        (
            r#"{"ports":[{"port":1.5,"label":"a"}]}"#,
            "ports[0].port must be an integer",
        ),
        (
            r#"{"ports":[{"port":"1","label":"a"}]}"#,
            "ports[0].port must be an integer",
        ),
        (
            r#"{"ports":[{"port":70000,"label":"a"}]}"#,
            "ports[0].port must be between 1 and 65535",
        ),
        (
            r#"{"ports":[{"port":1,"label":2}]}"#,
            "ports[0].label must be a string",
        ),
        (
            r#"{"ports":[{"port":1,"label":"  "}]}"#,
            "ports[0].label cannot be empty",
        ),
        (
            r#"{"ports":[{"port":1,"label":"a"},{"port":1,"label":"b"}]}"#,
            "ports[1].port duplicates an earlier entry",
        ),
    ] {
        let got = parse_static_ports_config(content).unwrap_err();
        assert!(got.starts_with(error), "{content}: {got}");
    }
}

#[test]
fn labels_follow_the_file_and_an_unknown_root_is_not_cached() {
    let dir = tempfile::tempdir().unwrap();
    let labels = Labels::default();
    let root = dir.path().to_owned();
    assert_eq!(labels.for_workspace("w", |_| None), None);
    assert_eq!(
        labels.for_workspace("w", |_| Some(root.clone())),
        None,
        "no file yet"
    );
    std::fs::create_dir(root.join(".organon")).unwrap();
    std::fs::write(
        root.join(".organon/ports.json"),
        r#"{"ports":[{"port":3000,"label":"Web"}]}"#,
    )
    .unwrap();
    let got = labels
        .for_workspace("w", |_| panic!("cached root is used"))
        .unwrap();
    assert_eq!(got[&3000], "Web", "a new file shows without invalidating");
    std::fs::write(root.join(".organon/ports.json"), "not json at all").unwrap();
    assert_eq!(
        labels.for_workspace("w", |_| None),
        None,
        "malformed reads as none"
    );
}

#[tokio::test(start_paused = true)]
async fn the_ticker_runs_while_a_session_is_registered() {
    let fake = Arc::new(Fake::default());
    let ports = Ports::new(fake.clone());
    ports.force_scan().await.unwrap();
    assert_eq!(
        fake.tables.load(Ordering::SeqCst),
        0,
        "no sessions, no scan"
    );
    fake.set_table(&[(100, 1)]);
    // The ticker starts at 0 s and ticks at 2.5 s, 5 s, 7.5 s.
    ports.upsert_session("t1", "w1", None);
    assert!(
        ports.lock().ticker.is_some(),
        "a session with no pid still starts it"
    );
    tokio::time::sleep(Duration::from_millis(3000)).await;
    assert_eq!(
        fake.tables.load(Ordering::SeqCst),
        0,
        "a session with no pid is skipped"
    );
    ports.upsert_session("t1", "w1", Some(100));
    ports.upsert_session("t2", "w1", Some(100));
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(fake.tables.load(Ordering::SeqCst), 0, "between ticks");
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert_eq!(
        fake.tables.load(Ordering::SeqCst),
        1,
        "one table read for every session"
    );
    ports.unregister_session("t1");
    assert!(ports.lock().ticker.is_some(), "stops only with the last");
    ports.unregister_session("t2");
    assert!(ports.lock().ticker.is_none());
    ports.set_chat_terminal("c1", true);
    assert!(ports.is_chat_terminal("c1") && !ports.is_chat_terminal("t1"));
    ports.set_chat_terminal("c1", false);
    assert!(!ports.is_chat_terminal("c1"));
    tokio::time::sleep(SCAN_INTERVAL * 2).await;
    assert_eq!(fake.tables.load(Ordering::SeqCst), 1, "stopped");
}

#[tokio::test(start_paused = true)]
async fn ports_are_found_deduped_updated_and_dropped() {
    let (ports, fake) = setup();
    let mut events = ports.subscribe();
    fake.set_table(&[(100, 1), (101, 100), (102, 100)]);
    fake.listen(3000, 101, "127.0.0.1", "node");
    fake.listen(3000, 101, "::1", "node");
    fake.listen(22, 102, "0.0.0.0", "sshd");
    fake.listen(5432, 102, "0.0.0.0", "postgres");
    ports.upsert_session("t1", "w1", Some(100));
    ports.force_scan().await.unwrap();
    assert_eq!(
        ports_of(&ports),
        vec![("t1".into(), 3000, 101), ("t1".into(), 5432, 102)]
    );
    assert_eq!(
        drain(&mut events),
        vec!["+t1:3000@127.0.0.1/101", "+t1:5432@0.0.0.0/102"]
    );
    // A rebind to a new address is a remove and an add.
    fake.listening
        .lock()
        .unwrap()
        .retain(|i| i.address != "127.0.0.1");
    ports.force_scan().await.unwrap();
    assert_eq!(
        drain(&mut events),
        vec!["-t1:3000@127.0.0.1/101", "+t1:3000@::1/101"]
    );
    // A port no longer listening goes, and the session's end takes the rest.
    fake.listening.lock().unwrap().retain(|i| i.port != 5432);
    ports.force_scan().await.unwrap();
    assert_eq!(drain(&mut events), vec!["-t1:5432@0.0.0.0/102"]);
    fake.set_table(&[]);
    ports.force_scan().await.unwrap();
    assert_eq!(drain(&mut events), vec!["-t1:3000@::1/101"]);
    assert!(ports.all_ports().is_empty());
}

#[tokio::test(start_paused = true)]
async fn expanded_ipv6_loopback_ranks_as_loopback() {
    let (ports, fake) = setup();
    fake.set_table(&[(100, 1)]);
    fake.listen(4000, 100, "::", "node");
    fake.listen(4000, 100, "0:0:0:0:0:0:0:1", "node");
    ports.upsert_session("t1", "w1", Some(100));
    ports.force_scan().await.unwrap();
    assert_eq!(ports.all_ports()[0].address, "0:0:0:0:0:0:0:1");
}

#[tokio::test(start_paused = true)]
async fn an_idle_session_is_scanned_at_the_slow_cadence() {
    let (ports, fake) = setup();
    fake.set_table(&[(100, 1), (200, 1)]);
    ports.upsert_session("quiet", "w1", Some(100));
    ports.upsert_session("busy", "w1", Some(200));
    // Which sessions a scan took shows in the environment read: every pid outside the
    // scanned trees is read, so none is read when both are scanned.
    let scanned_alone = |fake: &Fake| fake.env_reads.lock().unwrap().drain(..).collect::<Vec<_>>();
    ports.scan_all(false).await.unwrap();
    assert!(scanned_alone(&fake).is_empty(), "both new, both scanned");
    tokio::time::advance(IDLE_AFTER).await;
    ports.check_output_for_hint("busy", "compiling");
    ports.scan_all(false).await.unwrap();
    assert!(
        scanned_alone(&fake).is_empty(),
        "quiet is idle but its 30 s are up"
    );
    tokio::time::advance(Duration::from_secs(10)).await;
    ports.check_output_for_hint("busy", "compiling");
    // Upserting the same pid again does not wake it.
    ports.upsert_session("quiet", "w1", Some(100));
    ports.scan_all(false).await.unwrap();
    assert_eq!(
        scanned_alone(&fake),
        vec![vec![100]],
        "only busy was scanned"
    );
    ports.force_scan().await.unwrap();
    assert!(
        scanned_alone(&fake).is_empty(),
        "a forced scan takes idle ones too"
    );
    tokio::time::advance(Duration::from_secs(5)).await;
    ports.check_output_for_hint("quiet", "any output");
    ports.scan_all(false).await.unwrap();
    assert!(
        scanned_alone(&fake).is_empty(),
        "output puts it back on the fast cadence"
    );
}

#[tokio::test(start_paused = true)]
async fn a_skipped_idle_session_keeps_its_ports() {
    let (ports, fake) = setup();
    fake.set_table(&[(100, 1)]);
    fake.listen(3000, 100, "0.0.0.0", "node");
    ports.upsert_session("t1", "w1", Some(100));
    tokio::time::advance(IDLE_AFTER).await;
    ports.scan_all(false).await.unwrap();
    assert_eq!(ports.all_ports().len(), 1);
    fake.listening.lock().unwrap().clear();
    tokio::time::advance(Duration::from_secs(10)).await;
    ports.scan_all(false).await.unwrap();
    assert_eq!(
        ports.all_ports().len(),
        1,
        "idle and scanned 10 s ago: not rescanned"
    );
    tokio::time::advance(IDLE_SCAN_INTERVAL).await;
    ports.scan_all(false).await.unwrap();
    assert!(ports.all_ports().is_empty(), "its 30 s are up");
}

#[tokio::test(start_paused = true)]
async fn only_a_server_line_brings_the_scan_forward() {
    let (ports, fake) = setup();
    fake.set_table(&[(100, 1)]);
    ports.upsert_session("t1", "w1", Some(100));
    for (text, scans) in [
        ("ssh: connect to host port 22", false),
        ("at 12:30:45:12345", false),
        ("Listening on port 3000", true),
        ("Server running at http://localhost:3000", true),
        ("ready on http://localhost:5173", true),
        ("  ➜  Local:   http://localhost:5173/", true),
        (
            "Starting development server at http://127.0.0.1:8000/",
            true,
        ),
    ] {
        assert_eq!(contains_port_hint(text), scans, "{text}");
    }
    let before = fake.tables.load(Ordering::SeqCst);
    for _ in 0..50 {
        ports.check_output_for_hint("t1", "Listening on port 3000");
    }
    tokio::time::sleep(HINT_SCAN_DELAY + Duration::from_millis(10)).await;
    assert_eq!(
        fake.tables.load(Ordering::SeqCst),
        before + 1,
        "a flood is one scan"
    );
}

#[tokio::test(start_paused = true)]
async fn a_scan_asked_for_mid_scan_runs_once_after_and_keeps_its_force() {
    let (ports, fake) = setup();
    fake.set_table(&[(100, 1)]);
    ports.upsert_session("t1", "w1", Some(100));
    ports.scan_all(false).await.unwrap();
    tokio::time::advance(IDLE_AFTER + IDLE_SCAN_INTERVAL / 2).await;
    let again = ports.clone();
    *fake.during_table.lock().unwrap() = Some(Box::new(move || {
        let _ = futures_util::FutureExt::now_or_never(again.force_scan());
        let _ = futures_util::FutureExt::now_or_never(again.scan_all(false));
    }));
    ports.force_scan().await.unwrap();
    assert_eq!(
        fake.tables.load(Ordering::SeqCst),
        3,
        "the scan and one follow-up, still forced, as the session is idle"
    );
    let state = ports.lock();
    assert!(!state.scanning && !state.scan_requested && !state.force_requested);
}

#[tokio::test(start_paused = true)]
async fn results_for_a_replaced_session_are_dropped() {
    let (ports, fake) = setup();
    fake.set_table(&[(100, 1), (200, 1)]);
    fake.listen(3000, 100, "0.0.0.0", "node");
    ports.upsert_session("t1", "w1", Some(100));
    let replace = ports.clone();
    *fake.during_table.lock().unwrap() = Some(Box::new(move || {
        replace.upsert_session("t1", "w1", Some(200))
    }));
    ports.force_scan().await.unwrap();
    assert!(
        ports.all_ports().is_empty(),
        "the old pid's tree is not applied"
    );
    ports.force_scan().await.unwrap();
    assert!(ports.all_ports().is_empty(), "the new pid has no port");
    // The same during the environment read of a detached server.
    fake.set_table(&[(200, 1), (300, 1)]);
    fake.env.lock().unwrap().insert(300, "t1".into());
    fake.listen(4000, 300, "0.0.0.0", "node");
    let replace = ports.clone();
    *fake.during_env.lock().unwrap() = Some(Box::new(move || {
        replace.upsert_session("t1", "w1", Some(400))
    }));
    ports.force_scan().await.unwrap();
    assert!(ports.all_ports().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_failed_read_keeps_the_last_ports() {
    let (ports, fake) = setup();
    fake.set_table(&[(100, 1), (300, 1)]);
    fake.env.lock().unwrap().insert(300, "t1".into());
    fake.listen(3000, 300, "0.0.0.0", "node");
    ports.upsert_session("t1", "w1", Some(100));
    ports.force_scan().await.unwrap();
    assert_eq!(
        ports_of(&ports),
        vec![("t1".into(), 3000, 300)],
        "a reparented server"
    );
    fake.env_fails.store(true, Ordering::SeqCst);
    assert!(ports.force_scan().await.is_err());
    assert_eq!(
        ports.all_ports().len(),
        1,
        "kept after a failed environment read"
    );
    fake.env_fails.store(false, Ordering::SeqCst);
    fake.table_fails.store(true, Ordering::SeqCst);
    assert!(ports.force_scan().await.is_err());
    assert_eq!(ports.all_ports().len(), 1, "kept after a failed table read");
    assert!(!ports.lock().scanning);
}

#[tokio::test(start_paused = true)]
async fn a_pid_in_two_trees_goes_to_the_older_terminal() {
    for _ in 0..20 {
        let (ports, fake) = setup();
        // b's shell (200) runs inside a's (100); the server 300 is in both trees.
        fake.set_table(&[(100, 1), (200, 100), (300, 200)]);
        fake.listen(3000, 300, "0.0.0.0", "node");
        ports.upsert_session("a", "w1", Some(100));
        ports.upsert_session("b", "w1", Some(200));
        ports.upsert_session("a", "w1", Some(100));
        ports.force_scan().await.unwrap();
        assert_eq!(ports_of(&ports), vec![("a".into(), 3000, 300)]);
        // Killing it would end b's shell too: refused.
        fake.set_table(&[(100, 1), (300, 100), (200, 300)]);
        ports.force_scan().await.unwrap();
        assert_eq!(
            ports.kill_port("a", "w1", 3000).await,
            KillResult::failed(None)
        );
        assert!(fake.killed.lock().unwrap().is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn a_stale_hint_task_leaves_a_newer_one_alone() {
    let (ports, fake) = setup();
    fake.set_table(&[(100, 1)]);
    ports.upsert_session("t1", "w1", Some(100));
    ports.check_output_for_hint("t1", "Listening on port 3000");
    ports.stop();
    ports.check_output_for_hint("t1", "Listening on port 3001");
    let newer = ports.lock().hint.as_ref().map(|(id, _)| *id);
    assert!(newer.is_some());
    tokio::time::sleep(HINT_SCAN_DELAY / 2).await;
    assert_eq!(ports.lock().hint.as_ref().map(|(id, _)| *id), newer);
    tokio::time::sleep(HINT_SCAN_DELAY).await;
    assert!(ports.lock().hint.is_none());
    assert_eq!(
        fake.tables.load(Ordering::SeqCst),
        1,
        "only the newer one scanned"
    );
}

#[tokio::test(start_paused = true)]
async fn an_unregistered_terminal_owns_no_detached_server() {
    let (ports, fake) = setup();
    fake.set_table(&[(100, 1), (300, 1)]);
    fake.env.lock().unwrap().insert(300, "other".into());
    fake.listen(3000, 300, "0.0.0.0", "node");
    ports.upsert_session("t1", "w1", Some(100));
    ports.force_scan().await.unwrap();
    assert!(ports.all_ports().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_port_is_killed_only_while_it_is_still_the_terminal_s() {
    let (ports, fake) = setup();
    fake.set_table(&[(100, 1), (101, 100), (300, 1)]);
    fake.env.lock().unwrap().insert(300, "t1".into());
    fake.listen(3000, 101, "0.0.0.0", "node");
    fake.listen(4000, 300, "0.0.0.0", "vite");
    fake.listen(5000, 100, "0.0.0.0", "zsh");
    ports.upsert_session("t1", "w1", Some(100));
    ports.force_scan().await.unwrap();
    assert_eq!(ports.all_ports().len(), 3);

    assert_eq!(
        ports.kill_port("t1", "w2", 3000).await,
        KillResult::failed(Some("Port does not belong to the requested workspace"))
    );
    assert_eq!(
        ports.kill_port("t1", "w1", 5000).await,
        KillResult::failed(Some("Cannot kill the terminal shell process"))
    );
    assert_eq!(ports.kill_port("t1", "w1", 3000).await, KillResult::ok());
    assert_eq!(
        ports.kill_port("t1", "w1", 4000).await,
        KillResult::ok(),
        "detached"
    );
    assert_eq!(*fake.killed.lock().unwrap(), vec![101, 300]);
    assert_eq!(
        ports.kill_port("t1", "w1", 6000).await,
        KillResult::ok(),
        "not tracked"
    );

    // Gone from the table: already closed by a sibling's kill, nothing is signalled.
    fake.set_table(&[(100, 1), (300, 1)]);
    assert_eq!(ports.kill_port("t1", "w1", 3000).await, KillResult::ok());
    // No longer listening, or another terminal's now, or uninspectable: refused.
    fake.set_table(&[(100, 1), (101, 100), (300, 1)]);
    fake.listening.lock().unwrap().retain(|i| i.port != 3000);
    assert_eq!(
        ports.kill_port("t1", "w1", 3000).await,
        KillResult::failed(None)
    );
    fake.env.lock().unwrap().insert(300, "t2".into());
    assert_eq!(
        ports.kill_port("t1", "w1", 4000).await,
        KillResult::failed(None)
    );
    fake.env.lock().unwrap().insert(300, "t1".into());
    fake.env_fails.store(true, Ordering::SeqCst);
    assert_eq!(
        ports.kill_port("t1", "w1", 4000).await,
        KillResult::failed(None)
    );
    fake.env_fails.store(false, Ordering::SeqCst);
    // Replaced while it was checked.
    let replace = ports.clone();
    *fake.during_env.lock().unwrap() = Some(Box::new(move || {
        replace.unregister_session("t1");
        replace.upsert_session("t1", "w1", Some(100));
    }));
    assert_eq!(
        ports.kill_port("t1", "w1", 4000).await,
        KillResult::failed(None)
    );
    assert_eq!(
        *fake.killed.lock().unwrap(),
        vec![101, 300],
        "nothing more was signalled"
    );
}

#[tokio::test(start_paused = true)]
async fn get_all_labels_the_requested_workspaces() {
    let (ports, fake) = setup();
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(".organon")).unwrap();
    std::fs::write(
        dir.path().join(".organon/ports.json"),
        r#"{"ports":[{"port":3000,"label":"Web"}]}"#,
    )
    .unwrap();
    fake.set_table(&[(100, 1), (200, 1)]);
    fake.listen(3000, 100, "0.0.0.0", "node");
    fake.listen(3001, 100, "0.0.0.0", "node");
    fake.listen(3000, 200, "0.0.0.0", "node");
    ports.upsert_session("t1", "w1", Some(100));
    ports.upsert_session("t2", "w2", Some(200));
    ports.force_scan().await.unwrap();
    let root = dir.path().to_owned();
    let mut got: Vec<_> = ports
        .get_all(&["w1".into()], |w| (w == "w1").then(|| root.clone()))
        .into_iter()
        .map(|p| (p.port.port, p.label))
        .collect();
    got.sort();
    assert_eq!(got, vec![(3000, Some("Web".into())), (3001, None)]);
    let json = serde_json::to_value(&ports.get_all(&["w2".into()], |_| None)[0]).unwrap();
    for key in [
        "port",
        "pid",
        "processName",
        "terminalId",
        "workspaceId",
        "detectedAt",
        "address",
        "label",
    ] {
        assert!(json.get(key).is_some(), "{key} in {json}");
    }
}

/// The real system: this process's own listener, a child's environment and its tree kill.
#[tokio::test]
async fn the_real_system_is_read_and_a_tree_is_killed() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let own = i32::try_from(std::process::id()).unwrap();
    let table = system::read_process_table().await.unwrap();
    assert!(table.iter().any(|e| e.pid == own));
    let found = system::listening_ports(vec![own]).await;
    assert!(
        found.iter().any(|i| i.port == port && i.pid == own),
        "{found:?}"
    );
    assert!(system::listening_ports(vec![99_998]).await.is_empty());

    // macOS hides a platform binary's environment (sh, sleep), so the environment is read from
    // Node, when the tests are given one.
    if let Some(node) = std::env::var_os("TEST_NODE") {
        let mut server = std::process::Command::new(node)
            .args(["-e", "setTimeout(() => {}, 30000)"])
            .env("ORGANON_TERMINAL_ID", "t-real")
            .spawn()
            .unwrap();
        let pid = i32::try_from(server.id()).unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        let ids = system::read_terminal_ids(vec![pid, 99_998]).await.unwrap();
        let _ = server.kill();
        let _ = server.wait();
        assert_eq!(ids[&pid].as_deref(), Some("t-real"));
        assert_eq!(ids[&99_998], None);
    }

    let mut child = std::process::Command::new("/bin/sh")
        .args(["-c", "sleep 30 & wait"])
        .spawn()
        .unwrap();
    let pid = i32::try_from(child.id()).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let table = system::read_process_table().await.unwrap();
    let sleeper = build_process_trees(&table, &[pid])[&pid]
        .iter()
        .copied()
        .find(|p| *p != pid)
        .unwrap();
    assert_eq!(system::tree_kill(pid).await, KillResult::ok());
    let _ = child.wait();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        !crate::pty_daemon::process_tree::is_alive(sleeper),
        "the child went with it"
    );
}
