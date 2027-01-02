//! Sessions against a recording pty, the reaper's plans, and (ignored, needs Node) the whole
//! layer on the real pty daemon in a temporary folder: REST, the WebSocket, adoption by a second
//! host, dispose and the reaper.

use super::lifecycle::Row;
use super::reaper::{self, plan_missing, plan_ports, should_reap};
use super::routes::close_reason;
use super::session::{
    self, Client, Mirror, NewSession, NoMirror, Out, Outbox, Pty, SeqRequest, Session,
    parse_colors, parse_seq,
};
use super::{
    CreateOptions, DaemonSocket, ErrorKind, ExitEvent, Hooks, Launch, LaunchRequest, Terminals,
    shell,
};
use crate::pty_daemon::probe::SessionInfo;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct FakePty {
    log: Mutex<Vec<String>>,
}

impl FakePty {
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }
}

impl Pty for FakePty {
    fn write(&self, bytes: &[u8]) -> anyhow::Result<()> {
        self.log
            .lock()
            .unwrap()
            .push(format!("write {}", String::from_utf8_lossy(bytes)));
        Ok(())
    }
    fn resize(&self, cols: u16, rows: u16) {
        self.log
            .lock()
            .unwrap()
            .push(format!("resize {cols}x{rows}"));
    }
    fn set_colors(&self, colors: &Value, reset: bool) {
        self.log
            .lock()
            .unwrap()
            .push(format!("colors {} {reset}", colors["foreground"]));
    }
    fn close(&self) -> BoxFuture<'static, anyhow::Result<()>> {
        async { Ok(()) }.boxed()
    }
}

struct FocusMirror;
impl Mirror for FocusMirror {
    fn focus_reporting(&self) -> bool {
        true
    }
    fn cursor(&self) -> (u16, u16) {
        (4, 2)
    }
}

fn session_with(mirror: Box<dyn Mirror>, notice: bool) -> (Arc<Session>, Arc<FakePty>) {
    let pty = Arc::new(FakePty::default());
    let session = Session::new(
        NewSession {
            terminal_id: "t1".into(),
            workspace_id: "w1".into(),
            created_at: 1,
            pid: 0,
            cols: 80,
            rows: 24,
            listed: true,
            custom_title: None,
            restored_notice: notice,
            command: false,
            mirror,
            shell: super::shell::Ready::unsupported(),
        },
        pty.clone(),
    );
    (session, pty)
}

fn session() -> (Arc<Session>, Arc<FakePty>) {
    session_with(Box::new(NoMirror), false)
}

fn shell_session(ready: shell::Ready) -> (Arc<Session>, Arc<FakePty>) {
    let pty = Arc::new(FakePty::default());
    let session = Session::new(
        NewSession {
            terminal_id: "t/1".into(),
            workspace_id: "w1".into(),
            created_at: 1,
            pid: 0,
            cols: 80,
            rows: 24,
            listed: true,
            custom_title: None,
            restored_notice: false,
            command: false,
            mirror: Box::new(NoMirror),
            shell: ready,
        },
        pty.clone(),
    );
    (session, pty)
}

