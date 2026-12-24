//! The environment host-service gives the git it runs (`createGitEnvResolver`,
//! runtime/git/git.ts, with `LocalGitCredentialProvider`): the user's login shell's environment
//! (`getToolEnvironment`, terminal/clean-shell-env.ts), `GIT_TERMINAL_PROMPT=0`, `GIT_ASKPASS`
//! with a token for an https remote, `GIT_OPTIONAL_LOCKS=0` and `LC_ALL=C`. Each cache keeps the
//! original's lifetime: the shell's snapshot 60 seconds, a repository's remote and a host's
//! token 5 minutes. Calls that miss the same entry at once share one lookup, as the original's
//! in-flight promises do, and a lookup for one key never waits for another key's.
//!
//! Two deliberate differences. A snapshot past its 60 seconds is still answered while a new
//! one is read in the background, and kept when that read fails: host-service's status polls
//! keep its own cache warm, which this host's writes alone would not. And the login shell is
//! not started when this host has a controlling terminal (Organon started from a terminal):
//! without `setsid`, which needs unsafe code, an interactive shell would stop on that terminal
//! or take it over. This process's environment is used then; it came from that terminal.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use tokio::io::AsyncReadExt;
use tokio::sync::{Mutex, OnceCell};

pub type Env = BTreeMap<String, String>;

const SHELL_ENV_TIMEOUT: Duration = Duration::from_secs(8);
const SHELL_ENV_TTL: Duration = Duration::from_secs(60);
const DELIMITER: &str = "__ORGANON_SHELL_ENV__";
const TERMINAL: &str = "this host has a controlling terminal";
const REMOTE_URL_TTL: Duration = Duration::from_secs(5 * 60);
const TOKEN_TTL: Duration = Duration::from_secs(5 * 60);
/// `git credential fill` and `gh auth token` are each given this long.
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(10);
/// `id -P` answers at once; this only stops a stuck directory service from holding a write.
const ACCOUNT_TIMEOUT: Duration = Duration::from_secs(5);

/// `SHELL_BOOTSTRAP_KEYS`: what the login shell starts from, besides three fixed values.
const SHELL_BOOTSTRAP_KEYS: [&str; 33] = [
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "PATH",
    "TERM",
    "TMPDIR",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "__CF_USER_TEXT_ENCODING",
    "Apple_PubSub_Socket_Render",
    "COMSPEC",
    "USERPROFILE",
    "SYSTEMROOT",
    "SSH_AUTH_SOCK",
    "SSH_AGENT_PID",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "ALL_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "all_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
    "REQUESTS_CA_BUNDLE",
    "TZ",
    "DISPLAY",
    "XAUTHORITY",
    "WAYLAND_DISPLAY",
];
const COMMON_MACOS_PATHS: [&str; 4] = [
    "/opt/homebrew/bin",
    "/opt/homebrew/sbin",
    "/usr/local/bin",
    "/usr/local/sbin",
];

/// Where the login shell comes from: the account's (`os.userInfo().shell`), or a fixed one.
enum ShellSource {
    Account,
    #[cfg(test)]
    Fixed(Option<String>),
}

/// One lookup per key at a time: callers that arrive while it runs get its answer.
struct InFlight<T> {
    running: std::sync::Mutex<HashMap<String, Arc<OnceCell<T>>>>,
}

impl<T: Clone + Send + Sync> InFlight<T> {
    fn new() -> Self {
        Self {
            running: std::sync::Mutex::default(),
        }
    }

    /// Boxed: the lookups nest, and debug builds would otherwise carry each one inline.
    fn run<'a, F>(&'a self, key: &'a str, lookup: F) -> Pin<Box<dyn Future<Output = T> + Send + 'a>>
    where
        F: Future<Output = T> + Send + 'a,
    {
        Box::pin(async move {
            let cell = self
                .running
                .lock()
                .map(|mut running| running.entry(key.to_owned()).or_default().clone())
                .unwrap_or_default();
            let value = cell.get_or_init(|| lookup).await.clone();
            if let Ok(mut running) = self.running.lock()
                && running.get(key).is_some_and(|c| Arc::ptr_eq(c, &cell))
            {
                running.remove(key);
            }
            value
        })
    }
}

type Cache<T> = std::sync::Mutex<HashMap<String, (Instant, T)>>;

fn cached<T: Clone>(cache: &Cache<T>, key: &str, ttl: Duration) -> Option<T> {
    let cache = cache.lock().ok()?;
    let (at, value) = cache.get(key)?;
    (at.elapsed() < ttl).then(|| value.clone())
}

fn keep<T>(cache: &Cache<T>, key: &str, value: T) {
    if let Ok(mut cache) = cache.lock() {
        cache.insert(key.to_owned(), (Instant::now(), value));
    }
}

