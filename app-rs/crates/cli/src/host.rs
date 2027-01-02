//! The host on this machine, as `status`, `start` and `stop` see it (the CLI's `lib/host/`).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use organon_host_client::manifest::{self, Manifest};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::Value;
use tokio::process::Child;

use crate::Env;

/// The host binary's names: the desktop bundle ships `organon-next-host`, a build of the TS CLI
/// looks for `organon-host`.
const HOST_PROCESS_NAMES: [&str; 2] = ["organon-next-host", "organon-host"];
const HEALTH_TIMEOUT: Duration = Duration::from_secs(2);
/// `HEALTH_POLL_INTERVAL_MS`.
const HEALTH_POLL_INTERVAL: Duration = Duration::from_millis(200);
/// `HEALTH_POLL_TIMEOUT_MS`: the Rust host answers only after its backup and migrations.
const HEALTH_POLL_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// `TERMINATE_TIMEOUT_MS`.
const TERMINATE_TIMEOUT: Duration = Duration::from_secs(10);
/// `MAX_HOST_LOG_BYTES`.
const MAX_HOST_LOG_BYTES: u64 = 5 * 1024 * 1024;
/// `HELLO_TIMEOUT_MS`.
const HELLO_TIMEOUT: Duration = Duration::from_millis(1_500);
/// `MAX_DAEMONS_ON_SOCKET`: a handoff in flight can leave a successor bound to the socket.
const MAX_DAEMONS_ON_SOCKET: usize = 3;

/// `HostHealth`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Health {
    pub healthy: bool,
    pub version: Option<String>,
}

/// `checkHostHealth`: `health.check`, answered 2xx within 2 s.
pub async fn check_health(endpoint: &str, token: &str) -> Health {
    let sent = organon_host_client::http_client()
        .get(format!("{endpoint}/trpc/health.check"))
        .bearer_auth(token)
        .timeout(HEALTH_TIMEOUT)
        .send()
        .await;
    let Some(response) = sent.ok().filter(|r| r.status().is_success()) else {
        return Health::default();
    };
    let text = response.text().await.unwrap_or_default();
    let Ok(body) = serde_json::from_str::<Value>(&text) else {
        return Health::default();
    };
    let payload = body.pointer("/result/data/json");
    let field = |key: &str| payload.and_then(|p| p.get(key));
    Health {
        healthy: true,
        version: field("version").and_then(Value::as_str).map(str::to_owned),
    }
}

/// `inspectProcessCommand`, narrowed to the live pid's `argv[0]`; `None` when it cannot be read.
/// macOS `ps -o comm=` prints `argv[0]` whole, spaces in the path included.
#[cfg(target_os = "macos")]
async fn process_argv0(pid: u32) -> Option<String> {
    let run = tokio::process::Command::new("/bin/ps")
        .args(["-p", &pid.to_string(), "-o", "comm="])
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(HEALTH_TIMEOUT, run).await.ok()?.ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (output.status.success() && !text.is_empty()).then_some(text)
}

/// Linux `ps` has no `argv[0]` column; `/proc/<pid>/cmdline` holds argv NUL-separated.
#[cfg(not(target_os = "macos"))]
async fn process_argv0(pid: u32) -> Option<String> {
    let cmdline = tokio::fs::read(format!("/proc/{pid}/cmdline")).await.ok()?;
    let argv0 = cmdline.split(|b| *b == 0).next()?;
    (!argv0.is_empty()).then(|| String::from_utf8_lossy(argv0).into_owned())
}

/// `argv[0]` names the host binary: its file name, not a substring of the command line.
fn is_host_argv0(argv0: &str) -> bool {
    let name = argv0.rsplit('/').next().unwrap_or(argv0);
    HOST_PROCESS_NAMES.contains(&name)
}

/// `verifyManifestOwner`: the pid runs the host binary, or, when that cannot be read, the
/// manifest's own endpoint answers its token.
pub async fn owns_manifest(held: &Manifest) -> bool {
    match process_argv0(held.pid).await {
        Some(argv0) => is_host_argv0(&argv0),
        None => check_health(&held.endpoint, &held.auth_token).await.healthy,
    }
}

/// `isManifestLive`.
pub async fn is_manifest_live(held: &Manifest) -> bool {
    manifest::is_process_alive(held.pid) && owns_manifest(held).await
}

fn signal(pid: u32, signal: Signal) -> rustix::io::Result<()> {
    let pid = i32::try_from(pid)
        .ok()
        .and_then(Pid::from_raw)
        .ok_or(rustix::io::Errno::SRCH)?;
    kill_process(pid, signal)
}