/// Waits until the pty saw `count` writes, or a few seconds.
async fn writes(pty: &FakePty, count: usize) -> Vec<String> {
    for _ in 0..100 {
        if pty.log.lock().unwrap().len() >= count {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    pty.take()
}

#[tokio::test]
async fn the_marker_is_taken_out_and_learned_per_shell() {
    let dir = tempfile::tempdir().unwrap();
    let evidence = Arc::new(shell::Evidence::new(Some(dir.path().to_owned())));
    let ready = shell::Ready::new("/bin/zsh", true, false, Some(evidence.clone()));
    assert_eq!(ready.timeout(), Some(shell::READY_TIMEOUT));
    assert_eq!(ready.filter(b"motd\x1b]133"), b"motd");
    assert_eq!(ready.state(), shell::State::Pending);
    assert_eq!(ready.filter(b";A\x07$ "), b"$ ");
    assert_eq!(ready.state(), shell::State::Ready);
    assert_eq!(evidence.get("zsh").as_deref(), Some("delivered"));
    // A later marker is output again: only the first prompt is waited for.
    assert_eq!(ready.filter(b"\x1b]133;A\x07"), b"\x1b]133;A\x07");

    // A profile that painted output but no marker is `missing`: the next wait is the grace.
    let ready = shell::Ready::new("/bin/zsh", true, false, Some(evidence.clone()));
    ready.filter(b"output\x1b]1");
    assert_eq!(
        ready.time_out(),
        b"\x1b]1",
        "a held prefix is output after all"
    );
    assert_eq!(ready.state(), shell::State::TimedOut);
    assert_eq!(evidence.get("zsh").as_deref(), Some("missing"));
    let next = shell::Ready::new("/bin/zsh", true, false, Some(evidence.clone()));
    assert_eq!(next.timeout(), Some(shell::MISSING_MARKER_GRACE));
    // A late marker heals the evidence.
    next.filter(b"x");
    next.time_out();
    assert_eq!(next.filter(b"\x1b]133;A\x07"), b"\x1b]133;A\x07");
    assert_eq!(evidence.get("zsh").as_deref(), Some("delivered"));
    // A shell that printed nothing says nothing about the profile.
    let silent = shell::Ready::new("/bin/bash", true, false, Some(evidence.clone()));
    silent.time_out();
    assert_eq!(evidence.get("bash"), None);
    // Written to disk for the next host.
    let reread = shell::Evidence::new(Some(dir.path().to_owned()));
    assert_eq!(reread.get("zsh").as_deref(), Some("delivered"));

    let adopted = shell::Ready::new("/bin/zsh", true, true, None);
    assert_eq!(
        (adopted.state(), adopted.timeout()),
        (shell::State::Ready, None)
    );
    let plain = shell::Ready::new("/bin/sh", false, false, None);
    assert_eq!(plain.state(), shell::State::Unsupported);
}

#[test]
fn an_echo_is_judged_as_host_service_does() {
    assert_eq!(
        shell::echo_probe("claude --resume"),
        Some("claude --resume".into())
    );
    assert_eq!(shell::echo_probe("ls"), None);
    assert_eq!(shell::echo_probe("\x1b[A claude"), None);
    assert_eq!(shell::echo_probe(&"x".repeat(40)).unwrap().len(), 32);
    let cleaned = shell::strip_echo_decorations(
        b"\x1b]0;t\x07\x1b[1;32m$\x1b[0m da\x1bPq\x1b\\te +%s\r\n\x1b[?2004h",
    );
    assert_eq!(cleaned, "$ date +%s");
    assert_eq!(
        shell::judge_echo("$ date +%s now", "date +%s"),
        shell::Echo::Intact
    );
    assert_eq!(
        shell::judge_echo("date +%s\nate +%s", "date +%s"),
        shell::Echo::Mangled
    );
    assert_eq!(
        shell::judge_echo("$ ate +%s", "date +%s"),
        shell::Echo::Absent
    );
    assert_eq!(shell::unexpected_tail(" --x", "--x y"), "");
    assert_eq!(shell::unexpected_tail("--xy$banner", "--xy"), "$banner");
    assert_eq!(shell::unexpected_tail("other", "--xy"), "other");
}

#[tokio::test]
async fn a_command_waits_for_the_prompt_and_its_enter_comes_apart() {
    let (s, pty) = shell_session(shell::Ready::new("/bin/zsh", true, false, None));
    let dir = tempfile::tempdir().unwrap();
    shell::queue_initial_command(&s, "claude --resume\n", dir.path().to_owned());
    shell::queue_initial_command(&s, "twice", dir.path().to_owned());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(pty.take().is_empty(), "nothing before the prompt");
    s.shell.filter(b"\x1b]133;A\x07");
    assert_eq!(writes(&pty, 1).await, ["write claude --resume"]);
    assert_eq!(
        writes(&pty, 1).await,
        ["write \r"],
        "Enter after its delay, once"
    );

    // A long command is sourced from a file that removes itself.
    let (s, pty) = shell_session(shell::Ready::new("/bin/zsh", false, false, None));
    let long = format!("echo {}", "x".repeat(600));
    shell::queue_initial_command(&s, &long, dir.path().to_owned());
    let typed = writes(&pty, 1).await;
    let staged: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().collect();
    assert_eq!(staged.len(), 1);
    let path = staged[0].path();
    assert!(
        path.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("organon-launch-t_1-")
    );
    assert_eq!(typed, [format!("write . '{}'", path.display())]);
    let script = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        script,
        format!("command rm -f -- '{}'\n{long}\n", path.display())
    );

    // An ended session types nothing.
    let (s, pty) = shell_session(shell::Ready::new("/bin/zsh", true, false, None));
    shell::queue_initial_command(&s, "never", dir.path().to_owned());
    s.shell.cancel();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(pty.take().is_empty());
}

#[tokio::test]
async fn without_a_marker_a_command_is_retyped_until_it_echoes_whole() {
    let dir = tempfile::tempdir().unwrap();
    let (s, pty) = shell_session(shell::Ready::new("/bin/sh", false, false, None));
    shell::queue_initial_command(&s, "claude --go", dir.path().to_owned());
    // Typed once the startup output is quiet.
    s.shell.filter(b"banner");
    assert_eq!(writes(&pty, 1).await, ["write claude --go"]);
    // A startup reader ate the first byte: the rest echoes again, so it is cleared and retyped.
    s.shell.filter(b"claude --go");
    s.shell.filter(b"laude --go");
    assert_eq!(writes(&pty, 2).await, ["write \x15", "write claude --go"]);
    s.shell.filter(b"\r\x1b[K$ claude --go");
    assert_eq!(writes(&pty, 1).await, ["write \r"]);
}

fn drain(outbox: &mut Outbox) -> Vec<Out> {
    let mut out = Vec::new();
    while let Ok(message) = outbox.rx.try_recv() {
        outbox.sent(&message);
        out.push(message);
    }
    out
}

/// JSON messages by type, and the binary frames joined.
fn split(messages: &[Out]) -> (Vec<Value>, Vec<u8>) {
    let mut json = Vec::new();
    let mut bytes = Vec::new();
    for message in messages {
        match message {
            Out::Text(text) => json.push(serde_json::from_str(text).unwrap()),
            Out::Binary(b) => bytes.extend_from_slice(b),
            _ => {}
        }
    }
    (json, bytes)
}

fn of_type<'a>(json: &'a [Value], kind: &str) -> Vec<&'a Value> {
    json.iter().filter(|m| m["type"] == kind).collect()
}

fn attach(session: &Arc<Session>, request: &SeqRequest) -> (Arc<Client>, Outbox) {
    let (client, outbox) = Client::new();
    assert!(session.attach(&client, request, true));
    (client, outbox)
}

