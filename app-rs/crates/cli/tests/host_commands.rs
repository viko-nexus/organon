//! `status`, `start` and `stop` of the built binary, against a stub local API, a fake host and a
//! throwaway HOME. The fake host is this test binary, run as `fake_host` (see there).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// The organization and host of the golden rig (`tests/golden/host.json`).
const ORG: &str = "00000000-0000-4000-8000-000000000001";
const HOST_ID: &str = "host-golden";

/// A local API on a thread of its own that serves what these commands ask for, to a bearer of
/// `test-key` only.
fn stub_api() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async move {
            async fn answer(
                axum::extract::Path(path): axum::extract::Path<String>,
                headers: axum::http::HeaderMap,
            ) -> (axum::http::StatusCode, [(&'static str, &'static str); 1], String) {
                let json = [("content-type", "application/json")];
                if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some("Bearer test-key") {
                    let body = r#"[{"error":{"json":{"message":"UNAUTHORIZED","code":-32001,"data":{"code":"UNAUTHORIZED","httpStatus":401}}}}]"#;
                    return (axum::http::StatusCode::UNAUTHORIZED, json, body.into());
                }
                let org = json!({ "id": ORG, "name": "Golden Org", "slug": "golden" });
                let data = match path.as_str() {
                    "user.myOrganizations" => json!([org]),
                    "user.myOrganization" => org,
                    "host.list" => json!([{ "id": HOST_ID, "name": "golden-mac" }]),
                    _ => {
                        let body = r#"[{"error":{"json":{"message":"No such procedure","code":-32004,"data":{"code":"NOT_FOUND","httpStatus":404}}}}]"#;
                        return (axum::http::StatusCode::NOT_FOUND, json, body.into());
                    }
                };
                let body = json!([{ "result": { "data": { "json": data } } }]).to_string();
                (axum::http::StatusCode::OK, json, body)
            }
            let listener = tokio::net::TcpListener::from_std({
                listener.set_nonblocking(true).unwrap();
                listener
            })
            .unwrap();
            let app = axum::Router::new().route("/api/trpc/{path}", axum::routing::get(answer));
            axum::serve(listener, app).await.unwrap();
        });
    });
    url
}

struct Home {
    dir: tempfile::TempDir,
    api: String,
}

