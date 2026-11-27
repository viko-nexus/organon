//! Which git to run, and with what environment. On macOS `/usr/bin/git` is a shim: on every
//! call it asks `xcrun` for the developer tools' git (about 17 ms each on this Mac), adds
//! `SDKROOT`, `CPATH`, `LIBRARY_PATH` and `MANPATH` to its environment and runs it. When `PATH`
//! leads to that shim, this does the same work once: the same git with the same environment.
//! Anything that could make the two differ keeps plain `git`. Organon's host-service does the
//! same (`runtime/git/git-binary.ts`).

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, RwLock};
use std::time::{Duration, Instant};

const APPLE_GIT_SHIM: &str = "/usr/bin/git";
/// What `execvp` searches when there is no `PATH`.
const DEFAULT_PATH: &str = "/usr/bin:/bin";
/// Prints the environment git gives its child processes, NUL-separated.
const ENV_PROBE: [&str; 3] = ["-c", "alias.organon-env=!/usr/bin/env -0", "organon-env"];
/// How often the answer is checked against the active developer directory.
const RECHECK: Duration = Duration::from_secs(60);
/// A lookup step that takes longer is given up (git-binary.ts uses the same limit).
const RUN_TIMEOUT: Duration = Duration::from_secs(5);

/// Runs `program` in `/` and collects its output, killing it after `timeout`. Called on the
/// lookup thread only; the pipes are drained on threads of their own so a child that writes a
/// lot cannot stall on a full pipe.
fn run_with_timeout(program: &Path, args: &[&str], timeout: Duration) -> Option<Output> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = std::process::Command::new(program)
        .args(args)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            bytes
        })
    };
    let stdout = drain(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let stderr = drain(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() < timeout => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    // After a kill a grandchild may still hold the pipes open: leave the drain threads be.
    let status = status?;
    let (stdout, stderr) = (stdout.join().ok()?, stderr.join().ok()?);
    Some(Output {
        status,
        stdout,
        stderr,
    })
}

/// The developer tools' git and what the shim adds to its environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectGit {
    pub binary: PathBuf,
    pub extra_env: BTreeMap<OsString, OsString>,
    pub developer_dir: PathBuf,
}

/// What [`find_direct_git`] needs from the system; a trait so tests can fake a Mac.
pub trait System {
    fn is_macos(&self) -> bool;
    fn is_executable(&self, path: &Path) -> bool;
    /// Runs `program` in `/` with the process environment; `None` when it cannot start.
    fn run(&self, program: &Path, args: &[&str]) -> Option<Output>;
    fn var(&self, name: &str) -> Option<OsString>;
}

struct RealSystem;

impl System for RealSystem {
    fn is_macos(&self) -> bool {
        cfg!(target_os = "macos")
    }

    fn is_executable(&self, path: &Path) -> bool {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }

    fn run(&self, program: &Path, args: &[&str]) -> Option<Output> {
        run_with_timeout(program, args, RUN_TIMEOUT)
    }

    fn var(&self, name: &str) -> Option<OsString> {
        std::env::var_os(name)
    }
}

fn stdout_line(output: Option<Output>) -> Option<PathBuf> {
    let output = output.filter(|o| o.status.success())?;
    let line = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!line.is_empty()).then(|| PathBuf::from(line))
}

fn developer_dir(system: &dyn System) -> Option<PathBuf> {
    stdout_line(system.run(Path::new("/usr/bin/xcode-select"), &["-p"]))
}

/// Whether running plain `git` reaches the shim, whatever the working directory.
fn path_leads_to_shim(system: &dyn System) -> bool {
    let path = system.var("PATH").unwrap_or_else(|| DEFAULT_PATH.into());
    for dir in std::env::split_paths(&path) {
        // execvp resolves empty and relative entries against the child's cwd.
        if dir.as_os_str().is_empty() || dir.is_relative() {
            return false;
        }
        let candidate = dir.join("git");
        if system.is_executable(&candidate) {
            return candidate == Path::new(APPLE_GIT_SHIM);
        }
    }
    false
}