/// `terminateProcess`: SIGTERM, then SIGKILL after 10 s. `child` is waited on when the process
/// is ours (a child that exited stays a zombie that `kill(pid, 0)` still finds); any other pid is
/// polled.
pub async fn terminate(pid: u32, mut child: Option<&mut Child>) -> Result<(), String> {
    if pid == 0 || !manifest::is_process_alive(pid) {
        return Ok(());
    }
    match signal(pid, Signal::TERM) {
        Err(rustix::io::Errno::SRCH) => return Ok(()),
        Err(error) => return Err(error.to_string()),
        Ok(()) => {}
    }
    if exits_within(pid, child.as_deref_mut(), TERMINATE_TIMEOUT).await {
        return Ok(());
    }
    let _ = signal(pid, Signal::KILL);
    exits_within(pid, child, TERMINATE_TIMEOUT).await;
    Ok(())
}

async fn exits_within(pid: u32, child: Option<&mut Child>, limit: Duration) -> bool {
    if let Some(child) = child {
        return tokio::time::timeout(limit, child.wait()).await.is_ok();
    }
    let deadline = Instant::now() + limit;
    while manifest::is_process_alive(pid) {
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    true
}

pub struct Spawned {
    pub pid: u32,
    pub port: u16,
    pub secret: String,
    pub child: Child,
}

pub struct SpawnOptions<'a> {
    pub organization_id: &'a str,
    pub session_token: &'a str,
    pub port: Option<u16>,
    pub daemon: bool,
}

/// `resolveHostBinary`: `ORGANON_HOST_BIN`, else the host binary next to this one, under either
/// name (the bundle's first).
fn host_binary(env: &Env, exe: &Path) -> PathBuf {
    if let Some(bin) = env.get("ORGANON_HOST_BIN").filter(|v| !v.is_empty()) {
        return PathBuf::from(bin);
    }
    let sibling = |name: &str| exe.with_file_name(name);
    HOST_PROCESS_NAMES
        .iter()
        .map(|name| sibling(name))
        .find(|path| path.exists())
        .unwrap_or_else(|| sibling(HOST_PROCESS_NAMES[0]))
}

/// `bundlePath`: a path in the app around `Contents/Resources/resources/bin/organon`, unless the
/// environment names it. A `..` part goes up a folder.
fn bundle_path(env: &Env, exe: &Path, key: &str, parts: &[&str]) -> String {
    if let Some(path) = env.get(key).filter(|v| !v.is_empty()) {
        return path.to_owned();
    }
    let root = exe
        .parent()
        .and_then(Path::parent)
        .unwrap_or(Path::new("/"));
    let mut path = root.to_path_buf();
    for part in parts {
        if *part == ".." {
            path.pop();
        } else {
            path.push(part);
        }
    }
    path.display().to_string()
}

/// 32 random bytes as hex (`randomBytes(32).toString("hex")`).
fn secret() -> std::io::Result<String> {
    use std::io::Read;
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// `openRotatingLogFd`: the per-organization `host-service.log`, moved to `.1` past 5 MiB, opened
/// for appending with mode 0600. `None` when it cannot be opened.
fn open_log(path: &Path) -> Option<std::fs::File> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
    let dir = path.parent()?;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .ok()?;
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_HOST_LOG_BYTES) {
        let _ = std::fs::rename(path, format!("{}.1", path.display()));
    }
    let file = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .open(path)
        .ok()?;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    Some(file)
}

/// `findFreePort`.
fn free_port() -> std::io::Result<u16> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port())
}