pub struct GitEnv {
    /// This process's environment: the bootstrap values and the `GH_TOKEN` read come from it.
    process: Env,
    /// `os.tmpdir()`, where the askpass script is written.
    tmpdir: PathBuf,
    shell: ShellSource,
    shell_timeout: Duration,
    /// Whether this process has a controlling terminal; a test can say it has.
    has_terminal: fn() -> bool,
    snapshot: std::sync::Mutex<Option<(Instant, Env)>>,
    snapshot_reads: InFlight<Env>,
    refreshing: AtomicBool,
    /// A read failed with no snapshot before it.
    shell_failed: AtomicBool,
    told_terminal: AtomicBool,
    remotes: Cache<Option<String>>,
    remote_reads: InFlight<Option<String>>,
    tokens: Cache<String>,
    token_reads: InFlight<Option<String>>,
    askpass: Mutex<Option<(String, PathBuf)>>,
}

static SHARED: LazyLock<GitEnv> =
    LazyLock::new(|| GitEnv::new(process_env(), ShellSource::Account));

/// Opening `/dev/tty` works only for a process that has a controlling terminal.
fn has_controlling_terminal() -> bool {
    std::fs::OpenOptions::new()
        .read(true)
        .open("/dev/tty")
        .is_ok()
}

/// The environment git runs with in `repo`.
pub fn for_repo(repo: &str) -> Pin<Box<dyn Future<Output = Env> + Send + '_>> {
    Box::pin(SHARED.for_repo(repo))
}

/// `getToolEnvironment`: the environment the user's own tools, such as `gh`, run with.
pub fn tool_env() -> Pin<Box<dyn Future<Output = Env> + Send>> {
    Box::pin(SHARED.tool_environment())
}

/// `getStrictShellEnvironment`: the login shell's environment, `None` while it has never been
/// read (the original falls back to its own environment then, which this host does not have).
pub fn shell_env() -> Pin<Box<dyn Future<Output = Option<Env>> + Send>> {
    Box::pin(async {
        SHARED.tool_environment().await;
        let snapshot = SHARED.snapshot.lock().ok()?;
        snapshot.as_ref().map(|(_, env)| env.clone())
    })
}

/// The login shell's environment, else the fallback; after a read that failed, the fallback at
/// once (6-5b, `ORGANON_NEXT_HOST_REST=1`).
pub fn tool_environment_once() -> Pin<Box<dyn Future<Output = Env> + Send>> {
    Box::pin(SHARED.tool_environment_once())
}

/// `credentials.getToken("github.com")`: the token Octokit signs in with.
pub fn github_token() -> Pin<Box<dyn Future<Output = Option<String>> + Send>> {
    Box::pin(SHARED.token("github.com"))
}

/// `credentials.getCredentials(remoteUrl).env`: what a clone of `remote_url` runs with.
pub fn for_remote(remote_url: &str) -> Pin<Box<dyn Future<Output = Env> + Send + '_>> {
    Box::pin(SHARED.credentials(Some(remote_url)))
}

fn process_env() -> Env {
    std::env::vars_os()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                v.to_string_lossy().into_owned(),
            )
        })
        .collect()
}

/// `augmentPathForMacOS`: the Homebrew folders a GUI app's `PATH` lacks, in front.
fn augment_path(env: &mut Env) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let current = env.get("PATH").cloned().unwrap_or_default();
    let entries: Vec<&str> = current.split(':').filter(|e| !e.is_empty()).collect();
    let mut parts: Vec<&str> = COMMON_MACOS_PATHS
        .iter()
        .copied()
        .filter(|p| !entries.contains(p))
        .collect();
    if !current.is_empty() {
        parts.push(&current);
    }
    let path = parts.join(":");
    env.insert("PATH".into(), path);
}

/// `buildMinimalEnv`.
fn minimal_env(process: &Env) -> Env {
    let mut env = Env::from([
        ("DISABLE_AUTO_UPDATE".into(), "true".into()),
        ("ZSH_TMUX_AUTOSTARTED".into(), "true".into()),
        ("ZSH_TMUX_AUTOSTART".into(), "false".into()),
    ]);
    for key in SHELL_BOOTSTRAP_KEYS {
        if let Some(value) = process.get(key).filter(|v| !v.is_empty()) {
            env.insert(key.into(), value.clone());
        }
    }
    augment_path(&mut env);
    env
}

/// `parseEnvOutput`: the lines between the first two delimiters that start `NAME=`.
fn parse_env_output(stdout: &str) -> Result<Env, String> {
    let section = stdout
        .split(DELIMITER)
        .nth(1)
        .filter(|s| !s.is_empty())
        .ok_or("Failed to parse shell env output - delimiter not found")?;
    let mut env = Env::new();
    for line in section.split('\n') {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let mut chars = key.chars();
        let named = chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
        if named {
            env.insert(key.into(), value.into());
        }
    }
    if env.is_empty() {
        return Err("Shell env resolution returned empty - shell may have failed to start".into());
    }
    Ok(env)
}