fn parse_env(stdout: &[u8]) -> BTreeMap<OsString, OsString> {
    use std::os::unix::ffi::OsStrExt;
    stdout
        .split(|b| *b == 0)
        .filter_map(|entry| {
            let eq = entry.iter().position(|b| *b == b'=').filter(|eq| *eq > 0)?;
            Some((
                OsStr::from_bytes(&entry[..eq]).into(),
                OsStr::from_bytes(&entry[eq + 1..]).into(),
            ))
        })
        .collect()
}

/// The git the shim would run, with the variables it would add; `None` keeps plain `git`.
pub fn find_direct_git(system: &dyn System) -> Option<DirectGit> {
    if !system.is_macos()
        || system.var("xcrun_log").is_some()
        || system.var("xcrun_verbose").is_some()
    {
        return None;
    }
    if !path_leads_to_shim(system) {
        return None;
    }
    // Without the developer tools both the shim and xcrun open Apple's install prompt; the
    // desktop app's git check asks `xcode-select -p` first for the same reason.
    let developer_dir = developer_dir(system)?;
    if !system.is_executable(&developer_dir.join("usr/bin/git")) {
        return None;
    }
    let binary = stdout_line(system.run(Path::new("/usr/bin/xcrun"), &["--find", "git"]))?;
    if binary == Path::new(APPLE_GIT_SHIM) || !system.is_executable(&binary) {
        return None;
    }
    let via_shim = system
        .run(Path::new(APPLE_GIT_SHIM), &ENV_PROBE)
        .filter(|o| o.status.success())?;
    let direct = system
        .run(&binary, &ENV_PROBE)
        .filter(|o| o.status.success())?;
    if via_shim.stderr != direct.stderr {
        return None;
    }
    let shim_env = parse_env(&via_shim.stdout);
    let direct_env = parse_env(&direct.stdout);
    // A variable the shim removes cannot be copied by adding variables.
    if shim_env.is_empty() || direct_env.keys().any(|key| !shim_env.contains_key(key)) {
        return None;
    }
    let extra_env = shim_env
        .into_iter()
        .filter(|(key, value)| direct_env.get(key) != Some(value))
        .collect();
    Some(DirectGit {
        binary,
        extra_env,
        developer_dir,
    })
}

/// The last answer and when it was found; `None` until the first lookup finishes.
type Slot = Option<(Instant, Option<Arc<DirectGit>>)>;

struct State {
    direct: RwLock<Slot>,
    looking_up: AtomicBool,
}

static STATE: LazyLock<State> = LazyLock::new(|| State {
    direct: RwLock::new(None),
    looking_up: AtomicBool::new(false),
});

/// Looks up on a thread of its own, so no git call waits for it. A recheck costs one
/// `xcode-select -p` when the developer directory is unchanged.
fn look_up(current: Option<Arc<DirectGit>>) {
    if STATE.looking_up.swap(true, Ordering::AcqRel) {
        return;
    }
    let started = std::thread::Builder::new()
        .name("git-binary".into())
        .spawn(move || {
            let next = match current {
                Some(direct)
                    if developer_dir(&RealSystem).as_ref() == Some(&direct.developer_dir) =>
                {
                    Some(direct)
                }
                _ => find_direct_git(&RealSystem).map(Arc::new),
            };
            if let Ok(mut slot) = STATE.direct.write() {
                *slot = Some((Instant::now(), next));
            }
            STATE.looking_up.store(false, Ordering::Release);
        });
    if started.is_err() {
        STATE.looking_up.store(false, Ordering::Release);
    }
}

/// A `git` command for every git call in the host: the direct git with the shim's
/// environment, or plain `git`.
/// Until the first lookup finishes it is plain `git`: the same git through the shim, slower.
/// Values only this host and the desktop share: the host's secret, the cloud token and the
/// browser bridge's secret. host-service runs git with its login shell's environment
/// (`createGitEnvResolver`), not its own, so git and the hooks it runs never see them.
pub(crate) const PRIVATE_ENV: [&str; 3] =
    ["HOST_SERVICE_SECRET", "AUTH_TOKEN", "BROWSER_BRIDGE_SECRET"];

pub fn command() -> tokio::process::Command {
    let mut command = match direct() {
        Some(direct) => {
            let mut command = tokio::process::Command::new(&direct.binary);
            command.envs(&direct.extra_env);
            command
        }
        // Tools removed while the host runs: let the shim report it.
        None => tokio::process::Command::new("git"),
    };
    for key in PRIVATE_ENV {
        command.env_remove(key);
    }
    command
}

