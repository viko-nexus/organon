//! Opens a PTY and starts a shell on it as node-pty does on macOS: a helper (this binary's
//! `pty-daemon-exec`) becomes a session leader, takes the PTY as its controlling terminal and
//! execs the shell. The helper exists because `setsid` in a forked child needs unsafe code.

use anyhow::{Context, Result, bail};
use rustix::fd::OwnedFd;
use rustix::fs::{Mode, OFlags};
use rustix::io::FdFlags;
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{
    ControlModes, InputModes, LocalModes, OptionalActions, OutputModes, SpecialCodeIndex as V,
    Termios, Winsize, tcgetattr, tcsetattr, tcsetwinsize,
};
use serde_json::Value;
use std::io::ErrorKind;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Mutex, MutexGuard, PoisonError};

pub const EXEC_COMMAND: &str = "pty-daemon-exec";

/// macOS cannot open a PTY with close-on-exec set, so no child may start between the open and
/// the flag, or it would keep another session's PTY open.
static SPAWN: Mutex<()> = Mutex::new(());

/// Held by every child start in the daemon (shells and `ps`).
pub fn spawn_lock() -> MutexGuard<'static, ()> {
    SPAWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// node-pty's `UnixTerminal._sanitizeEnv`: dropped from the daemon's own environment.
const SANITIZED: [&str; 8] = [
    "TMUX",
    "TMUX_PANE",
    "STY",
    "WINDOW",
    "WINDOWID",
    "TERMCAP",
    "COLUMNS",
    "LINES",
];

/// An `open`'s `meta`: `{shell, argv, cwd?, env?, cols, rows, colors?}`.
pub struct Meta {
    pub shell: String,
    pub argv: Vec<String>,
    pub cwd: Option<String>,
    pub env: Option<Vec<(String, String)>>,
    pub cols: u16,
    pub rows: u16,
    pub colors: Option<Value>,
}

impl Meta {
    /// `SessionStore.add`: the renderer runs a light theme.
    pub fn light(&self) -> bool {
        let env = |key: &str| {
            self.env
                .iter()
                .flatten()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };
        env("TERM_THEME") == Some("light") || env("COLORFGBG") == Some("0;15")
    }
}

/// `validateDims`: a positive integer, with the Node daemon's message otherwise.
pub fn dimension(name: &str, value: &Value) -> Result<u16> {
    match value.as_u64().filter(|n| *n > 0) {
        Some(n) => Ok(u16::try_from(n).unwrap_or(u16::MAX)),
        None if value.is_null() => bail!("invalid {name}: undefined"),
        None => bail!("invalid {name}: {value}"),
    }
}

fn text(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

impl Meta {
    pub fn parse(meta: &Value) -> Result<Self> {
        let cols = dimension("cols", &meta["cols"])?;
        let rows = dimension("rows", &meta["rows"])?;
        let shell = meta["shell"]
            .as_str()
            .context("meta.shell must be a string")?;
        let argv = match &meta["argv"] {
            Value::Null => Vec::new(),
            Value::Array(args) => args.iter().map(text).collect(),
            _ => bail!("meta.argv must be an array"),
        };
        let env = meta["env"]
            .as_object()
            .map(|env| env.iter().map(|(k, v)| (k.clone(), text(v))).collect());
        Ok(Self {
            shell: shell.to_owned(),
            argv,
            cwd: meta["cwd"].as_str().map(str::to_owned),
            env,
            cols,
            rows,
            colors: meta.get("colors").cloned(),
        })
    }
}

fn check_cwd(cwd: &str) -> Result<()> {
    match std::fs::metadata(cwd) {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            bail!("spawn: cwd does not exist: {cwd} (workspace may have been deleted or moved)")
        }
        Err(error) => bail!("spawn: cwd not accessible: {cwd} ({error})"),
        Ok(stat) if !stat.is_dir() => bail!("spawn: cwd is not a directory: {cwd}"),
        Ok(_) => Ok(()),
    }
}