impl Home {
    fn new() -> Self {
        let home = Self {
            dir: tempfile::tempdir().unwrap(),
            api: stub_api(),
        };
        std::fs::create_dir_all(home.app_home()).unwrap();
        std::fs::write(
            home.app_home().join("config.json"),
            format!(r#"{{"apiKey":"test-key","organizationId":"{ORG}"}}"#),
        )
        .unwrap();
        // The fake host: this test binary, running only `fake_host`, with the host's name as
        // its argv[0], which is what the owner check reads.
        let script = home.dir.path().join("organon-host");
        let exe = std::env::current_exe().unwrap();
        std::fs::write(
            &script,
            format!(
                "#!/bin/bash\nexec -a \"$0\" '{}' --exact fake_host --nocapture --test-threads=1\n",
                exe.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        home
    }

    fn app_home(&self) -> PathBuf {
        self.dir.path().join(".organon")
    }

    fn manifest(&self) -> Option<Value> {
        let text =
            std::fs::read_to_string(self.app_home().join("host").join(ORG).join("manifest.json"))
                .ok()?;
        serde_json::from_str(&text).ok()
    }

    fn command(&self, args: &[&str], extra: &[(&str, &str)]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_organon"));
        command
            .args(args)
            .env_clear()
            .env("HOME", self.dir.path())
            .env("PATH", "/usr/bin:/bin")
            .env("HOST_CLIENT_ID", HOST_ID)
            .env("ORGANON_API_URL", &self.api)
            .env("ORGANON_HOST_BIN", self.dir.path().join("organon-host"))
            .env("FAKE_HOST_RECORD", self.dir.path().join("fake-host.json"))
            // A dead proxy: a call that went through it would fail, and leak the bearer.
            .env("HTTP_PROXY", "http://127.0.0.1:9")
            .env("http_proxy", "http://127.0.0.1:9")
            .env("ALL_PROXY", "http://127.0.0.1:9")
            .envs(extra.iter().copied());
        command
    }

    fn run(&self, args: &[&str], extra: &[(&str, &str)]) -> (i32, String, String) {
        let Output {
            status,
            stdout,
            stderr,
        } = self.command(args, extra).output().unwrap();
        (
            status.code().unwrap_or(-1),
            String::from_utf8(stdout).unwrap(),
            String::from_utf8(stderr).unwrap(),
        )
    }
}

fn golden(name: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    std::fs::read_to_string(dir.join(name)).unwrap()
}

fn alive(pid: u64) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

const CLACK_DAEMON: &str = "┌  organon start (Golden Org)\n\x1b[?25l│\n◇  Host service running on port PORT (pid PID)\n\x1b[?25h│\n└  Running in background.\n\n";

#[test]
fn status_start_status_stop_as_the_ts_cli_prints_them() {
    let home = Home::new();

    let (code, out, err) = home.run(&["status"], &[]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(
        out,
        format!("Not running for Golden Org (hostId {HOST_ID})\n")
    );
    // An agent's env turns --json on.
    let (_, out, _) = home.run(&["status"], &[("CLAUDECODE", "1")]);
    assert_eq!(
        out,
        format!(
            "{{\n  \"running\": false,\n  \"organizationId\": \"{ORG}\",\n  \"hostId\": \"{HOST_ID}\"\n}}\n"
        )
    );

    let (code, out, err) = home.run(&["start", "--daemon", "--json"], &[]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    let held = home.manifest().expect("a manifest");
    let pid = held["pid"].as_u64().unwrap();
    let port = held["endpoint"]
        .as_str()
        .unwrap()
        .rsplit(':')
        .next()
        .unwrap()
        .to_owned();
    let clack = CLACK_DAEMON
        .replace("PORT", &port)
        .replace("PID", &pid.to_string());
    assert_eq!(
        out,
        format!(
            "{clack}{{\n  \"pid\": {pid},\n  \"port\": {port},\n  \"organizationId\": \"{ORG}\"\n}}\n"
        )
    );
    assert!(alive(pid));
    let seen: Value = serde_json::from_str(
        &std::fs::read_to_string(home.dir.path().join("fake-host.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(seen["ORGANIZATION_ID"], ORG);
    assert_eq!(seen["AUTH_TOKEN"], "test-key");
    assert_eq!(seen["HOST_SERVICE_SECRET"], held["authToken"]);
    assert_eq!(seen["ORGANON_NEXT_HOST_PORT"], port);
    assert_eq!(seen["ORGANON_HOST_INSTALL_SOURCE"], "cli");
    // No self-update since 30-1.
    assert_eq!(seen["ORGANON_HOST_AUTO_UPDATE"], Value::Null);
    assert_eq!(
        seen["ORGANON_HOME_DIR"],
        home.app_home().display().to_string()
    );
    assert_eq!(
        seen["HOST_DB_PATH"],
        home.app_home()
            .join("host")
            .join(ORG)
            .join("host.db")
            .display()
            .to_string()
    );
    assert!(
        home.app_home()
            .join("host")
            .join(ORG)
            .join("host-service.log")
            .exists()
    );

    let (code, out, _) = home.run(&["status", "--json"], &[]);
    assert_eq!(code, 0);
    let status: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(status["healthy"], true);
    assert_eq!(status["pid"], pid);
    assert_eq!(status["port"].to_string(), port);
    // The golden of step 30-2, with its run-to-run values normalised as its README says.
    let mut normalised = status.clone();
    normalised["pid"] = json!(4242);
    normalised["port"] = json!(45678);
    normalised["endpoint"] = json!("http://127.0.0.1:45678");
    normalised["uptimeSec"] = json!(0);
    assert_eq!(
        format!("{}\n", serde_json::to_string_pretty(&normalised).unwrap()),
        golden("commands/status.json")
    );
    let (_, out, _) = home.run(&["status"], &[]);
    let up = out.find(", up ").unwrap();
    let text =
        format!("{}, up <uptime>)\n", &out[..up]).replace(&format!("(pid {pid}"), "(pid 4242");
    assert!(
        out.ends_with(" seconds)\n") || out.ends_with(" second)\n"),
        "{out}"
    );
    assert_eq!(text, golden("commands/status.txt"));

    let (code, out, _) = home.run(&["start", "--daemon"], &[]);
    assert_eq!(
        (code, out),
        (
            0,
            format!("Host service already running for Golden Org (pid {pid})\n")
        )
    );

    let (code, out, err) = home.run(&["stop", "--json"], &[]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(
        out,
        format!(
            "{{\n  \"pid\": {pid},\n  \"terminalDaemonPids\": [],\n  \"organizationId\": \"{ORG}\"\n}}\n"
        )
    );
    wait_for("the host to exit", || !alive(pid));
    assert!(home.manifest().is_none());
    assert_eq!(
        home.run(&["stop"], &[]).1,
        "No host service running for Golden Org\n"
    );
}

#[test]
fn refusals() {
    let home = Home::new();
    std::fs::remove_file(home.app_home().join("config.json")).unwrap();
    assert_eq!(
        home.run(&["status"], &[]),
        (
            1,
            String::new(),
            "Error: Not logged in\nHint: Run it in an Organon terminal, or set ORGANON_API_KEY\n"
                .into()
        )
    );
    assert_eq!(
        home.run(&["status"], &[("ORGANON_API_KEY", "wrong")]).2,
        "Error: Session expired\nHint: Run it in an Organon terminal, or pass --api-key\n"
    );
    assert_eq!(
        home.run(
            &["status", "--org", "nope"],
            &[("ORGANON_API_KEY", "test-key")]
        )
        .2,
        "Error: No organization matches \"nope\"\nHint: Available: Golden Org (golden)\n"
    );

    // A manifest whose pid is dead is stale; one whose pid is not a host belongs to another process.
    let dir = home.app_home().join("host").join(ORG);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |pid: u32| {
        let text = json!({ "pid": pid, "endpoint": "http://127.0.0.1:1", "authToken": "t", "startedAt": 1, "organizationId": ORG });
        std::fs::write(dir.join("manifest.json"), text.to_string()).unwrap();
    };
    let key = [("ORGANON_API_KEY", "test-key")];
    write(4_000_000);
    assert_eq!(
        home.run(&["status"], &key).1,
        "Stale manifest for Golden Org (pid 4000000 is dead)\n"
    );
    write(std::process::id());
    assert_eq!(
        home.run(&["status"], &key).1,
        format!(
            "Stale manifest for Golden Org (pid {} belongs to a different process)\n",
            std::process::id()
        )
    );
    // `stop` never signals a pid that is not a host: it drops the manifest as stale.
    let mut other = Command::new("/bin/sleep").arg("60").spawn().unwrap();
    write(other.id());
    assert_eq!(
        home.run(&["stop"], &key),
        (
            0,
            format!(
                "Removed a stale manifest for Golden Org (pid {} is not a running host)\n",
                other.id()
            ),
            String::new()
        )
    );
    assert!(alive(u64::from(other.id())) && home.manifest().is_none());
    other.kill().unwrap();
    other.wait().unwrap();
    assert_eq!(
        home.run(&["start", "--port", "0"], &key).2,
        "Error: Invalid port: 0\n"
    );
    write(4_000_000);
    let (_, out, _) = home.run(&["start", "--daemon"], &key);
    assert!(
        out.ends_with("Host service started for Golden Org\n"),
        "{out}"
    );
    let pid = home.manifest().unwrap()["pid"].as_u64().unwrap();
    home.run(&["stop", "--org", "golden"], &key);
    wait_for("the host to exit", || !alive(pid));
}

#[test]
fn foreground_start_stops_the_host_on_sigterm_and_reports_an_exit() {
    let home = Home::new();
    let child = home
        .command(&["start"], &[])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    wait_for("the manifest", || home.manifest().is_some());
    let pid = home.manifest().unwrap()["pid"].as_u64().unwrap();
    Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let out = String::from_utf8(output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(0), "{out}");
    assert!(
        out.contains("└  Press Ctrl+C to stop.\n\nHost service stopped\n"),
        "{out}"
    );
    assert!(!alive(pid));
    assert!(home.manifest().is_none());

    let (code, _, err) = home.run(&["start"], &[("FAKE_HOST_EXIT", "3")]);
    assert_eq!(code, 1);
    assert_eq!(
        err,
        "Error: Host service exited unexpectedly (exit code 3)\nHint: Run it under a supervisor that restarts on failure, e.g. systemd with Restart=on-failure and KillMode=process.\n"
    );
    assert!(home.manifest().is_none());
}

#[test]
fn a_host_that_exits_at_start_is_reported_as_an_exit() {
    let home = Home::new();
    let (code, _, err) = home.run(&["start", "--daemon"], &[("FAKE_HOST_FAIL", "5")]);
    assert_eq!(code, 1);
    let log = home
        .app_home()
        .join("host")
        .join(ORG)
        .join("host-service.log");
    assert_eq!(
        err,
        format!(
            "Error: Host service exited: exit code 5. See {}\n",
            log.display()
        )
    );
    assert!(home.manifest().is_none());
}

#[test]
fn a_start_while_another_start_holds_the_lock_is_refused() {
    let home = Home::new();
    let dir = home.app_home().join("host").join(ORG);
    std::fs::create_dir_all(&dir).unwrap();
    let held = std::fs::File::create(dir.join("start.lock")).unwrap();
    held.try_lock().unwrap();
    let (code, _, err) = home.run(&["start", "--daemon"], &[]);
    assert_eq!(code, 1);
    assert_eq!(
        err,
        "Error: Another organon start is already starting the host for Golden Org\n"
    );
    assert!(home.manifest().is_none());
    drop(held);
    let (code, _, err) = home.run(&["start", "--daemon"], &[]);
    assert_eq!((code, err.as_str()), (0, ""));
    let pid = home.manifest().unwrap()["pid"].as_u64().unwrap();
    home.run(&["stop"], &[]);
    wait_for("the host to stop", || !alive(pid));
}

#[test]
fn stop_terminals_signals_the_pid_the_daemon_reports() {
    let home = Home::new();
    // Not our child, so it is reaped once signalled, as a real daemon is.
    let spawned = Command::new("/bin/sh")
        .args(["-c", "sleep 60 >/dev/null 2>&1 & echo $!"])
        .output()
        .unwrap();
    let daemon_pid: u32 = String::from_utf8(spawned.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let socket = home.dir.path().join("ptyd.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut buffer = [0u8; 4096];
            let _ = stream.read(&mut buffer);
            let ack = json!({ "type": "hello-ack", "protocol": 2, "daemonVersion": "9.9.9", "daemonPid": daemon_pid });
            let _ = stream.write_all(&organon_host_client::pty_daemon::framing::encode(&ack, &[]));
        }
    });
    let dir = home.app_home().join("host").join(ORG);
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({
        "pid": daemon_pid, "socketPath": socket, "protocolVersions": [2],
        "startedAt": 1, "organizationId": ORG,
    });
    std::fs::write(dir.join("pty-daemon-manifest.json"), manifest.to_string()).unwrap();

    let (code, out, err) = home.run(&["stop", "--terminals"], &[]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out, "Stopped terminal daemon for Golden Org\n");
    wait_for("the daemon to exit", || !alive(u64::from(daemon_pid)));
    assert!(!dir.join("pty-daemon-manifest.json").exists());
}

fn record_env(path: &Path) {
    let keys = [
        "ORGANIZATION_ID",
        "AUTH_TOKEN",
        "HOST_SERVICE_SECRET",
        "ORGANON_NEXT_HOST_PORT",
        "ORGANON_HOST_INSTALL_SOURCE",
        "ORGANON_HOST_AUTO_UPDATE",
        "ORGANON_HOME_DIR",
        "HOST_DB_PATH",
    ];
    let seen: serde_json::Map<String, Value> = keys
        .iter()
        .map(|k| ((*k).to_owned(), json!(std::env::var(k).ok())))
        .collect();
    std::fs::write(path, Value::Object(seen).to_string()).unwrap();
}

/// The fake host, when this binary is run by the `organon-host` script: answers `health.check`
/// to its secret on `PORT`, until it is killed (or exits with `FAKE_HOST_EXIT` once healthy).
#[test]
fn fake_host() {
    let Ok(port) = std::env::var("HOST_SERVICE_PORT") else {
        return;
    };
    if let Ok(path) = std::env::var("FAKE_HOST_RECORD") {
        record_env(Path::new(&path));
    }
    if let Ok(code) = std::env::var("FAKE_HOST_FAIL") {
        std::process::exit(code.parse().unwrap());
    }
    let secret = std::env::var("HOST_SERVICE_SECRET").unwrap();
    let exit = std::env::var("FAKE_HOST_EXIT").ok();
    let listener = TcpListener::bind(format!("127.0.0.1:{port}")).unwrap();
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let mut request = vec![0u8; 8192];
        let read = stream.read(&mut request).unwrap_or(0);
        let request = String::from_utf8_lossy(&request[..read]).to_lowercase();
        let ok = request.contains(&format!("authorization: bearer {secret}"));
        let body = r#"{"result":{"data":{"json":{"status":"ok","version":"1.0.0"}}}}"#;
        let answer = if ok {
            format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            )
        } else {
            "HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".into()
        };
        let _ = stream.write_all(answer.as_bytes());
        drop(stream);
        if let Some(code) = exit.as_deref().filter(|_| ok) {
            std::thread::sleep(Duration::from_millis(300));
            std::process::exit(code.parse().unwrap());
        }
    }
}
