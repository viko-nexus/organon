//! `terminals attach` and `browser cdp` of the built binary against the golden rig. Attach runs
//! on a real pseudo-terminal against the rig's scripted terminal socket (tests/common): raw mode,
//! input, resize, detach, and the terminal restored on every way out.

mod common;

use std::fs::File;
use std::io::{Read, Write};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{Rig, WORKSPACE};
use rustix::fs::{Mode, OFlags};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{LocalModes, Termios, Winsize, tcgetattr, tcsetwinsize};
use serde_json::{Value, json};

const ENTER_SCREEN: &str = "\x1b[?1049h\x1b[H";
const RESTORE_SCREEN: &str = "\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[?1004l\x1b[<u\x1b[>4;0m\x1b[?25h\x1b[0 q\x1b[?1049l";

/// A pseudo-terminal for the child's stdin and stdout, with everything it prints collected.
struct Pty {
    master: File,
    slave: File,
    out: Arc<Mutex<Vec<u8>>>,
    before: Termios,
}

impl Pty {
    fn new() -> Self {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let name = ptsname(&master, Vec::new()).unwrap();
        let slave = rustix::fs::open(
            name.as_c_str(),
            OFlags::RDWR | OFlags::NOCTTY,
            Mode::empty(),
        )
        .unwrap();
        let slave = File::from(slave);
        tcsetwinsize(&slave, size(100, 30)).unwrap();
        let master = File::from(master);
        let out = Arc::new(Mutex::new(Vec::new()));
        let (mut reader, sink) = (master.try_clone().unwrap(), out.clone());
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(read @ 1..) = reader.read(&mut buffer) {
                sink.lock().unwrap().extend_from_slice(&buffer[..read]);
            }
        });
        let before = tcgetattr(&slave).unwrap();
        Self {
            master,
            slave,
            out,
            before,
        }
    }

    fn spawn(&self, rig: &Rig, argv: &[&str], extra: &[(&str, &str)]) -> Child {
        rig.command(argv)
            .envs(extra.iter().copied())
            .stdin(Stdio::from(self.slave.try_clone().unwrap()))
            .stdout(Stdio::from(self.slave.try_clone().unwrap()))
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }

    fn out(&self) -> String {
        // Raw mode keeps output processing (ONLCR), as Node's does: the host's `\r\n` arrives as
        // `\r\r\n`.
        String::from_utf8_lossy(&self.out.lock().unwrap())
            .replace("\r\r\n", "\n")
            .replace("\r\n", "\n")
    }

    fn wait_for(&self, needle: &str) {
        let started = Instant::now();
        while !self.out().contains(needle) {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "no {needle:?} in {:?}",
                self.out()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn type_in(&mut self, bytes: &str) {
        self.master.write_all(bytes.as_bytes()).unwrap();
    }

    fn raw(&self) -> bool {
        !tcgetattr(&self.slave)
            .unwrap()
            .local_modes
            .contains(LocalModes::ICANON)
    }

    fn assert_restored(&self) {
        let now = tcgetattr(&self.slave).unwrap();
        assert_eq!(
            (
                now.input_modes,
                now.output_modes,
                now.control_modes,
                now.local_modes
            ),
            (
                self.before.input_modes,
                self.before.output_modes,
                self.before.control_modes,
                self.before.local_modes
            )
        );
    }
}

fn size(cols: u16, rows: u16) -> Winsize {
    Winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

fn finish(child: Child) -> (Option<i32>, String) {
    let out = child.wait_with_output().unwrap();
    (out.status.code(), String::from_utf8(out.stderr).unwrap())
}

fn attach(terminal: &str) -> Vec<&str> {
    vec![
        "terminals",
        "attach",
        "--workspace",
        WORKSPACE,
        "--terminal",
        terminal,
    ]
}

fn kill(child: &Child, signal: &str) {
    let pid = child.id().to_string();
    assert!(
        std::process::Command::new("/bin/kill")
            .args([signal, &pid])
            .status()
            .unwrap()
            .success()
    );
}

fn connected(terminal: &str) -> (String, Value) {
    (
        format!("/terminal/{terminal}"),
        json!(format!("workspaceId={WORKSPACE}&token=host-token")),
    )
}

fn message(value: Value) -> (String, Value) {
    ("message".into(), value)
}

#[test]
fn attach_forwards_input_and_resize_and_detaches_with_the_terminal_restored() {
    let rig = Rig::new(json!({}), &[]);
    let mut pty = Pty::new();
    assert!(!pty.raw());
    let child = pty.spawn(&rig, &attach("term-1"), &[]);
    pty.wait_for("hello\n");
    assert!(pty.out().starts_with(ENTER_SCREEN));
    assert!(pty.raw());

    pty.type_in("hi");
    pty.wait_for("echo:hi\n");
    tcsetwinsize(&pty.slave, size(120, 40)).unwrap();
    kill(&child, "-WINCH");
    pty.wait_for("size:120x40\n");
    // Ctrl+C goes to the terminal, not to the CLI, and asks whether the agent needs clearing.
    pty.type_in("\x03");
    pty.wait_for("echo:\x03\n");
    pty.type_in("ab\x1dcd");
    let (code, err) = finish(child);
    assert_eq!(
        (code, err.as_str()),
        (
            Some(0),
            "Attaching to terminal term-1. Detach with Ctrl+].\n"
        )
    );
    pty.wait_for("Detached from terminal term-1\n");
    let out = pty.out();
    assert!(
        out.ends_with(&format!(
            "echo:\x03\n{RESTORE_SCREEN}Detached from terminal term-1\n"
        )),
        "{out:?}"
    );
    pty.assert_restored();
    // The bytes before the detach key are sent, then the socket closes: the host may record them
    // a moment after the CLI exits.
    let mut ws = rig.ws_calls();
    let started = Instant::now();
    while ws.len() < 8 && started.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
        ws.extend(rig.ws_calls());
    }
    assert_eq!(
        ws,
        vec![
            connected("term-1"),
            message(json!({ "type": "resize", "cols": 100, "rows": 30 })),
            message(json!({ "type": "focus", "focused": true })),
            message(json!({ "type": "pong" })),
            message(json!({ "type": "input", "data": "hi" })),
            message(json!({ "type": "resize", "cols": 120, "rows": 40 })),
            message(json!({ "type": "input", "data": "\x03" })),
            message(json!({ "type": "input", "data": "ab" })),
        ]
    );
    let paths: Vec<String> = rig.host_calls().into_iter().map(|(path, _)| path).collect();
    assert!(
        paths.contains(&"terminalAgents.listByWorkspace".to_owned()),
        "{paths:?}"
    );
}

#[test]
fn an_exit_an_error_a_close_and_a_signal_each_end_the_attach_with_the_terminal_restored() {
    let rig = Rig::new(json!({}), &[]);

    let mut pty = Pty::new();
    let mut argv = attach("term-1");
    argv.push("--json");
    let child = pty.spawn(&rig, &argv, &[]);
    pty.wait_for("hello\n");
    pty.type_in("q");
    let (code, _) = finish(child);
    assert_eq!(code, Some(0));
    pty.wait_for("\"exitCode\": 3");
    let json_part = &pty.out()[pty.out().find('{').unwrap()..];
    assert_eq!(
        serde_json::from_str::<Value>(json_part).unwrap(),
        json!({ "terminalId": "term-1", "reason": "exited", "exitCode": 3 })
    );
    pty.assert_restored();

    let pty = Pty::new();
    let (code, err) = finish(pty.spawn(&rig, &attach("term-gone"), &[]));
    assert_eq!(
        (code, err.as_str()),
        (
            Some(1),
            "Attaching to terminal term-gone. Detach with Ctrl+].\nError: Terminal term-gone: Terminal not found\nHint: List live terminals with `organon terminals list`\n"
        )
    );
    assert!(!pty.out().contains(ENTER_SCREEN));
    pty.assert_restored();

    for input in ["close", "drop"] {
        let mut pty = Pty::new();
        let child = pty.spawn(&rig, &attach("term-1"), &[]);
        pty.wait_for("hello\n");
        pty.type_in(input);
        let (code, err) = finish(child);
        assert_eq!(code, Some(1));
        assert!(
        err.ends_with("Error: Connection to terminal term-1 closed unexpectedly\nHint: The terminal keeps running; attach again\n"),
        "{err}"
    );
        assert!(pty.out().contains(RESTORE_SCREEN));
        pty.assert_restored();
    }

    for signal in ["-TERM", "-INT"] {
        let pty = Pty::new();
        let child = pty.spawn(&rig, &attach("term-1"), &[]);
        pty.wait_for("hello\n");
        kill(&child, signal);
        let (code, _) = finish(child);
        assert_eq!(code, Some(0), "{signal}");
        pty.wait_for(&format!("{RESTORE_SCREEN}Detached from terminal term-1\n"));
        pty.assert_restored();
    }
}

#[test]
fn attach_needs_an_interactive_terminal() {
    let rig = Rig::new(json!({}), &[]);
    let refused = "Error: attach needs an interactive terminal\nHint: Scripts can use `organon terminals read` and `terminals send` instead\n";
    assert_eq!(
        rig.run(&attach("term-1"), &[]),
        (1, String::new(), refused.into())
    );
    let pty = Pty::new();
    let (code, err) = finish(pty.spawn(&rig, &attach("term-1"), &[("CI", "true")]));
    assert_eq!((code, err.as_str()), (Some(1), refused));
    assert!(rig.ws_calls().is_empty());
}

#[test]
fn attach_over_ssh_runs_the_cli_on_the_target() {
    let rig = Rig::new(json!({}), &[]);
    let bin = rig.dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let ssh = bin.join("ssh");
    std::fs::write(
        &ssh,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$HOME/ssh-args\"\nexit \"${FAKE_SSH_EXIT:-0}\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&ssh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let mut argv = attach("term-1");
    argv.extend(["--ssh", "me@box"]);

    let pty = Pty::new();
    let (code, err) = finish(pty.spawn(&rig, &argv, &[("PATH", &path)]));
    assert_eq!((code, err.as_str()), (Some(0), ""));
    pty.wait_for("Back from me@box; the terminal keeps running there\n");
    assert_eq!(
        std::fs::read_to_string(rig.home().join("ssh-args")).unwrap(),
        format!(
            "-t\n--\nme@box\n'organon' 'terminals' 'attach' '--local' '--workspace' '{WORKSPACE}' '--terminal' 'term-1'\n"
        )
    );

    for (exit, expected) in [
        (
            "255",
            "Error: Could not connect to me@box over SSH\nHint: Check access first with: ssh me@box\n",
        ),
        (
            "127",
            "Error: `organon` is not installed on me@box\nHint: The Organon app must be installed there\n",
        ),
        (
            "2",
            "Error: Attach on me@box failed (exit 2)\nHint: See the error printed above by the remote CLI\n",
        ),
    ] {
        let pty = Pty::new();
        let (code, err) =
            finish(pty.spawn(&rig, &argv, &[("PATH", &path), ("FAKE_SSH_EXIT", exit)]));
        assert_eq!((code, err.as_str()), (Some(1), expected), "{exit}");
    }

    std::fs::remove_file(rig.home().join("ssh-args")).unwrap();
    let pty = Pty::new();
    let mut option = attach("term-1");
    // `--ssh -o...` is refused by the parser as a missing value; `=` gets it through.
    option.push("--ssh=-oProxyCommand=touch pwned");
    let (code, err) = finish(pty.spawn(&rig, &option, &[("PATH", &path)]));
    assert_eq!(
        (code, err.as_str()),
        (
            Some(1),
            "Error: --ssh target -oProxyCommand=touch pwned cannot start with \"-\"\nHint: Pass the target as user@machine\n"
        )
    );
    assert!(!rig.home().join("ssh-args").exists(), "ssh ran");

    argv.push("--local");
    let pty = Pty::new();
    let (code, err) = finish(pty.spawn(&rig, &argv, &[("PATH", &path)]));
    assert_eq!(
        (code, err.as_str()),
        (
            Some(1),
            "Error: --ssh cannot be combined with --host or --local\n"
        )
    );
}

#[test]
fn cdp_prints_the_pane_endpoint_after_checking_the_pane() {
    let rig = Rig::new(json!({}), &[]);
    let golden: Value = serde_json::from_str(&common::golden("host.json")).unwrap();
    let pane = golden["host"]["browser.list"]["json"]["panes"][0]["paneId"]
        .as_str()
        .unwrap()
        .to_owned();
    let url = format!(
        "{}/browser/{pane}/cdp?workspaceId={WORKSPACE}&token=host-token",
        rig.endpoint.replacen("http", "ws", 1)
    );
    let (code, out, err) = rig.run(
        &[
            "browser",
            "cdp",
            "--workspace",
            WORKSPACE,
            "--pane",
            &pane,
            "--json",
        ],
        &[],
    );
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap(),
        json!({ "url": url })
    );
    let input = json!({ "workspaceId": WORKSPACE });
    assert_eq!(
        rig.host_calls(),
        vec![("browser.list".to_owned(), input.clone())]
    );
    let (code, out, _) = rig.run(
        &["browser", "cdp", "--workspace", WORKSPACE, "--pane", &pane],
        &[],
    );
    assert_eq!(
        (code, out),
        (
            0,
            format!("{url}\n\nNote: this URL contains an auth token — treat it as a secret.\n")
        )
    );
    let (code, out, err) = rig.run(
        &[
            "browser",
            "cdp",
            "--workspace",
            WORKSPACE,
            "--pane",
            "pane-9",
        ],
        &[],
    );
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (
            1,
            "",
            format!("Error: No browser pane pane-9 in workspace {WORKSPACE}\nHint: Run: organon browser list --workspace <id>\n").as_str()
        )
    );
}

#[test]
fn a_signal_before_the_host_attaches_stops_without_touching_the_terminal() {
    let rig = Rig::new(json!({}), &[]);
    let pty = Pty::new();
    let child = pty.spawn(&rig, &attach("term-hang"), &[]);
    std::thread::sleep(Duration::from_millis(1500));
    kill(&child, "-TERM");
    let (code, err) = finish(child);
    assert_eq!(
        (code, err.as_str()),
        (
            Some(1),
            "Attaching to terminal term-hang. Detach with Ctrl+].\nError: Stopped before attaching to terminal term-hang\n"
        )
    );
    assert!(!pty.out().contains(ENTER_SCREEN));
    pty.assert_restored();
}