/// What the shim's choice of git and its variables depend on (`KEY_VARIABLES`, git-binary.ts).
const KEY_VARIABLES: [&str; 10] = [
    "PATH",
    "DEVELOPER_DIR",
    "TOOLCHAINS",
    "SDKROOT",
    "CPATH",
    "LIBRARY_PATH",
    "MANPATH",
    "xcrun_log",
    "xcrun_nocache",
    "xcrun_verbose",
];

/// git with `env` as its whole environment, as simple-git runs it (`gitLaunch(env)`). The
/// direct git was found for this process's environment, so it is used only when `env` holds
/// the same values for everything the shim reads; otherwise plain `git`, found on `env`'s
/// `PATH`, lets the shim choose for `env` itself.
pub fn command_with_env(env: &BTreeMap<String, String>) -> tokio::process::Command {
    let same_tools = KEY_VARIABLES
        .iter()
        .all(|key| env.get(*key).map(OsString::from) == std::env::var_os(key));
    let direct = direct().filter(|_| same_tools);
    let mut command = match &direct {
        Some(direct) => tokio::process::Command::new(&direct.binary),
        None => tokio::process::Command::new("git"),
    };
    command.env_clear().envs(env);
    if let Some(direct) = direct {
        command.envs(&direct.extra_env);
    }
    for key in PRIVATE_ENV {
        command.env_remove(key);
    }
    command
}