/// `spawnHostService`: starts `organon-host serve` as the desktop does, waits for its health
/// check and writes its manifest.
pub async fn spawn(env: &Env, options: SpawnOptions<'_>) -> Result<Spawned, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let host_bin = host_binary(env, &exe);
    if !host_bin.exists() {
        return Err(format!(
            "organon-host binary not found at {}. Set ORGANON_HOST_BIN to override.",
            host_bin.display()
        ));
    }
    let port = match options.port {
        Some(port) => port,
        None => free_port().map_err(|e| e.to_string())?,
    };
    let secret = secret().map_err(|e| e.to_string())?;
    let app_home = env.app_home();
    let dir = manifest::dir(&app_home, options.organization_id);

    let log_path = dir.join("host-service.log");
    let mut command = tokio::process::Command::new(&host_bin);
    command.arg("serve").envs(env.vars());
    if options.daemon {
        let log = open_log(&log_path);
        let (out, err) = match log.and_then(|f| Some((f.try_clone().ok()?, f))) {
            Some((out, err)) => (out.into(), err.into()),
            None => (std::process::Stdio::null(), std::process::Stdio::null()),
        };
        command
            .stdin(std::process::Stdio::null())
            .stdout(out)
            .stderr(err)
            // shortcut: its own process group, where Node's `detached` also starts a session;
            // that needs setsid in pre_exec, which is unsafe code.
            .process_group(0);
    }
    let port_text = port.to_string();
    let bundle = |key: &str, parts: &[&str]| bundle_path(env, &exe, key, parts);
    command
        .env("ORGANIZATION_ID", options.organization_id)
        .env("AUTH_TOKEN", options.session_token);
    command
        .env("ORGANON_API_URL", crate::context::api_url(env))
        .env("PORT", &port_text)
        .env("HOST_SERVICE_PORT", &port_text)
        .env("HOST_SERVICE_SECRET", &secret)
        .env("HOST_DB_PATH", dir.join("host.db"))
        .env("ORGANON_NEXT_HOST_PORT", &port_text)
        // What the desktop gives the host: Electron as Node, the app's `node_modules` for the
        // Claude and Codex translators, and the migrations of `electron-builder.ts`.
        .env(
            "ORGANON_NEXT_NODE",
            bundle("ORGANON_NEXT_NODE", &["..", "..", "MacOS", "Organon"]),
        )
        .env(
            "ORGANON_NEXT_NODE_MODULES",
            bundle(
                "ORGANON_NEXT_NODE_MODULES",
                &["..", "app.asar", "node_modules"],
            ),
        )
        .env(
            "HOST_MIGRATIONS_FOLDER",
            bundle("HOST_MIGRATIONS_FOLDER", &["host-migrations"]),
        )
        .env(
            "ORGANON_CHAT_V3_MIGRATIONS",
            bundle("ORGANON_CHAT_V3_MIGRATIONS", &["chat-migrations"]),
        )
        // A host the CLI started: the host reports it, and it never updates itself.
        .env("ORGANON_HOST_INSTALL_SOURCE", "cli")
        .env("ORGANON_HOME_DIR", &app_home);

    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let Some(pid) = child.id() else {
        return Err("Failed to spawn the Organon host".into());
    };
    if let Err(exit) = poll_health(port, &secret, &mut child).await {
        let Some(status) = exit else {
            let _ = terminate(pid, Some(&mut child)).await;
            return Err(format!(
                "Host service failed to start within {}ms",
                HEALTH_POLL_TIMEOUT.as_millis()
            ));
        };
        let log = if options.daemon {
            log_path.display().to_string()
        } else {
            "its output above".into()
        };
        return Err(format!(
            "Host service exited: {}. See {log}",
            describe_exit(status)
        ));
    }
    let held = Manifest {
        pid,
        endpoint: format!("http://127.0.0.1:{port}"),
        auth_token: secret.clone(),
        started_at: crate::context::now_ms(),
        organization_id: options.organization_id.to_owned(),
    };
    if let Err(error) = manifest::write(&dir, &held) {
        let _ = signal(pid, Signal::TERM);
        return Err(error.to_string());
    }
    Ok(Spawned {
        pid,
        port,
        secret,
        child,
    })
}

/// `pollHealth`: until the host answers, exits, or 10 minutes pass. The error is the host's exit,
/// or `None` when it did not answer in time.
async fn poll_health(
    port: u16,
    secret: &str,
    child: &mut Child,
) -> Result<(), Option<std::process::ExitStatus>> {
    let deadline = Instant::now() + HEALTH_POLL_TIMEOUT;
    let endpoint = format!("http://127.0.0.1:{port}");
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(None) => {}
            Ok(Some(status)) => return Err(Some(status)),
            Err(_) => break,
        }
        if check_health(&endpoint, secret).await.healthy {
            return Ok(());
        }
        tokio::time::sleep(HEALTH_POLL_INTERVAL).await;
    }
    Err(None)
}

/// `describeHostExit`.
pub fn describe_exit(status: std::process::ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    if let Some(number) = status.signal() {
        let name = Signal::from_named_raw(number)
            .map(signal_name)
            .unwrap_or_else(|| number.to_string());
        return format!("killed by {name}");
    }
    match status.code() {
        Some(code) => format!("exit code {code}"),
        None => "exit code unknown".into(),
    }
}