/// node-pty's termios for a new terminal (`pty.cc`, `PtyFork`).
fn node_pty_termios(mut t: Termios) -> Result<Termios> {
    t.input_modes = InputModes::ICRNL
        | InputModes::IXON
        | InputModes::IXANY
        | InputModes::IMAXBEL
        | InputModes::BRKINT
        | InputModes::IUTF8;
    t.output_modes = OutputModes::OPOST | OutputModes::ONLCR;
    t.control_modes = ControlModes::CREAD | ControlModes::CS8 | ControlModes::HUPCL;
    t.local_modes = LocalModes::ICANON
        | LocalModes::ISIG
        | LocalModes::IEXTEN
        | LocalModes::ECHO
        | LocalModes::ECHOE
        | LocalModes::ECHOK
        | LocalModes::ECHOKE
        | LocalModes::ECHOCTL;
    let codes = [
        (V::VEOF, 4),
        (V::VEOL, 0xff),
        (V::VEOL2, 0xff),
        (V::VERASE, 0x7f),
        (V::VWERASE, 23),
        (V::VKILL, 21),
        (V::VREPRINT, 18),
        (V::VINTR, 3),
        (V::VQUIT, 0x1c),
        (V::VSUSP, 26),
        (V::VSTART, 17),
        (V::VSTOP, 19),
        (V::VLNEXT, 22),
        (V::VDISCARD, 15),
        (V::VMIN, 1),
        (V::VTIME, 0),
    ];
    for (index, value) in codes {
        t.special_codes[index] = value;
    }
    #[cfg(target_os = "macos")]
    {
        t.special_codes[V::VDSUSP] = 25;
        t.special_codes[V::VSTATUS] = 20;
    }
    t.set_speed(38_400)?;
    Ok(t)
}

pub struct Spawned {
    /// Non-blocking and close-on-exec.
    pub master: OwnedFd,
    pub child: tokio::process::Child,
    pub pid: i32,
}

pub fn spawn(meta: &Meta) -> Result<Spawned> {
    if let Some(cwd) = &meta.cwd {
        check_cwd(cwd)?;
    }
    let cwd = match &meta.cwd {
        Some(cwd) => PathBuf::from(cwd),
        None => std::env::current_dir()?,
    };
    let helper = std::env::current_exe()
        .context("spawn: cannot find the daemon's own binary to start the shell helper")?;
    let _spawning = spawn_lock();
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY)?;
    rustix::io::fcntl_setfd(&master, FdFlags::CLOEXEC)?;
    rustix::fs::fcntl_setfl(&master, OFlags::NONBLOCK)?;
    grantpt(&master)?;
    unlockpt(&master)?;
    let name = ptsname(&master, Vec::new())?;
    let slave = rustix::fs::open(
        name.as_c_str(),
        OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    tcsetattr(
        &slave,
        OptionalActions::Now,
        &node_pty_termios(tcgetattr(&slave)?)?,
    )?;
    tcsetwinsize(
        &slave,
        Winsize {
            ws_row: meta.rows,
            ws_col: meta.cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )?;
    let mut command = tokio::process::Command::new(&helper);
    command
        .arg(EXEC_COMMAND)
        .arg(&meta.shell)
        .args(&meta.argv)
        .current_dir(&cwd)
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave));
    match &meta.env {
        Some(env) => {
            command.env_clear().envs(env.iter().map(|(k, v)| (k, v)));
        }
        None => {
            for name in SANITIZED {
                command.env_remove(name);
            }
        }
    }
    command.env("PWD", &cwd).env("TERM", "xterm-256color");
    let child = command.spawn().with_context(|| {
        format!(
            "spawn failed (shell={} cwd={} helper={})",
            meta.shell,
            cwd.display(),
            helper.display()
        )
    })?;
    // The command holds the parent's copies of the terminal side; the shell must hold the last.
    drop(command);
    let pid = child
        .id()
        .and_then(|pid| i32::try_from(pid).ok())
        .context("spawn: the shell has no pid")?;
    Ok(Spawned { master, child, pid })
}

/// The helper: `pty-daemon-exec <shell> [args…]`, started with the PTY as stdin, stdout and
/// stderr. Returns only when the exec failed. This argv is frozen: a running daemon starts the
/// binary now at its path, which after an install is a newer build that must still accept it.
pub fn exec_child(args: &[String]) -> Result<()> {
    let (shell, argv) = args
        .split_first()
        .context("usage: organon-next-host pty-daemon-exec <shell> [args…]")?;
    rustix::process::setsid().context("setsid")?;
    rustix::process::ioctl_tiocsctty(std::io::stdin()).context("TIOCSCTTY")?;
    let error = std::process::Command::new(shell).args(argv).exec();
    bail!("exec {shell} failed: {error}")
}