#[tokio::test]
async fn a_client_is_caught_up_exactly_from_its_position() {
    let (s, _) = session();
    s.output(b"hello ");
    let (_a, mut first) = attach(&s, &SeqRequest::New);
    let (json, bytes) = split(&drain(&mut first));
    let kinds: Vec<&str> = json.iter().map(|m| m["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["attached", "ping", "title", "synced"]);
    assert_eq!(json[3]["mode"], "tail");
    assert_eq!(json[3]["seq"], 0);
    assert_eq!(bytes, b"hello ");

    s.output(b"world");
    let anchor = SeqRequest::Anchor {
        epoch: s.epoch.clone(),
        seq: 6,
    };
    let (_b, mut second) = attach(&s, &anchor);
    let (json, bytes) = split(&drain(&mut second));
    assert_eq!(of_type(&json, "synced")[0]["mode"], "exact");
    assert_eq!(bytes, b"world");

    // Another epoch, or a position the host never had, cannot be caught up.
    for request in [
        SeqRequest::Anchor {
            epoch: "other".into(),
            seq: 6,
        },
        SeqRequest::Anchor {
            epoch: s.epoch.clone(),
            seq: 99,
        },
        SeqRequest::None,
    ] {
        let (_c, mut third) = attach(&s, &request);
        let (json, bytes) = split(&drain(&mut third));
        let synced = of_type(&json, "synced")[0];
        assert_eq!(
            (synced["mode"].as_str(), synced["seq"].as_u64()),
            (Some("reanchor"), Some(11))
        );
        assert!(bytes.is_empty(), "never dumps bytes into its screen");
    }
}

#[tokio::test]
async fn the_ring_keeps_the_last_two_mib_and_a_size_change_ends_exact_catch_up() {
    let (s, pty) = session();
    let chunk = vec![b'x'; 512 * 1024];
    for _ in 0..5 {
        s.output(&chunk);
    }
    let anchor = |seq| SeqRequest::Anchor {
        epoch: s.epoch.clone(),
        seq,
    };
    let (_a, mut old) = attach(&s, &anchor(0));
    assert_eq!(
        of_type(&split(&drain(&mut old)).0, "synced")[0]["mode"],
        "reanchor"
    );
    let (a, mut fresh) = attach(&s, &SeqRequest::New);
    let (json, bytes) = split(&drain(&mut fresh));
    assert_eq!(of_type(&json, "synced")[0]["seq"], 512 * 1024);
    assert_eq!(bytes.len(), 4 * 512 * 1024);

    let before_resize = 5 * 512 * 1024;
    s.message(&a, r#"{"type":"resize","cols":100,"rows":30}"#);
    assert!(pty.take().contains(&"resize 100x30".to_owned()));
    let (_b, mut late) = attach(&s, &anchor(before_resize));
    assert_eq!(
        of_type(&split(&drain(&mut late)).0, "synced")[0]["mode"],
        "reanchor"
    );
}

#[tokio::test]
async fn the_legacy_buffer_fills_only_while_nobody_is_attached() {
    let (s, _) = session_with(Box::new(NoMirror), true);
    s.output(b"early");
    let (a, mut first) = attach(&s, &SeqRequest::Legacy);
    let (_, bytes) = split(&drain(&mut first));
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("Session Contents Restored") && text.ends_with("early"));
    s.output(b"live");
    assert_eq!(split(&drain(&mut first)).1, b"live");
    s.detach(&a);
    s.output(b"later");
    let (_b, mut second) = attach(&s, &SeqRequest::Legacy);
    let (_, bytes) = split(&drain(&mut second));
    assert_eq!(bytes, b"later", "the notice goes out once");

    let (c, _) = Client::new();
    s.output(b"dropped");
    s.detach(&_b);
    s.output(b"skipped");
    assert!(s.attach(&c, &SeqRequest::Legacy, false));
}

#[tokio::test]
async fn the_size_is_the_smallest_visible_client() {
    let (s, pty) = session();
    let (desk, mut desk_out) = attach(&s, &SeqRequest::New);
    let (phone, mut phone_out) = attach(&s, &SeqRequest::New);
    drain(&mut desk_out);
    drain(&mut phone_out);
    s.message(&desk, r#"{"type":"resize","cols":120,"rows":40}"#);
    s.message(&phone, r#"{"type":"resize","cols":45,"rows":30}"#);
    assert_eq!(s.size(), (45, 30));
    // The phone goes off screen: the desktop gets its width back, and the phone's copy stops
    // matching from here.
    s.message(&phone, r#"{"type":"visible","visible":false}"#);
    assert_eq!(s.size(), (120, 40));
    let sizes = of_type(&split(&drain(&mut desk_out)).0, "size").len();
    assert!(sizes >= 2);
    drain(&mut phone_out);
    s.output(b"wide");
    assert!(
        split(&drain(&mut phone_out)).1.is_empty(),
        "withheld from a hidden client"
    );
    assert_eq!(split(&drain(&mut desk_out)).1, b"wide");
    pty.take();
    s.message(&phone, r#"{"type":"visible","visible":true}"#);
    let (json, _) = split(&drain(&mut phone_out));
    assert_eq!(of_type(&json, "synced")[0]["mode"], "reanchor");
    assert_eq!(s.size(), (45, 30));
    // Leaving hands the size back.
    s.detach(&phone);
    assert_eq!(s.size(), (120, 40));
    assert!(pty.take().contains(&"resize 120x40".to_owned()));
}

#[tokio::test]
async fn a_client_that_stops_reading_is_dropped_past_eight_mib() {
    let (s, _) = session();
    let (stalled, _never_read) = attach(&s, &SeqRequest::Legacy);
    let (_ok, mut reading) = attach(&s, &SeqRequest::Legacy);
    let chunk = vec![b'y'; 1024 * 1024];
    for _ in 0..10 {
        s.output(&chunk);
        drain(&mut reading);
    }
    assert!(!stalled.is_open());
    assert!(s.summary().attached, "the reading client stays");
}

#[tokio::test]
async fn a_silent_client_is_dropped_only_after_it_answered_once() {
    let (s, _) = session();
    let (talker, mut talker_out) = attach(&s, &SeqRequest::New);
    let (quiet, _quiet_out) = attach(&s, &SeqRequest::New);
    let (hidden, _hidden_out) = attach(&s, &SeqRequest::New);
    s.message(&talker, r#"{"type":"pong"}"#);
    s.message(&hidden, r#"{"type":"pong"}"#);
    s.message(&hidden, r#"{"type":"visible","visible":false}"#);
    for _ in 0..3 {
        s.sweep();
    }
    assert!(!talker.is_open(), "answered once, then missed two");
    assert!(drain(&mut talker_out).contains(&Out::Terminate));
    // The connection is cut at once, not left to a peer that stopped answering.
    tokio::time::timeout(Duration::from_millis(10), talker.cut.notified())
        .await
        .expect("terminate cuts the connection");
    assert!(quiet.is_open(), "never answers, never dropped");
    assert!(hidden.is_open(), "off screen: silence expected");
}

#[tokio::test]
async fn the_first_client_s_colors_apply_and_focus_is_the_aggregate() {
    let (s, pty) = session_with(Box::new(FocusMirror), false);
    let (a, _ao) = attach(&s, &SeqRequest::New);
    let (b, _bo) = attach(&s, &SeqRequest::New);
    let colors = |fg: &str| {
        json!({"type":"colors","colors":{"foreground":fg,"background":"#000000","cursor":"#ffffff"},
            "resetOverrides":true})
        .to_string()
    };
    s.message(&b, &colors("#bbbbbb"));
    s.message(&a, &colors("#aaaaaa"));
    s.message(&a, r#"{"type":"colors","colors":{"foreground":"red"}}"#);
    assert_eq!(
        pty.take(),
        ["colors \"#bbbbbb\" true"],
        "b sent first: b owns"
    );
    s.detach(&b);
    assert_eq!(pty.take(), ["colors \"#aaaaaa\" true"]);

    s.message(&a, r#"{"type":"focus","focused":true}"#);
    s.message(&a, r#"{"type":"focus","focused":false}"#);
    assert_eq!(pty.take(), ["write \u{1b}[I", "write \u{1b}[O"]);
    s.message(&a, r#"{"type":"input","data":"ls\r"}"#);
    assert_eq!(pty.take(), ["write ls\r"]);
}

#[tokio::test]
async fn titles_are_broadcast_and_a_name_wins() {
    let (s, _) = session();
    let (_a, mut out) = attach(&s, &SeqRequest::New);
    drain(&mut out);
    s.output(b"\x1b]0;vim\x07");
    assert_eq!(
        of_type(&split(&drain(&mut out)).0, "title")[0]["title"],
        "vim"
    );
    s.rename(Some("Server".into()));
    s.output(b"\x1b]0;zsh\x07");
    let titles: Vec<Value> = of_type(&split(&drain(&mut out)).0, "title")
        .into_iter()
        .cloned()
        .collect();
    assert_eq!(titles, [json!({"type":"title","title":"Server"})]);
    s.rename(None);
    assert_eq!(s.summary().title.as_deref(), Some("zsh"));
}

#[tokio::test]
async fn a_cursor_query_is_answered_only_while_nobody_is_attached() {
    let (s, pty) = session_with(Box::new(FocusMirror), false);
    s.output(b"\x1b[");
    s.output(b"6n");
    assert_eq!(pty.take(), ["write \u{1b}[3;5R"]);
    let (_a, _o) = attach(&s, &SeqRequest::New);
    s.output(b"\x1b[6n");
    assert!(pty.take().is_empty());
}

#[tokio::test]
async fn exit_is_told_to_attached_and_later_clients() {
    let (s, _) = session();
    let (a, mut out) = attach(&s, &SeqRequest::New);
    drain(&mut out);
    s.exit(3, 0);
    assert_eq!(
        of_type(&split(&drain(&mut out)).0, "exit")[0]["exitCode"],
        3
    );
    s.message(&a, r#"{"type":"input","data":"x"}"#);
    let (_b, mut late) = attach(&s, &SeqRequest::New);
    assert_eq!(of_type(&split(&drain(&mut late)).0, "exit").len(), 1);
    assert_eq!(
        s.message(&a, r#"{"type":"dispose"}"#),
        session::Followup::Dispose
    );
    s.message(&a, "not json");
    assert!(of_type(&split(&drain(&mut out)).0, "error").len() == 1);
}

#[test]
fn requests_are_parsed_as_host_service_does() {
    assert_eq!(parse_seq(None), SeqRequest::Legacy);
    assert_eq!(parse_seq(Some("new")), SeqRequest::New);
    assert_eq!(
        parse_seq(Some("ab:12")),
        SeqRequest::Anchor {
            epoch: "ab".into(),
            seq: 12
        }
    );
    assert_eq!(
        parse_seq(Some("ab:")),
        SeqRequest::Anchor {
            epoch: "ab".into(),
            seq: 0
        }
    );
    for bad in ["", ":5", "ab:-1", "ab:x"] {
        assert_eq!(parse_seq(Some(bad)), SeqRequest::None, "{bad}");
    }
    assert_eq!(session::dimension(Some(&json!(10)), 20, 120), 20);
    assert_eq!(session::dimension(Some(&json!(99.7)), 20, 120), 99);
    assert_eq!(session::dimension(Some(&json!("80")), 20, 120), 120);
    let ok = json!({"foreground":"#AABBCC","background":"#000000","cursor":"#ffffff","extra":1});
    assert_eq!(parse_colors(&ok).unwrap().as_object().unwrap().len(), 3);
    assert!(
        parse_colors(&json!({"foreground":"#fff","background":"#000000","cursor":"#ffffff"}))
            .is_none()
    );
    assert!(parse_colors(&json!({"foreground":"#ffffff","background":"#000000","cursor":"#ffffff","ansi":["#000000"]})).is_none());
    let long = "é".repeat(100);
    let cut = close_reason(&long);
    assert!(cut.len() <= 123 && cut.ends_with("..."));
}

fn row(status: &str, workspace: Option<&str>, dispose: Option<i64>, created: i64) -> Row {
    Row {
        status: status.into(),
        origin_workspace_id: workspace.map(str::to_owned),
        dispose_requested_at: dispose,
        created_at: Some(created),
        custom_title: None,
    }
}

fn info(id: &str, pid: i64) -> SessionInfo {
    serde_json::from_value(json!({"id":id,"pid":pid,"cols":80,"rows":24,"alive":true})).unwrap()
}

#[test]
fn the_reaper_s_plans_match_host_service() {
    let rows = HashMap::from([
        ("alive".to_owned(), row("active", Some("w"), None, 0)),
        ("lost".to_owned(), row("active", Some("w"), None, 0)),
        ("killed".to_owned(), row("active", Some("w"), Some(5), 0)),
        ("young".to_owned(), row("active", Some("w"), None, 990_000)),
        ("live".to_owned(), row("active", Some("w"), None, 0)),
        ("exited".to_owned(), row("exited", Some("w"), None, 0)),
    ]);
    let alive = HashSet::from(["alive".to_owned()]);
    let (recoverable, disposed) = plan_missing(
        &alive,
        &rows,
        |id| id == "live",
        1_000_000,
        reaper::STALE_ACTIVE_GRACE_MS,
    );
    assert_eq!(
        (recoverable, disposed),
        (vec!["lost".to_owned()], vec!["killed".to_owned()])
    );

    assert!(!should_reap(&row("active", Some("w"), None, 0)));
    assert!(should_reap(&row("active", None, None, 0)));
    assert!(should_reap(&row("active", Some("w"), Some(1), 0)));
    assert!(should_reap(&row("exited", Some("w"), None, 0)));

    let live = [
        info("alive", 10),
        info("live", 11),
        info("rowless", 12),
        info("watched", 13),
    ];
    let mut rows = rows;
    rows.insert("watched".into(), row("active", Some("w"), None, 0));
    let plan = plan_ports(
        &live,
        &rows,
        &["watched".into(), "gone".into(), "live".into()],
        |id| id == "live",
    );
    assert_eq!(plan.register, [("alive".to_owned(), "w".to_owned(), 10)]);
    assert_eq!(plan.unregister, ["gone".to_owned()]);
}

#[derive(Default)]
struct TestHooks {
    exits: Mutex<Vec<ExitEvent>>,
    ports: Mutex<HashSet<String>>,
    lost: Mutex<Vec<String>>,
    /// Where long initial commands are staged, instead of the system's temporary folder.
    staging: Mutex<Option<PathBuf>>,
}

impl Hooks for TestHooks {
    fn launch(&self, _request: LaunchRequest) -> BoxFuture<'static, anyhow::Result<Launch>> {
        async {
            let mut env = serde_json::Map::new();
            env.insert("PS1".into(), "$ ".into());
            env.insert("PATH".into(), "/usr/bin:/bin".into());
            Ok(Launch {
                shell: "/bin/sh".into(),
                argv: Vec::new(),
                env,
                ready_marker: false,
            })
        }
        .boxed()
    }
    fn launch_dir(&self) -> PathBuf {
        self.staging
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(std::env::temp_dir)
    }
    fn watch_ports(&self, terminal: &str, _workspace: &str, _pid: i64) {
        self.ports.lock().unwrap().insert(terminal.to_owned());
    }
    fn forget_ports(&self, terminal: &str) {
        self.ports.lock().unwrap().remove(terminal);
    }
    fn watched_ports(&self) -> Vec<String> {
        self.ports.lock().unwrap().iter().cloned().collect()
    }
    fn exited(&self, event: &ExitEvent) {
        self.exits.lock().unwrap().push(event.clone());
    }
    fn daemon_lost(&self, terminals: Vec<String>) {
        self.lost.lock().unwrap().extend(terminals);
    }
}

struct Host {
    _dir: tempfile::TempDir,
    db: PathBuf,
    worktree: PathBuf,
}

fn host() -> Host {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("host.db");
    let migrations = Path::new(env!("CARGO_MANIFEST_DIR")).join("host-migrations");
    crate::migrate::migrate(&db, &migrations, None, 1).unwrap();
    let worktree = dir.path().join("work");
    std::fs::create_dir(&worktree).unwrap();
    let conn = crate::db::open_read_write(&db).unwrap();
    conn.execute(
        "insert into workspaces (id, worktree_path, branch, name, type, created_at)
         values ('w1', ?1, 'main', 'w1', 'worktree', 1)",
        [worktree.display().to_string()],
    )
    .unwrap();
    Host {
        _dir: dir,
        db,
        worktree,
    }
}

impl Host {
    fn sql<T: rusqlite::types::FromSql>(&self, sql: &str) -> T {
        crate::db::open_read_write(&self.db)
            .unwrap()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }

    fn exec(&self, sql: &str) {
        crate::db::open_read_write(&self.db)
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }
}

#[tokio::test]
async fn without_a_workspace_or_a_daemon_creation_fails_as_host_service_does() {
    let h = host();
    let socket = h._dir.path().join("none.sock");
    let terminals = Terminals::new(
        h.db.clone(),
        DaemonSocket::Fixed(socket),
        Arc::new(TestHooks::default()),
    );
    let missing = terminals
        .create(CreateOptions::new("t1", "nope"))
        .await
        .err()
        .unwrap();
    assert_eq!(missing.kind, ErrorKind::WorkspaceNotFound);
    let down = terminals
        .create(CreateOptions::new("t1", "w1"))
        .await
        .err()
        .unwrap();
    assert_eq!(
        (down.kind, down.transient),
        (ErrorKind::DaemonUnavailable, true)
    );
    h.exec("insert into terminal_sessions (id, origin_workspace_id, status, created_at) values ('t2', 'w1', 'exited', 1)");
    let ended = terminals
        .create(CreateOptions::new("t2", "w1"))
        .await
        .err()
        .unwrap();
    assert_eq!(ended.kind, ErrorKind::SessionExited);
    let other = terminals
        .create(CreateOptions::new("t2", "w9"))
        .await
        .err()
        .unwrap();
    assert_eq!(other.kind, ErrorKind::SessionWrongWorkspace);
    // Nothing to close without a daemon, but the intent to kill is kept for the reaper.
    let result = terminals.dispose_and_wait("t3").await;
    assert!(!result.daemon_close_succeeded);
    let stamp: Option<i64> =
        h.sql("select dispose_requested_at from terminal_sessions where id = 't3'");
    assert!(stamp.is_some());
    let _ = h.worktree;
}

// ---- the real daemon ----

struct Daemon {
    child: std::process::Child,
    socket: PathBuf,
    _dir: tempfile::TempDir,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

async fn daemon() -> Daemon {
    let dir = tempfile::Builder::new()
        .prefix("t")
        .tempdir_in("/tmp")
        .unwrap();
    let socket = dir.path().join("d.sock");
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
    Daemon {
        child,
        socket,
        _dir: dir,
    }
}

async fn serve(terminals: Arc<Terminals>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, super::routes::router(terminals))
            .await
            .unwrap();
    });
    address.to_string()
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Reads until `done` says so; JSON messages and the output text so far.
async fn read_until(
    ws: &mut Socket,
    done: impl Fn(&[Value], &str) -> bool,
) -> (Vec<Value>, String) {
    use futures_util::StreamExt;
    let (mut json, mut text) = (Vec::new(), String::new());
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !done(&json, &text) {
        let next = tokio::time::timeout_at(deadline, ws.next())
            .await
            .expect("timed out")
            .unwrap()
            .unwrap();
        match next {
            tokio_tungstenite::tungstenite::Message::Text(t) => {
                json.push(serde_json::from_str(&t).unwrap())
            }
            tokio_tungstenite::tungstenite::Message::Binary(b) => {
                text.push_str(&String::from_utf8_lossy(&b))
            }
            tokio_tungstenite::tungstenite::Message::Close(_) => break,
            _ => {}
        }
    }
    (json, text)
}

async fn send(ws: &mut Socket, message: Value) {
    use futures_util::SinkExt;
    ws.send(tokio_tungstenite::tungstenite::Message::text(
        message.to_string(),
    ))
    .await
    .unwrap();
}

#[tokio::test]
#[ignore]
async fn the_real_daemon_serves_attaches_survives_a_host_restart_and_is_reaped() {
    let h = host();
    let d = daemon().await;
    let hooks = Arc::new(TestHooks::default());
    let first = Terminals::new(
        h.db.clone(),
        DaemonSocket::Fixed(d.socket.clone()),
        hooks.clone(),
    );
    let address = serve(first.clone()).await;
    let http = reqwest::Client::new();

    // REST create, then a seq attach that sees the shell answer.
    let created: Value = http
        .post(format!("http://{address}/terminal/sessions"))
        .header("content-type", "application/json")
        .body(json!({"terminalId":"t1","workspaceId":"w1","cols":90,"rows":30}).to_string())
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .map(|b| serde_json::from_slice(&b).unwrap())
        .unwrap();
    assert_eq!(created, json!({"terminalId":"t1","status":"active"}));
    assert!(hooks.ports.lock().unwrap().contains("t1"));
    let (mut ws, _) = tokio_tungstenite::connect_async(format!(
        "ws://{address}/terminal/t1?workspaceId=w1&seq=new"
    ))
    .await
    .unwrap();
    let (json, _) = read_until(&mut ws, |j, _| j.iter().any(|m| m["type"] == "synced")).await;
    assert_eq!(json[0], json!({"type":"attached","terminalId":"t1"}));
    let synced = of_type(&json, "synced")[0].clone();
    send(
        &mut ws,
        json!({"type":"input","data":"echo mark-$((40+2))\n"}),
    )
    .await;
    let (_, text) = read_until(&mut ws, |_, t| t.contains("mark-42")).await;
    assert!(text.contains("mark-42"));
    let attached: Option<i64> =
        h.sql("select last_attached_at from terminal_sessions where id = 't1'");
    assert!(attached.is_some());

    // Create on attach, for a pane added first.
    let (mut pane, _) = tokio_tungstenite::connect_async(format!(
        "ws://{address}/terminal/t2?workspaceId=w1&create=1&seq=new"
    ))
    .await
    .unwrap();
    read_until(&mut pane, |j, _| j.iter().any(|m| m["type"] == "synced")).await;
    let listed: Value = http
        .get(format!("http://{address}/terminal/sessions?workspaceId=w1"))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .map(|b| serde_json::from_slice(&b).unwrap())
        .unwrap();
    assert_eq!(listed["sessions"].as_array().unwrap().len(), 2);
    drop(pane);

    // A message sent through the headless path lands in the shell.
    first
        .write_message("t1", "w1", "echo via-$((1+1))", true)
        .await
        .unwrap();
    read_until(&mut ws, |_, t| t.contains("via-2")).await;
    drop(ws);

    // The mirror saw it: the snapshot shows the screen, the transcript replays the stream.
    let snapshot = first.snapshot("t1", "w1", None).await.unwrap();
    assert!(snapshot.text.contains("via-2"), "{snapshot:?}");
    let transcript = first.transcript("t1", "w1", Some(2000)).await.unwrap();
    assert_eq!(transcript.source, "stream");
    assert!(transcript.text.contains("via-2"), "{transcript:?}");
    assert!(transcript.stream_bytes > 0);

    // Initial commands: /bin/sh prints no marker, so each is typed once the shell is quiet and
    // its echo checked; a long one is sourced from a staged file that removes itself.
    let staging = tempfile::tempdir().unwrap();
    *hooks.staging.lock().unwrap() = Some(staging.path().to_owned());
    for (id, command, shows) in [
        ("t8", "echo started-$((1+1))".to_owned(), "started-2"),
        (
            "t9",
            format!("echo long-$((2+3)) # {}", "x".repeat(600)),
            "long-5",
        ),
    ] {
        let mut opts = CreateOptions::new(id, "w1");
        opts.initial_command = Some(command);
        first.create(opts).await.unwrap();
        let (mut pane, _) = tokio_tungstenite::connect_async(format!(
            "ws://{address}/terminal/{id}?workspaceId=w1"
        ))
        .await
        .unwrap();
        read_until(&mut pane, |_, t| t.contains(shows)).await;
        drop(pane);
        first.dispose_and_wait(id).await;
    }
    assert_eq!(
        std::fs::read_dir(staging.path()).unwrap().count(),
        0,
        "the staged script removed itself"
    );

    // A second host (after a restart) adopts both from the daemon, and catches the old client up.
    let second = Terminals::new(
        h.db.clone(),
        DaemonSocket::Fixed(d.socket.clone()),
        hooks.clone(),
    );
    let address2 = serve(second.clone()).await;
    let live = second.list_live(Some("w1")).await;
    assert_eq!(live.len(), 2, "listed before anything attaches");
    let (mut back, _) = tokio_tungstenite::connect_async(format!(
        "ws://{address2}/terminal/t1?workspaceId=w1&seq={}:{}",
        synced["epoch"].as_str().unwrap(),
        synced["seq"]
    ))
    .await
    .unwrap();
    let (json, _) = read_until(&mut back, |j, _| j.iter().any(|m| m["type"] == "synced")).await;
    assert_eq!(
        of_type(&json, "synced")[0]["mode"],
        "reanchor",
        "a new host is a new epoch"
    );
    send(
        &mut back,
        json!({"type":"input","data":"echo again-$((2+3))\n"}),
    )
    .await;
    read_until(&mut back, |_, t| t.contains("again-5")).await;
    let adopted = second.snapshot("t1", "w1", Some(3)).await.unwrap();
    assert!(adopted.text.contains("again-5"), "{adopted:?}");
    let resources = second.resource_sessions().await;
    assert_eq!(resources.len(), 2);

    // Exit is told to the client and recorded.
    send(&mut back, json!({"type":"input","data":"exit 7\n"})).await;
    let (json, _) = read_until(&mut back, |j, _| j.iter().any(|m| m["type"] == "exit")).await;
    assert_eq!(of_type(&json, "exit")[0]["exitCode"], 7);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let status: String = h.sql("select status from terminal_sessions where id = 't1'");
    assert_eq!(status, "exited");
    assert!(
        hooks
            .exits
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.terminal_id == "t1" && e.exit_code == 7)
    );

    // A rowless daemon session is reaped on the second pass only.
    let first_daemon = second.daemon().await.unwrap();
    first_daemon
        .open(
            "orphan",
            json!({"shell":"/bin/sh","argv":[],"cwd":"/tmp","cols":80,"rows":24,"env":{}}),
        )
        .await
        .unwrap();
    let reaper = reaper::Reaper::new(second.clone());
    assert_eq!(reaper.pass(true).await.unwrap(), (0, 0));
    assert_eq!(reaper.pass(true).await.unwrap(), (1, 0));
    let alive: Vec<String> = first_daemon
        .list()
        .await
        .unwrap()
        .into_iter()
        .filter(|s| s.alive)
        .map(|s| s.id)
        .collect();
    assert_eq!(alive, ["t2"]);

    // REST dispose ends the shell and marks the row.
    let disposed = http
        .delete(format!("http://{address2}/terminal/sessions/t2"))
        .send()
        .await
        .unwrap();
    assert_eq!(disposed.status(), 404, "this host never had t2 in memory");
    let result = second.dispose_and_wait("t2").await;
    assert!(result.daemon_close_succeeded);
    let status: String = h.sql("select status from terminal_sessions where id = 't2'");
    assert_eq!(status, "disposed");

    // A lost daemon closes the clients so they reconnect.
    let (mut third, _) = tokio_tungstenite::connect_async(format!(
        "ws://{address2}/terminal/t3?workspaceId=w1&create=1&seq=new"
    ))
    .await
    .unwrap();
    read_until(&mut third, |j, _| j.iter().any(|m| m["type"] == "synced")).await;
    drop(d);
    read_until(&mut third, |_, _| false).await;
    assert!(hooks.lost.lock().unwrap().contains(&"t3".to_owned()));
    assert!(second.session("t3").is_none());
}

// ---- command sessions (phase 33) ----

#[test]
fn command_sessions_start_in_the_folder_asked_for_or_home() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let file = dir.path().join("file");
    std::fs::write(&file, "").unwrap();
    let cwd = |requested: Option<&str>| super::command_cwd(requested, &home);
    assert_eq!(cwd(dir.path().to_str()), dir.path());
    assert_eq!(cwd(None), home);
    assert_eq!(cwd(Some("relative/dir")), home);
    assert_eq!(cwd(file.to_str()), home, "a file is not a folder");
    assert_eq!(cwd(dir.path().join("gone").to_str()), home);
}

async fn attach_command(address: &str, id: &str, relayed: bool) -> Socket {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut request = format!("ws://{address}/terminal/{id}")
        .into_client_request()
        .unwrap();
    if relayed {
        request
            .headers_mut()
            .insert("x-organon-relayed", "1".parse().unwrap());
    }
    tokio_tungstenite::connect_async(request).await.unwrap().0
}

/// Waits until the daemon no longer lists `id` as alive.
async fn gone_from_daemon(terminals: &Arc<Terminals>, id: &str) -> bool {
    let daemon = terminals.daemon().await.unwrap();
    for _ in 0..100 {
        let list = daemon.list().await.unwrap();
        if !list.iter().any(|s| s.id == id && s.alive) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

#[tokio::test]
async fn command_sessions_run_without_a_workspace_and_tell_the_exit_code() {
    let h = host();
    let d = daemon().await;
    let hooks = Arc::new(TestHooks::default());
    let terminals = Terminals::new(
        h.db.clone(),
        DaemonSocket::Fixed(d.socket.clone()),
        hooks.clone(),
    );
    let address = serve(terminals.clone()).await;

    // The folder asked for is not there: the command starts at home.
    let opts = CreateOptions::command(
        "cmd-c1",
        Some("echo ran-$((1+1)) in \"$(pwd)\"; exit 3".into()),
        Some("/nonexistent-folder".into()),
    );
    let session = terminals.create(opts).await.unwrap();
    assert!(session.command);
    let rows: i64 = h.sql("select count(*) from terminal_sessions");
    assert_eq!(rows, 0, "a command session has no row");
    assert!(terminals.list(None, true).is_empty(), "nor is it listed");

    let mut ws = attach_command(&address, "cmd-c1", false).await;
    let (json, text) = read_until(&mut ws, |j, _| j.iter().any(|m| m["type"] == "exit")).await;
    assert_eq!(of_type(&json, "exit")[0]["exitCode"], 3, "{json:?}");
    let home = std::env::var("HOME").unwrap();
    assert!(text.contains(&format!("ran-2 in {home}")), "{text:?}");
    assert!(
        hooks.exits.lock().unwrap().is_empty(),
        "no workspace lifecycle"
    );
    assert!(hooks.ports.lock().unwrap().is_empty(), "no port scan");

    // The folder asked for, when it is one.
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().canonicalize().unwrap();
    let opts = CreateOptions::command(
        "cmd-c2",
        Some("pwd -P".into()),
        Some(folder.display().to_string()),
    );
    terminals.create(opts).await.unwrap();
    let mut ws2 = attach_command(&address, "cmd-c2", false).await;
    let (json, text) = read_until(&mut ws2, |j, _| j.iter().any(|m| m["type"] == "exit")).await;
    assert_eq!(of_type(&json, "exit")[0]["exitCode"], 0);
    assert!(text.contains(&folder.display().to_string()), "{text:?}");

    // The last client gone takes the ended session with it.
    drop(ws);
    drop(ws2);
    for _ in 0..100 {
        if terminals.session("cmd-c1").is_none() && terminals.session("cmd-c2").is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(terminals.session("cmd-c1").is_none() && terminals.session("cmd-c2").is_none());
    let rows: i64 = h.sql("select count(*) from terminal_sessions");
    assert_eq!(rows, 0, "a dispose leaves no row either");

    // A workspace id is not a command session's, and a command id is not a workspace's.
    let refused = terminals
        .create(CreateOptions::command("t1", None, None))
        .await
        .err()
        .unwrap();
    assert_eq!(refused.kind, ErrorKind::SessionWrongWorkspace, "no prefix");
    let workspace_terminal = terminals
        .create(CreateOptions::new("cmd-w", "w1"))
        .await
        .unwrap();
    let refused = terminals
        .create(CreateOptions::command("cmd-w", None, None))
        .await
        .err()
        .unwrap();
    assert_eq!(refused.kind, ErrorKind::SessionWrongWorkspace);
    terminals
        .dispose_and_wait(&workspace_terminal.terminal_id)
        .await;

    // A live daemon session this host does not hold yet (a workspace terminal after a host
    // restart) is never adopted: its socket close would kill it.
    let daemon = terminals.daemon().await.unwrap();
    daemon
        .open(
            "cmd-live",
            json!({"shell":"/bin/sh","argv":["-c","sleep 30"],"cwd":"/tmp","cols":80,"rows":24,"env":{}}),
        )
        .await
        .unwrap();
    let refused = terminals
        .create(CreateOptions::command("cmd-live", None, None))
        .await
        .err()
        .unwrap();
    assert!(refused.error.contains("already exists"), "{refused:?}");
    assert!(terminals.session("cmd-live").is_none());
    let alive = daemon.list().await.unwrap();
    assert!(alive.iter().any(|s| s.id == "cmd-live" && s.alive));
    daemon.close("cmd-live", "SIGKILL").await.unwrap();
}

#[tokio::test]
async fn command_sessions_nothing_attaches_to_and_those_a_crash_left_are_killed() {
    let h = host();
    let d = daemon().await;
    let terminals = Terminals::new(
        h.db.clone(),
        DaemonSocket::Fixed(d.socket.clone()),
        Arc::new(TestHooks::default()),
    );
    terminals.set_command_attach_timeout(Duration::from_millis(200));
    terminals
        .create(CreateOptions::command(
            "cmd-n",
            Some("sleep 30".into()),
            None,
        ))
        .await
        .unwrap();
    assert!(gone_from_daemon(&terminals, "cmd-n").await);
    assert!(terminals.session("cmd-n").is_none());

    // One a crashed host left in the daemon goes on the reaper's first pass.
    let daemon = terminals.daemon().await.unwrap();
    daemon
        .open(
            "cmd-left",
            json!({"shell":"/bin/sh","argv":["-c","sleep 30"],"cwd":"/tmp","cols":80,"rows":24,"env":{}}),
        )
        .await
        .unwrap();
    let reaper = reaper::Reaper::new(terminals.clone());
    assert_eq!(reaper.pass(true).await.unwrap(), (1, 0));
    assert!(gone_from_daemon(&terminals, "cmd-left").await);
}

#[tokio::test]
async fn command_sessions_are_killed_by_kill_detach_and_host_stop_and_spared_by_the_reaper() {
    let h = host();
    let d = daemon().await;
    let terminals = Terminals::new(
        h.db.clone(),
        DaemonSocket::Fixed(d.socket.clone()),
        Arc::new(TestHooks::default()),
    );
    let address = serve(terminals.clone()).await;

    // Kill: a login shell without a command, ended on request.
    terminals
        .create(CreateOptions::command("cmd-k1", None, None))
        .await
        .unwrap();
    let result = terminals.dispose_and_wait("cmd-k1").await;
    assert!(result.daemon_close_succeeded);
    assert!(terminals.session("cmd-k1").is_none());
    assert!(gone_from_daemon(&terminals, "cmd-k1").await);

    // The reaper leaves a running one alone, though it has no row.
    terminals
        .create(CreateOptions::command(
            "cmd-k2",
            Some("sleep 30".into()),
            None,
        ))
        .await
        .unwrap();
    let reaper = reaper::Reaper::new(terminals.clone());
    assert_eq!(reaper.pass(true).await.unwrap(), (0, 0));
    assert_eq!(reaper.pass(true).await.unwrap(), (0, 0));
    assert!(terminals.is_live("cmd-k2"));

    // Detach: the last socket to close kills it.
    let mut ws = attach_command(&address, "cmd-k2", false).await;
    read_until(&mut ws, |j, _| j.iter().any(|m| m["type"] == "attached")).await;
    drop(ws);
    assert!(gone_from_daemon(&terminals, "cmd-k2").await);
    assert!(terminals.session("cmd-k2").is_none());

    // A caller through the relay is refused, and its socket does not end the session.
    terminals
        .create(CreateOptions::command(
            "cmd-k3",
            Some("sleep 30".into()),
            None,
        ))
        .await
        .unwrap();
    let mut relayed = attach_command(&address, "cmd-k3", true).await;
    let (json, _) = read_until(&mut relayed, |j, _| j.iter().any(|m| m["type"] == "error")).await;
    assert_eq!(
        of_type(&json, "error")[0]["message"],
        super::routes::COMMAND_RELAYED
    );
    drop(relayed);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(terminals.is_live("cmd-k3"));

    // Host stop: every command session goes, a workspace terminal stays.
    terminals
        .create(CreateOptions::new("t1", "w1"))
        .await
        .unwrap();
    terminals.close_command_sessions().await;
    assert!(gone_from_daemon(&terminals, "cmd-k3").await);
    assert!(terminals.is_live("t1"));
    terminals.dispose_and_wait("t1").await;
}