/// The direct git while it is still there; starts a lookup when there is no answer yet or it
/// is due a recheck.
fn direct() -> Option<Arc<DirectGit>> {
    let slot = STATE
        .direct
        .read()
        .map(|slot| slot.clone())
        .unwrap_or_default();
    let direct = match slot {
        None => {
            look_up(None);
            None
        }
        Some((checked, direct)) => {
            if checked.elapsed() >= RECHECK {
                look_up(direct.clone());
            }
            direct
        }
    };
    direct.filter(|d| RealSystem.is_executable(&d.binary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;
    use std::process::ExitStatus;

    const CLT_GIT: &str = "/Library/Developer/CommandLineTools/usr/bin/git";

    #[test]
    fn git_never_sees_the_host_s_private_values() {
        let command = command();
        let removed: Vec<String> = command
            .as_std()
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(key, _)| key.to_string_lossy().into_owned())
            .collect();
        for key in ["HOST_SERVICE_SECRET", "AUTH_TOKEN", "BROWSER_BRIDGE_SECRET"] {
            assert!(removed.iter().any(|k| k == key), "{key} reaches git");
        }
    }

    struct FakeMac {
        vars: BTreeMap<&'static str, &'static str>,
        executables: Vec<&'static str>,
        developer_dir: Option<&'static str>,
        xcrun: Option<&'static str>,
        shim_env: &'static str,
        shim_stderr: &'static str,
        calls: std::cell::RefCell<Vec<String>>,
    }

    fn mac() -> FakeMac {
        FakeMac {
            vars: BTreeMap::from([("PATH", "/usr/bin:/bin")]),
            executables: vec!["/usr/bin/git", CLT_GIT],
            developer_dir: Some("/Library/Developer/CommandLineTools"),
            xcrun: Some(CLT_GIT),
            shim_env: "HOME=/h\0SDKROOT=/sdk\0",
            shim_stderr: "",
            calls: Default::default(),
        }
    }

    fn output(stdout: &str, stderr: &str, ok: bool) -> Output {
        Output {
            status: ExitStatus::from_raw(if ok { 0 } else { 256 }),
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
        }
    }

    impl System for FakeMac {
        fn is_macos(&self) -> bool {
            true
        }
        fn is_executable(&self, path: &Path) -> bool {
            self.executables.iter().any(|e| Path::new(e) == path)
        }
        fn run(&self, program: &Path, args: &[&str]) -> Option<Output> {
            let program = program.to_string_lossy().into_owned();
            self.calls.borrow_mut().push(program.clone());
            Some(match program.as_str() {
                "/usr/bin/xcode-select" => output(
                    self.developer_dir.unwrap_or(""),
                    "",
                    self.developer_dir.is_some(),
                ),
                "/usr/bin/xcrun" => output(self.xcrun.unwrap_or(""), "", self.xcrun.is_some()),
                "/usr/bin/git" if args == ENV_PROBE => {
                    output(self.shim_env, self.shim_stderr, true)
                }
                _ => output("HOME=/h\0", "", true),
            })
        }
        fn var(&self, name: &str) -> Option<OsString> {
            self.vars.get(name).map(OsString::from)
        }
    }

    #[test]
    fn finds_the_direct_git_and_the_shims_variables() {
        let fake = mac();
        let direct = find_direct_git(&fake).expect("direct git");
        assert_eq!(direct.binary, Path::new(CLT_GIT));
        assert_eq!(
            direct.extra_env,
            BTreeMap::from([("SDKROOT".into(), "/sdk".into())])
        );
        assert_eq!(
            *fake.calls.borrow(),
            [
                "/usr/bin/xcode-select",
                "/usr/bin/xcrun",
                "/usr/bin/git",
                CLT_GIT
            ]
        );
    }

    #[test]
    fn keeps_plain_git_where_the_two_could_differ() {
        let cases: Vec<FakeMac> = vec![
            FakeMac {
                executables: vec!["/opt/homebrew/bin/git", "/usr/bin/git", CLT_GIT],
                vars: BTreeMap::from([("PATH", "/opt/homebrew/bin:/usr/bin")]),
                ..mac()
            },
            FakeMac {
                vars: BTreeMap::from([("PATH", ":/usr/bin")]),
                ..mac()
            },
            FakeMac {
                vars: BTreeMap::from([("PATH", "bin:/usr/bin")]),
                ..mac()
            },
            FakeMac {
                vars: BTreeMap::from([("PATH", "/usr/bin"), ("xcrun_log", "1")]),
                ..mac()
            },
            FakeMac {
                developer_dir: None,
                ..mac()
            },
            FakeMac {
                executables: vec!["/usr/bin/git"],
                ..mac()
            },
            FakeMac {
                xcrun: None,
                ..mac()
            },
            FakeMac {
                xcrun: Some("/usr/bin/git"),
                ..mac()
            },
            FakeMac {
                shim_stderr: "git: error: Failed to open property list\n",
                ..mac()
            },
            FakeMac {
                shim_env: "SDKROOT=/sdk\0",
                ..mac()
            },
            FakeMac {
                shim_env: "",
                ..mac()
            },
        ];
        for fake in cases {
            assert_eq!(find_direct_git(&fake), None);
        }
    }

    #[test]
    fn no_xcrun_without_developer_tools() {
        let fake = FakeMac {
            developer_dir: None,
            ..mac()
        };
        assert_eq!(find_direct_git(&fake), None);
        assert_eq!(*fake.calls.borrow(), ["/usr/bin/xcode-select"]);
    }

    #[test]
    fn a_hung_lookup_step_is_killed() {
        let started = Instant::now();
        let out = run_with_timeout(Path::new("/bin/sleep"), &["10"], Duration::from_millis(100));
        assert!(out.is_none());
        assert!(started.elapsed() < Duration::from_secs(2));
        let out =
            run_with_timeout(Path::new("/bin/echo"), &["hi"], RUN_TIMEOUT).expect("echo runs");
        assert_eq!(out.stdout, b"hi\n");
    }

    #[test]
    fn unset_path_searches_the_default() {
        let fake = FakeMac {
            vars: BTreeMap::new(),
            ..mac()
        };
        assert!(find_direct_git(&fake).is_some());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn on_this_mac_git_sees_the_shims_environment() {
        let Some(direct) = find_direct_git(&RealSystem) else {
            return;
        };
        let run = |program: &Path, extra: &BTreeMap<OsString, OsString>| {
            let out = std::process::Command::new(program)
                .args(ENV_PROBE)
                .envs(extra)
                .current_dir("/")
                .output()
                .expect("git runs");
            parse_env(&out.stdout)
        };
        assert_eq!(
            run(&direct.binary, &direct.extra_env),
            run(Path::new(APPLE_GIT_SHIM), &BTreeMap::new())
        );
    }
}