/// `normalizeShellPath`.
fn shell_path(value: Option<&str>) -> Option<String> {
    let trimmed = crate::js::trim(value?);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// The account's login shell: the last field of `id -P`, the passwd entry `getpwuid` reads.
pub(crate) async fn account_shell() -> Option<String> {
    let read = tokio::process::Command::new("/usr/bin/id")
        .arg("-P")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(ACCOUNT_TIMEOUT, read)
        .await
        .ok()?
        .ok()
        .filter(|o| o.status.success())?;
    let line = String::from_utf8_lossy(&output.stdout).into_owned();
    shell_path(line.trim_end_matches('\n').rsplit(':').next())
}

/// `httpsHost`: the host, with a port other than 443, of an `https:` URL.
fn https_host(url: &str) -> Option<String> {
    let scheme = url.get(..8)?;
    if !scheme.eq_ignore_ascii_case("https://") {
        return None;
    }
    let rest = &url[8..];
    let authority = &rest[..rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len())];
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    // A name that is not ASCII needs IDNA to match `URL`; it is not looked up.
    if host_port.is_empty() || !host_port.is_ascii() {
        return None;
    }
    let (host, port) = match host_port.rfind(':') {
        Some(at) if !host_port[at..].contains(']') => {
            (&host_port[..at], Some(&host_port[at + 1..]))
        }
        _ => (host_port, None),
    };
    if host.is_empty() {
        return None;
    }
    let host = host.to_ascii_lowercase();
    match port {
        None | Some("") => Some(host),
        Some(p) if p.bytes().all(|b| b.is_ascii_digit()) => {
            match p.trim_start_matches('0').parse::<u32>() {
                Ok(443) => Some(host),
                Ok(n) if n <= 65535 => Some(format!("{host}:{n}")),
                Err(_) if p.bytes().all(|b| b == b'0') => Some(format!("{host}:0")),
                _ => None,
            }
        }
        Some(_) => None,
    }
}

/// `writeTempAskpass`'s script.
fn askpass_script(token: &str) -> String {
    format!(
        "#!/bin/sh\ncase \"$1\" in\n  Username*) echo \"x-access-token\" ;;\n  *) echo \"{token}\" ;;\nesac\n"
    )
}

/// The first `password=` line of `git credential fill`, trimmed, as `/^password=(.+)$/m` reads
/// it (JavaScript ends a line at `\r`, U+2028 and U+2029 too).
fn credential_password(stdout: &str) -> Option<String> {
    stdout
        .split(['\n', '\r', '\u{2028}', '\u{2029}'])
        .find_map(|line| line.strip_prefix("password=").filter(|p| !p.is_empty()))
        .map(|p| crate::js::trim(p).to_owned())
        .filter(|p| !p.is_empty())
}

fn without_private(command: &mut tokio::process::Command) {
    for key in crate::git_binary::PRIVATE_ENV {
        command.env_remove(key);
    }
}