fn signal_name(signal: Signal) -> String {
    let name = match signal {
        Signal::HUP => "SIGHUP",
        Signal::INT => "SIGINT",
        Signal::QUIT => "SIGQUIT",
        Signal::ABORT => "SIGABRT",
        Signal::KILL => "SIGKILL",
        Signal::SEGV => "SIGSEGV",
        Signal::PIPE => "SIGPIPE",
        Signal::ALARM => "SIGALRM",
        Signal::TERM => "SIGTERM",
        Signal::USR1 => "SIGUSR1",
        Signal::USR2 => "SIGUSR2",
        other => return format!("signal {}", other.as_raw()),
    };
    name.into()
}

/// `waitForUnresponsiveHost`: returns once 6 health checks in a row, `every` apart, have failed.
pub async fn wait_until_unresponsive(endpoint: &str, token: &str, every: Duration) {
    let mut failures = 0;
    while failures < 6 {
        tokio::time::sleep(every).await;
        failures = if check_health(endpoint, token).await.healthy {
            0
        } else {
            failures + 1
        };
    }
}

/// `stopTerminalDaemon`: stops the terminal daemon, ending every terminal and agent under it. It
/// signals only the pid the daemon reports over its socket, as the manifest's can be stale.
pub async fn stop_terminal_daemon(env: &Env, organization_id: &str) -> Result<Vec<i32>, String> {
    use organon_host_client::pty_daemon::{manifest, probe};
    // Only the manifest is read here; the socket is the one it names.
    let dir = organon_host_client::manifest::dir(&env.app_home(), organization_id);
    let Some(read) = manifest::read(&dir) else {
        return Ok(Vec::new());
    };
    let socket = PathBuf::from(&read.socket_path);
    let mut stopped: Vec<i32> = Vec::new();
    for _ in 0..MAX_DAEMONS_ON_SOCKET {
        let mut attempt = probe::Attempt::default();
        let Some(hello) = probe::hello(&socket, HELLO_TIMEOUT, &mut attempt).await else {
            if attempt.no_listener {
                break;
            }
            return Err("The terminal daemon did not answer on its socket, so it cannot be stopped safely. Try again.".into());
        };
        let Some(pid) = hello.pid else {
            return Err(format!(
                "The terminal daemon (version {}) does not report its pid, so it cannot be stopped safely. Run `organon start` once so the host updates the daemon, then try again.",
                hello.version
            ));
        };
        if stopped.contains(&pid) {
            break;
        }
        terminate(pid.unsigned_abs(), None).await?;
        stopped.push(pid);
    }
    if manifest::read(&dir)
        .is_some_and(|now| now.pid == read.pid && now.started_at == read.started_at)
    {
        manifest::remove(&dir);
    }
    Ok(stopped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_paths_are_the_packaged_apps() {
        let exe = Path::new("/A/Organon.app/Contents/Resources/resources/bin/organon");
        let env = Env::default();
        let at = |parts: &[&str]| bundle_path(&env, exe, "UNSET_KEY", parts);
        assert_eq!(
            at(&["..", "..", "MacOS", "Organon"]),
            "/A/Organon.app/Contents/MacOS/Organon"
        );
        assert_eq!(
            at(&["..", "app.asar", "node_modules"]),
            "/A/Organon.app/Contents/Resources/app.asar/node_modules"
        );
        assert_eq!(
            at(&["host-migrations"]),
            "/A/Organon.app/Contents/Resources/resources/host-migrations"
        );
    }

    #[test]
    fn the_host_is_known_by_its_argv0_file_name() {
        // The desktop app's host, and a TS-era host.
        assert!(is_host_argv0(
            "/Applications/Organon.app/Contents/Resources/resources/bin/organon-next-host"
        ));
        assert!(is_host_argv0(
            "/Applications/Organon Dev.app/bin/organon-host"
        ));
        assert!(is_host_argv0("organon-next-host"));
        // A command that only mentions the name, or a look-alike binary.
        assert!(!is_host_argv0("/usr/bin/vim"));
        assert!(!is_host_argv0("/tmp/organon-host-helper"));
        assert!(!is_host_argv0("/tmp/organon-next-host/sleep"));
    }

    #[tokio::test]
    async fn a_process_is_read_by_its_argv0() {
        // `tail -f /tmp/organon-next-host` has the name on its command line, not as argv[0].
        let mut child = tokio::process::Command::new("/bin/sh")
            .args(["-c", "exec tail -f /dev/null organon-next-host"])
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let pid = child.id().unwrap();
        let mut argv0 = None;
        for _ in 0..50 {
            argv0 = process_argv0(pid).await.filter(|a| a.contains("tail"));
            if argv0.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let argv0 = argv0.expect("argv[0] of the child");
        assert!(!is_host_argv0(&argv0), "{argv0}");
        child.kill().await.unwrap();
    }
}