/// Kills a process group. The login shell's also holds the daemons its rc files start
/// (`signalProcessTreeAndGroups`).
pub(crate) fn kill_group(pid: u32) {
    let _ = std::process::Command::new("/bin/kill")
        .args(["-9", "--", &format!("-{pid}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Whether a process group still has a process.
pub(crate) async fn group_runs(pid: u32) -> bool {
    tokio::process::Command::new("/bin/kill")
        .args(["-0", "--", &format!("-{pid}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .is_ok_and(|status| status.success())
}

impl GitEnv {
    fn new(process: Env, shell: ShellSource) -> Self {
        let tmpdir = crate::procedures::tmpdir(&|key: &str| process.get(key).cloned()).into();
        Self {
            process,
            tmpdir,
            shell,
            shell_timeout: SHELL_ENV_TIMEOUT,
            has_terminal: has_controlling_terminal,
            snapshot: std::sync::Mutex::default(),
            snapshot_reads: InFlight::new(),
            refreshing: AtomicBool::new(false),
            shell_failed: AtomicBool::new(false),
            told_terminal: AtomicBool::new(false),
            remotes: Cache::default(),
            remote_reads: InFlight::new(),
            tokens: Cache::default(),
            token_reads: InFlight::new(),
            askpass: Mutex::default(),
        }
    }

    /// `createGitEnvResolver(provider)(repo)`.
    pub async fn for_repo(&'static self, repo: &str) -> Env {
        let mut initial = self.tool_environment().await;
        initial.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
        let remote = self.remote_url(repo, &initial).await;
        let mut env = initial;
        env.extend(self.credentials(remote.as_deref()).await);
        env.insert("GIT_OPTIONAL_LOCKS".into(), "0".into());
        env.insert("LC_ALL".into(), "C".into());
        env
    }

    /// `resolveConfiguredShell`: the account's shell, else `SHELL`, else `/bin/sh`.
    async fn shell(&self) -> String {
        let account = match &self.shell {
            ShellSource::Account => account_shell().await,
            #[cfg(test)]
            ShellSource::Fixed(shell) => shell_path(shell.as_deref()),
        };
        account
            .or_else(|| shell_path(self.process.get("SHELL").map(String::as_str)))
            .unwrap_or_else(|| "/bin/sh".into())
    }

    /// `getToolEnvironment`: the login shell's snapshot, else this process's environment with
    /// the macOS `PATH` repaired.
    async fn tool_environment(&'static self) -> Env {
        let snapshot = self.snapshot.lock().ok().and_then(|s| s.clone());
        match snapshot {
            Some((at, env)) if at.elapsed() < SHELL_ENV_TTL => env,
            Some((_, env)) => {
                if !self.refreshing.swap(true, Ordering::AcqRel) {
                    tokio::spawn(async move {
                        self.read_snapshot().await;
                        self.refreshing.store(false, Ordering::Release);
                    });
                }
                env
            }
            None => self.read_snapshot().await,
        }
    }

    /// This process's environment with the macOS `PATH` repaired: what is used without a shell.
    fn fallback(&self) -> Env {
        let mut env = self.process.clone();
        augment_path(&mut env);
        env
    }

    /// `getToolEnvironment` as the original answers it after its one read at start (6-5b): once
    /// a read failed with nothing read before, the fallback at once, without waiting again.
    async fn tool_environment_once(&'static self) -> Env {
        let read = self.snapshot.lock().ok().is_some_and(|s| s.is_some());
        if !read && self.shell_failed.load(Ordering::Acquire) {
            return self.fallback();
        }
        self.tool_environment().await
    }

    /// Reads the login shell once for every caller waiting on it; a failure answers the
    /// fallback and keeps any earlier snapshot.
    async fn read_snapshot(&'static self) -> Env {
        self.snapshot_reads
            .run("", async {
                match Box::pin(self.login_shell_env()).await {
                    Ok(env) => {
                        if let Ok(mut snapshot) = self.snapshot.lock() {
                            *snapshot = Some((Instant::now(), env.clone()));
                        }
                        env
                    }
                    Err(error) => {
                        if let Some((_, env)) = self.snapshot.lock().ok().and_then(|s| s.clone()) {
                            return env;
                        }
                        self.shell_failed.store(true, Ordering::Release);
                        if !error.starts_with(TERMINAL)
                            || !self.told_terminal.swap(true, Ordering::AcqRel)
                        {
                            eprintln!("[git-env] login shell environment not read: {error}");
                        }
                        self.fallback()
                    }
                }
            })
            .await
    }

    /// `spawnCleanShellEnv`: `env` as an interactive login shell prints it, started from the
    /// minimal environment in `HOME`. It runs in a process group of its own, as `detached`
    /// does; with no controlling terminal there is no session for it to leave.
    async fn login_shell_env(&self) -> Result<Env, String> {
        if (self.has_terminal)() {
            return Err(format!("{TERMINAL}; this process's environment is used"));
        }
        let shell = self.shell().await;
        let mut env = minimal_env(&self.process);
        env.insert("SHELL".into(), shell.clone());
        let cwd = env.get("HOME").cloned().unwrap_or_else(|| "/".into());
        let script = format!("echo -n \"{DELIMITER}\"; command env; echo -n \"{DELIMITER}\"; exit");
        let mut child = tokio::process::Command::new(&shell)
            .args(["-i", "-l", "-c", &script])
            .env_clear()
            .envs(&env)
            .current_dir(&cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .map_err(|e| format!("Failed to spawn shell {shell}: {e}"))?;
        let pid = child.id();
        let mut stdout = child.stdout.take();
        let mut stderr = child.stderr.take();
        // Drained so the shell never blocks on it, and dropped with the task once settled.
        let drain = tokio::spawn(async move {
            let mut sink = Vec::new();
            if let Some(stderr) = stderr.as_mut() {
                let _ = stderr.read_to_end(&mut sink).await;
            }
        });
        let read = async {
            let mut out = Vec::new();
            let mut buf = [0u8; 8192];
            let mut exit: Option<ExitStatus> = None;
            let mut open = stdout.is_some();
            loop {
                let complete = String::from_utf8_lossy(&out).matches(DELIMITER).count() >= 2;
                // The shell has exited, and its closing delimiter arrived or its output closed.
                // A daemon an rc file started can hold the pipe open past that.
                if exit.is_some() && (complete || !open) {
                    return Ok::<_, String>((exit, out));
                }
                tokio::select! {
                    n = async { stdout.as_mut()?.read(&mut buf).await.ok() }, if open => match n {
                        Some(n) if n > 0 => out.extend_from_slice(&buf[..n]),
                        _ => open = false,
                    },
                    status = child.wait(), if exit.is_none() => {
                        exit = Some(status.map_err(|e| format!("Shell process error for {shell}: {e}"))?);
                    }
                }
            }
        };
        let outcome = tokio::time::timeout(self.shell_timeout, read).await;
        drain.abort();
        let (exit, out) = match outcome {
            Ok(result) => result?,
            Err(_) => {
                if let Some(pid) = pid {
                    kill_group(pid);
                }
                let _ = child.start_kill();
                return Err(format!(
                    "Shell env resolution timed out after {}ms",
                    self.shell_timeout.as_millis()
                ));
            }
        };
        if let Some(code) = exit.and_then(|e| e.code()).filter(|c| *c != 0) {
            return Err(format!("Shell {shell} exited with code {code}"));
        }
        parse_env_output(&String::from_utf8_lossy(&out))
    }

    /// `getRemoteUrlCached`: `git remote get-url origin`, trimmed; `None` when it fails or is
    /// empty. Both answers are kept for 5 minutes. A folder that is gone is not kept: the
    /// original throws before it keeps anything.
    async fn remote_url(&self, repo: &str, env: &Env) -> Option<String> {
        if let Some(url) = cached(&self.remotes, repo, REMOTE_URL_TTL) {
            return url;
        }
        self.remote_reads
            .run(repo, async {
                let output = crate::git_binary::command_with_env(env)
                    .args(["remote", "get-url", "origin"])
                    .current_dir(repo)
                    .stdin(Stdio::null())
                    .kill_on_drop(true)
                    .output()
                    .await
                    .ok()?;
                // simple-git rejects a non-zero exit only when stderr says something.
                let url = if !output.status.success() && !output.stderr.is_empty() {
                    None
                } else {
                    let url = crate::js::trim(&String::from_utf8_lossy(&output.stdout)).to_owned();
                    (!url.is_empty()).then_some(url)
                };
                keep(&self.remotes, repo, url.clone());
                url
            })
            .await
    }

    /// `LocalGitCredentialProvider.getCredentials`.
    async fn credentials(&'static self, remote_url: Option<&str>) -> Env {
        let mut env = self.tool_environment().await;
        env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
        let Some(host) = remote_url.and_then(https_host) else {
            return env;
        };
        if let Some(token) = self.token(&host).await {
            match self.askpass_for(&token).await {
                Ok(path) => {
                    env.insert("GIT_ASKPASS".into(), path.to_string_lossy().into_owned());
                }
                Err(error) => eprintln!("[git-env] askpass script not written: {error}"),
            }
        }
        env
    }

    /// `getToken`: a token found is kept for 5 minutes; a failed lookup is not kept.
    async fn token(&'static self, host: &str) -> Option<String> {
        if let Some(token) = cached(&self.tokens, host, TOKEN_TTL) {
            return Some(token);
        }
        self.token_reads
            .run(host, async {
                let token = self.lookup_token(host).await?;
                keep(&self.tokens, host, token.clone());
                Some(token)
            })
            .await
    }

    /// `lookupToken`: for github.com this process's `GH_TOKEN`, then `GITHUB_TOKEN`; then
    /// `git credential fill`; then, for github.com, `gh auth token`.
    async fn lookup_token(&'static self, host: &str) -> Option<String> {
        if host == "github.com" {
            for key in ["GH_TOKEN", "GITHUB_TOKEN"] {
                if let Some(token) = self.process.get(key).filter(|t| !t.is_empty()) {
                    return Some(token.clone());
                }
            }
        }
        if let Some(token) = self.token_from_git(host).await {
            return Some(token);
        }
        if host != "github.com" {
            return None;
        }
        self.token_from_gh().await
    }

    async fn token_from_git(&'static self, host: &str) -> Option<String> {
        use tokio::io::AsyncWriteExt;
        let mut env = self.tool_environment().await;
        env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
        let mut command = tokio::process::Command::new("git");
        command
            .args(["credential", "fill"])
            .env_clear()
            .envs(&env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        without_private(&mut command);
        let mut child = command.spawn().ok()?;
        if let Some(mut stdin) = child.stdin.take() {
            // git can exit before it reads its input.
            let _ = stdin
                .write_all(format!("protocol=https\nhost={host}\n\n").as_bytes())
                .await;
        }
        let output = tokio::time::timeout(LOOKUP_TIMEOUT, child.wait_with_output())
            .await
            .ok()?
            .ok()
            .filter(|o| o.status.success())?;
        credential_password(&String::from_utf8_lossy(&output.stdout))
    }

    async fn token_from_gh(&'static self) -> Option<String> {
        let env = self.tool_environment().await;
        let mut command = tokio::process::Command::new("gh");
        command
            .args(["auth", "token"])
            .env_clear()
            .envs(&env)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        without_private(&mut command);
        let output = tokio::time::timeout(LOOKUP_TIMEOUT, command.output())
            .await
            .ok()?
            .ok()
            .filter(|o| o.status.success())?;
        let token = crate::js::trim(&String::from_utf8_lossy(&output.stdout)).to_owned();
        (!token.is_empty()).then_some(token)
    }

    /// `askpassFor`: one script per token, the last one removed when the token changes. It is
    /// created owner-only; the original writes it and then narrows it to that.
    async fn askpass_for(&self, token: &str) -> std::io::Result<PathBuf> {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut cached = self.askpass.lock().await;
        if let Some((known, path)) = cached.as_ref()
            && known == token
        {
            return Ok(path.clone());
        }
        if let Some((_, old)) = cached.take() {
            let _ = std::fs::remove_file(old);
        }
        let id = crate::js::random_uuid().ok_or_else(|| std::io::Error::other("no random id"))?;
        let path = self.tmpdir.join(format!("git-askpass-{id}.sh"));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o700)
            .open(&path)?;
        file.write_all(askpass_script(token).as_bytes())?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
        *cached = Some((token.to_owned(), path.clone()));
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Env {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn the_shell_output_is_read_as_parse_env_output_reads_it() {
        let out = format!(
            "motd line\n{DELIMITER}HOME=/h\nPATH=/a:/b\nMULTI=one\ncontinued\n1BAD=x\n_OK=a=b\nHOME=/later{DELIMITER}tail"
        );
        assert_eq!(
            parse_env_output(&out),
            Ok(env(&[
                ("HOME", "/later"),
                ("MULTI", "one"),
                ("PATH", "/a:/b"),
                ("_OK", "a=b"),
            ]))
        );
        assert!(parse_env_output("no delimiter").is_err());
        assert!(parse_env_output(&format!("{DELIMITER}{DELIMITER}")).is_err());
        assert!(parse_env_output(&format!("{DELIMITER}just text\n{DELIMITER}")).is_err());
    }

    #[test]
    fn the_minimal_environment_keeps_the_bootstrap_values_only() {
        let process = env(&[
            ("HOME", "/h"),
            ("PATH", "/usr/bin:/opt/homebrew/bin"),
            ("HOST_SERVICE_SECRET", "s"),
            ("LANG", ""),
            ("WAYLAND_DISPLAY", "w"),
        ]);
        let minimal = minimal_env(&process);
        assert_eq!(minimal.get("HOME").map(String::as_str), Some("/h"));
        assert_eq!(
            minimal.get("WAYLAND_DISPLAY").map(String::as_str),
            Some("w")
        );
        assert!(!minimal.contains_key("HOST_SERVICE_SECRET"));
        assert!(!minimal.contains_key("LANG"));
        assert_eq!(
            minimal.get("DISABLE_AUTO_UPDATE").map(String::as_str),
            Some("true")
        );
        if cfg!(target_os = "macos") {
            assert_eq!(
                minimal.get("PATH").map(String::as_str),
                Some(
                    "/opt/homebrew/sbin:/usr/local/bin:/usr/local/sbin:/usr/bin:/opt/homebrew/bin"
                )
            );
        }
    }

    #[test]
    fn only_an_https_remote_names_a_host() {
        let host = |url: &str| https_host(url);
        assert_eq!(
            host("https://github.com/acme/x.git"),
            Some("github.com".into())
        );
        assert_eq!(
            host("HTTPS://User:pw@GitHub.com:443/x"),
            Some("github.com".into())
        );
        assert_eq!(
            host("https://git.example.test:8443/x"),
            Some("git.example.test:8443".into())
        );
        assert_eq!(host("https://h:00443/x"), Some("h".into()));
        assert_eq!(host("https://[::1]:3000/x"), Some("[::1]:3000".into()));
        assert_eq!(host("https://h:x/y"), None);
        assert_eq!(host("http://github.com/x"), None);
        assert_eq!(host("git@github.com:acme/x.git"), None);
        assert_eq!(host("ssh://git@github.com/x"), None);
        assert_eq!(host("/local/origin.git"), None);
        assert_eq!(host("https:///x"), None);
    }

    #[test]
    fn the_password_line_is_read_as_the_original_reads_it() {
        assert_eq!(
            credential_password("protocol=https\nhost=h\nusername=u\npassword= tok \n"),
            Some("tok".into())
        );
        assert_eq!(
            credential_password("password=\npassword=two\n"),
            Some("two".into())
        );
        assert_eq!(credential_password("password=   \n"), None);
        assert_eq!(credential_password("username=u\n"), None);
    }

    /// Generous: other tests' children can hold a pipe for a moment after a fork.
    const TEST_SHELL_TIMEOUT: Duration = Duration::from_secs(4);

    fn fixed_with(process: Env, shell: &str, timeout: Duration) -> &'static GitEnv {
        let mut git_env = GitEnv::new(process, ShellSource::Fixed(Some(shell.to_owned())));
        git_env.shell_timeout = timeout;
        git_env.has_terminal = || false;
        Box::leak(Box::new(git_env))
    }

    fn fixed(process: Env, shell: &str) -> &'static GitEnv {
        fixed_with(process, shell, TEST_SHELL_TIMEOUT)
    }

    fn script(dir: &std::path::Path, name: &str, body: &str) -> std::io::Result<String> {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n"))?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
        Ok(path.to_string_lossy().into_owned())
    }

    #[tokio::test]
    async fn the_login_shell_starts_from_the_minimal_environment() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path().to_string_lossy().into_owned();
        // A stand-in shell that reports its arguments, folder and environment as a shell would.
        let shell = script(
            dir.path(),
            "shell",
            r#"printf 'motd\n'; printf '__ORGANON_SHELL_ENV__ARGS=%s %s %s\n' "$1" "$2" "$3"; printf 'CWD=%s\n' "$(pwd -P)"; /usr/bin/env; printf '__ORGANON_SHELL_ENV__'"#,
        )?;
        let process = env(&[
            ("HOME", &home),
            ("PATH", "/usr/bin:/bin"),
            ("AUTH_TOKEN", "t"),
        ]);
        let git_env = fixed(process, &shell);
        let got = git_env
            .login_shell_env()
            .await
            .map_err(std::io::Error::other)?;
        assert_eq!(got.get("ARGS").map(String::as_str), Some("-i -l -c"));
        let real_home = dir.path().canonicalize()?.to_string_lossy().into_owned();
        assert_eq!(got.get("CWD"), Some(&real_home));
        assert_eq!(got.get("SHELL"), Some(&shell));
        assert_eq!(
            got.get("ZSH_TMUX_AUTOSTART").map(String::as_str),
            Some("false")
        );
        assert!(!got.contains_key("AUTH_TOKEN"));
        Ok(())
    }

    #[tokio::test]
    async fn a_shell_that_fails_or_hangs_leaves_the_process_environment() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path().to_string_lossy().into_owned();
        let process = env(&[
            ("HOME", &home),
            ("PATH", "/usr/bin:/bin"),
            ("ONLY_HERE", "1"),
        ]);
        let failing = fixed(process.clone(), &script(dir.path(), "fails", "exit 3")?);
        assert_eq!(
            failing.login_shell_env().await,
            Err(format!(
                "Shell {}/fails exited with code 3",
                dir.path().display()
            ))
        );
        assert_eq!(
            failing
                .tool_environment()
                .await
                .get("ONLY_HERE")
                .map(String::as_str),
            Some("1")
        );
        // A daemon keeps the pipe open and the shell never prints its closing delimiter.
        let hanging = fixed_with(
            process,
            &script(
                dir.path(),
                "hangs",
                "printf '__ORGANON_SHELL_ENV__A=1\\n'; sleep 30",
            )?,
            Duration::from_millis(300),
        );
        let started = Instant::now();
        assert_eq!(
            hanging.login_shell_env().await,
            Err("Shell env resolution timed out after 300ms".into())
        );
        assert!(started.elapsed() < Duration::from_secs(5));
        Ok(())
    }

    #[tokio::test]
    async fn after_a_shell_that_timed_out_the_fallback_answers_at_once() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path().to_string_lossy().into_owned();
        let process = env(&[
            ("HOME", &home),
            ("PATH", "/usr/bin:/bin"),
            ("ONLY_HERE", "1"),
        ]);
        let hangs = script(dir.path(), "hangs", "sleep 30")?;
        let hanging = fixed_with(process, &hangs, Duration::from_millis(300));
        let started = Instant::now();
        let first = hanging.tool_environment_once().await;
        assert!(
            started.elapsed() >= Duration::from_millis(300),
            "the first call waits"
        );
        assert_eq!(first.get("ONLY_HERE").map(String::as_str), Some("1"));
        let again = Instant::now();
        let second = hanging.tool_environment_once().await;
        assert!(
            again.elapsed() < Duration::from_millis(100),
            "the second answers at once"
        );
        assert_eq!(second, first);
        Ok(())
    }

    #[tokio::test]
    async fn a_shell_whose_daemon_holds_the_pipe_is_done_at_its_delimiter() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path().to_string_lossy().into_owned();
        let shell = script(
            dir.path(),
            "daemon",
            "sleep 5 &\nprintf '__ORGANON_SHELL_ENV__A=1\\n__ORGANON_SHELL_ENV__'",
        )?;
        let git_env = fixed(env(&[("HOME", &home), ("PATH", "/usr/bin:/bin")]), &shell);
        assert_eq!(git_env.login_shell_env().await, Ok(env(&[("A", "1")])));
        Ok(())
    }

    #[tokio::test]
    async fn an_https_remote_gets_an_askpass_with_its_token() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home)?;
        // The user's global git config answers every credential request.
        std::fs::write(
            home.join(".gitconfig"),
            "[credential]\n\thelper = \"!f() { echo username=fixture; echo password=fixture-token; }; f\"\n",
        )?;
        let home = home.to_string_lossy().into_owned();
        let tmp = dir.path().to_string_lossy().into_owned();
        let shell = script(
            dir.path(),
            "shell",
            r#"printf '__ORGANON_SHELL_ENV__'; /usr/bin/env; printf '__ORGANON_SHELL_ENV__'"#,
        )?;
        let path = std::env::var("PATH").unwrap_or_default();
        let git_env = fixed(
            env(&[("HOME", &home), ("PATH", &path), ("TMPDIR", &tmp)]),
            &shell,
        );
        let repo = dir.path().join("repo");
        let ok = std::process::Command::new("git")
            .args(["init", "-q"])
            .arg(&repo)
            .env("HOME", &home)
            .status()?
            .success()
            && std::process::Command::new("git")
                .args([
                    "remote",
                    "add",
                    "origin",
                    "https://git.example.test/acme/x.git",
                ])
                .current_dir(&repo)
                .env("HOME", &home)
                .status()?
                .success();
        assert!(ok);
        let got = git_env.for_repo(&repo.to_string_lossy()).await;
        assert_eq!(got.get("LC_ALL").map(String::as_str), Some("C"));
        assert_eq!(got.get("GIT_OPTIONAL_LOCKS").map(String::as_str), Some("0"));
        assert_eq!(
            got.get("GIT_TERMINAL_PROMPT").map(String::as_str),
            Some("0")
        );
        let askpass = got.get("GIT_ASKPASS").cloned().unwrap_or_default();
        assert!(
            askpass.starts_with(&format!("{tmp}/git-askpass-")),
            "{askpass}"
        );
        let ask = |prompt: &str| {
            std::process::Command::new(&askpass)
                .arg(prompt)
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        };
        assert_eq!(
            ask("Username for 'https://git.example.test': ")?,
            "x-access-token\n"
        );
        assert_eq!(
            ask("Password for 'https://x@git.example.test': ")?,
            "fixture-token\n"
        );
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&askpass)?.permissions().mode() & 0o777,
            0o700
        );
        // The same token keeps its script.
        let again = git_env.for_repo(&repo.to_string_lossy()).await;
        assert_eq!(again.get("GIT_ASKPASS"), Some(&askpass));
        Ok(())
    }

    #[tokio::test]
    async fn a_local_remote_gets_no_askpass() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path().to_string_lossy().into_owned();
        let shell = script(
            dir.path(),
            "shell",
            r#"printf '__ORGANON_SHELL_ENV__'; /usr/bin/env; printf '__ORGANON_SHELL_ENV__'"#,
        )?;
        let path = std::env::var("PATH").unwrap_or_default();
        let git_env = fixed(env(&[("HOME", &home), ("PATH", &path)]), &shell);
        let got = git_env.for_repo(&home).await;
        assert!(!got.contains_key("GIT_ASKPASS"));
        assert_eq!(got.get("HOME"), Some(&home));
        Ok(())
    }

    #[tokio::test]
    async fn a_host_with_a_terminal_never_starts_the_shell() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path().to_string_lossy().into_owned();
        let marker = dir.path().join("started");
        let shell = script(
            dir.path(),
            "shell",
            &format!("touch '{}'", marker.display()),
        )?;
        let mut git_env = GitEnv::new(
            env(&[
                ("HOME", &home),
                ("PATH", "/usr/bin:/bin"),
                ("ONLY_HERE", "1"),
            ]),
            ShellSource::Fixed(Some(shell)),
        );
        git_env.has_terminal = || true;
        let git_env: &'static GitEnv = Box::leak(Box::new(git_env));
        let got = git_env.tool_environment().await;
        assert_eq!(got.get("ONLY_HERE").map(String::as_str), Some("1"));
        assert!(!marker.exists());
        Ok(())
    }

    #[tokio::test]
    async fn callers_that_miss_at_once_share_one_shell() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path().to_string_lossy().into_owned();
        let count = dir.path().join("count");
        let shell = script(
            dir.path(),
            "shell",
            &format!(
                "echo x >> '{}'; sleep 0.3; printf '__ORGANON_SHELL_ENV__A=1\\n__ORGANON_SHELL_ENV__'",
                count.display()
            ),
        )?;
        let git_env = fixed(env(&[("HOME", &home), ("PATH", "/usr/bin:/bin")]), &shell);
        let (a, b, c) = tokio::join!(
            git_env.tool_environment(),
            git_env.tool_environment(),
            git_env.tool_environment()
        );
        assert_eq!(
            (a.get("A"), b.get("A"), c.get("A")),
            (
                Some(&"1".to_owned()),
                Some(&"1".to_owned()),
                Some(&"1".to_owned())
            )
        );
        assert_eq!(std::fs::read_to_string(&count)?.lines().count(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn an_old_snapshot_answers_while_a_new_one_is_read() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path().to_string_lossy().into_owned();
        let shell = script(
            dir.path(),
            "shell",
            "sleep 0.2; printf '__ORGANON_SHELL_ENV__A=new\\n__ORGANON_SHELL_ENV__'",
        )?;
        let git_env = fixed(env(&[("HOME", &home), ("PATH", "/usr/bin:/bin")]), &shell);
        let old = Instant::now()
            .checked_sub(SHELL_ENV_TTL + Duration::from_secs(1))
            .unwrap_or_else(Instant::now);
        if let Ok(mut snapshot) = git_env.snapshot.lock() {
            *snapshot = Some((old, env(&[("A", "old")])));
        }
        let started = Instant::now();
        assert_eq!(
            git_env
                .tool_environment()
                .await
                .get("A")
                .map(String::as_str),
            Some("old")
        );
        assert!(started.elapsed() < Duration::from_millis(150));
        for _ in 0..100 {
            if git_env
                .tool_environment()
                .await
                .get("A")
                .map(String::as_str)
                == Some("new")
            {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        panic!("the snapshot was not read again");
    }

    #[tokio::test]
    async fn a_missing_folder_is_not_kept_as_having_no_remote() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path().to_string_lossy().into_owned();
        let shell = script(
            dir.path(),
            "shell",
            r#"printf '__ORGANON_SHELL_ENV__'; /usr/bin/env; printf '__ORGANON_SHELL_ENV__'"#,
        )?;
        let path = std::env::var("PATH").unwrap_or_default();
        let git_env = fixed(env(&[("HOME", &home), ("PATH", &path)]), &shell);
        let repo = dir.path().join("later");
        let repo_path = repo.to_string_lossy().into_owned();
        let tool = git_env.tool_environment().await;
        assert_eq!(git_env.remote_url(&repo_path, &tool).await, None);
        let made = std::process::Command::new("git")
            .args(["init", "-q"])
            .arg(&repo)
            .status()?
            .success()
            && std::process::Command::new("git")
                .args(["remote", "add", "origin", "https://h.test/x.git"])
                .current_dir(&repo)
                .status()?
                .success();
        assert!(made);
        assert_eq!(
            git_env.remote_url(&repo_path, &tool).await,
            Some("https://h.test/x.git".into())
        );
        Ok(())
    }
}
