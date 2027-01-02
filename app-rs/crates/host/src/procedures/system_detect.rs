//! `system.detectGit`, `detectGhCli` and `detectBrew` (phase 29-2, from desktop main's system
//! router): the tools onboarding needs, looked up with the login shell's `PATH`. They describe
//! this machine, so a relayed caller is refused.

use std::path::Path;
use std::process::Stdio;
use std::sync::LazyLock;
use std::time::Duration;

use futures_util::future::BoxFuture;
use regex::Regex;
use serde_json::{Value, json};

use super::{Answer, Caller};
use crate::git_env::Env;
use crate::trpc::{Call, Output, procedure_error};

const RUN_TIMEOUT: Duration = Duration::from_secs(5);
const APPLE_GIT_STUB_PATH: &str = "/usr/bin/git";
/// macOS cuts the process name to 15 characters ("Install Command"), so pgrep matches the path.
const COMMAND_LINE_TOOLS_INSTALLER_PATH: &str =
    "/System/Library/CoreServices/Install Command Line Developer Tools.app/";
const RELAYED: &str = "This machine's tools are only described to callers on this machine.";

/// A command that failed: not found, or its exit with what it wrote to stderr.
#[derive(Debug, Clone, Default)]
pub(super) struct RunError {
    pub not_found: bool,
    pub stderr: String,
    pub message: String,
}

type Run<'r> = dyn Fn(&'static str, &'static [&'static str]) -> BoxFuture<'static, Result<String, RunError>>
    + Sync
    + 'r;

fn version(pattern: &str) -> Option<Regex> {
    Regex::new(pattern).ok()
}

static GIT_VERSION: LazyLock<Option<Regex>> = LazyLock::new(|| version(r"git version (\S+)"));
static GH_VERSION: LazyLock<Option<Regex>> = LazyLock::new(|| version(r"gh version (\S+)"));
static BREW_VERSION: LazyLock<Option<Regex>> = LazyLock::new(|| version(r"Homebrew (\S+)"));

fn first_capture(pattern: &LazyLock<Option<Regex>>, text: &str) -> Option<String> {
    Some(
        pattern
            .as_ref()?
            .captures(text)?
            .get(1)?
            .as_str()
            .to_owned(),
    )
}

/// `execWithShellEnv`: `command` found on the login shell's `PATH`, stdout on a zero exit. It runs
/// in its own process group, killed whole at `timeout` with anything it started.
async fn run_with(
    env: &Env,
    command: &str,
    args: &[&str],
    timeout: Duration,
) -> Result<String, RunError> {
    let failed = || RunError {
        message: format!("Command failed: {command} {}", args.join(" ")),
        ..RunError::default()
    };
    let mut child = tokio::process::Command::new(command);
    child
        .args(args)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    let child = match child.spawn() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(RunError {
                not_found: true,
                ..failed()
            });
        }
        Err(error) => {
            return Err(RunError {
                message: error.to_string(),
                ..failed()
            });
        }
        Ok(child) => child,
    };
    let group = child
        .id()
        .and_then(|id| rustix::process::Pid::from_raw(i32::try_from(id).ok()?));
    // Pinned here, not moved into `timeout`, so the child is still ours when the group is killed:
    // dropping it first would SIGKILL only the child (`kill_on_drop`) and let it be reaped.
    let output = child.wait_with_output();
    tokio::pin!(output);
    let output = match tokio::time::timeout(timeout, &mut output).await {
        Err(_) => {
            if let Some(group) = group {
                let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
            }
            return Err(failed());
        }
        Ok(Err(error)) => {
            return Err(RunError {
                message: error.to_string(),
                ..failed()
            });
        }
        Ok(Ok(output)) => output,
    };
    if !output.status.success() {
        return Err(RunError {
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            ..failed()
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

async fn run_or_null(
    run: &Run<'_>,
    command: &'static str,
    args: &'static [&'static str],
) -> Option<String> {
    let stdout = run(command, args).await.ok()?;
    let trimmed = crate::js::trim(&stdout);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn failure_reason(error: &RunError) -> Option<String> {
    if error.not_found {
        return None;
    }
    let stderr = crate::js::trim(&error.stderr);
    let text = if stderr.is_empty() {
        error.message.as_str()
    } else {
        stderr
    };
    let line = crate::js::trim(text.split('\n').next().unwrap_or_default());
    (!line.is_empty()).then(|| line.to_owned())
}

fn git_result(
    installed: bool,
    version: Option<String>,
    needs_tools: bool,
    installer_running: bool,
    error: Option<String>,
) -> Value {
    json!({
        "installed": installed,
        "version": version,
        "needsCommandLineTools": needs_tools,
        "installerRunning": installer_running,
        "error": error,
    })
}

/// `detectGit`: on macOS Apple's `/usr/bin/git` stub opens the "install command line developer
/// tools" prompt when the tools are missing, so they are checked before git runs.
pub(super) async fn detect_git(
    darwin: bool,
    run: &Run<'_>,
    file_exists: &(dyn Fn(&Path) -> bool + Sync),
) -> Value {
    if darwin {
        let git_path = run_or_null(run, "/usr/bin/which", &["git"]).await;
        if git_path.as_deref().is_none_or(|p| p == APPLE_GIT_STUB_PATH) {
            let developer_dir = run_or_null(run, "/usr/bin/xcode-select", &["-p"]).await;
            let has_git =
                developer_dir.is_some_and(|dir| file_exists(&Path::new(&dir).join("usr/bin/git")));
            if !has_git {
                // pgrep exits 1 when nothing matches.
                let installer = run_or_null(
                    run,
                    "/usr/bin/pgrep",
                    &["-f", COMMAND_LINE_TOOLS_INSTALLER_PATH],
                )
                .await;
                return git_result(false, None, true, installer.is_some(), None);
            }
        }
    }
    match run("git", &["--version"]).await {
        Ok(stdout) => git_result(
            true,
            first_capture(&GIT_VERSION, &stdout),
            false,
            false,
            None,
        ),
        Err(error) => git_result(false, None, false, false, failure_reason(&error)),
    }
}

/// `detectGhCli`: `gh` on the shell's `PATH`, and whether it is signed in to github.com.
pub(super) async fn detect_gh(run: &Run<'_>) -> Value {
    let Ok(stdout) = run("gh", &["--version"]).await else {
        return json!({ "installed": false, "authenticated": false, "version": null, "path": null });
    };
    let first = crate::js::trim(stdout.split('\n').next().unwrap_or_default()).to_owned();
    let version = first_capture(&GH_VERSION, &first);
    // `--active` needs gh 2.40 or later; both forms exit non-zero when signed out.
    let authenticated = run(
        "gh",
        &["auth", "status", "--active", "--hostname", "github.com"],
    )
    .await
    .is_ok()
        || run("gh", &["auth", "status", "--hostname", "github.com"])
            .await
            .is_ok();
    json!({ "installed": true, "authenticated": authenticated, "version": version, "path": "gh" })
}

pub(super) async fn detect_brew(run: &Run<'_>) -> Value {
    match run("brew", &["--version"]).await {
        Ok(stdout) => {
            json!({ "installed": true, "version": first_capture(&BREW_VERSION, &stdout) })
        }
        Err(_) => json!({ "installed": false, "version": null }),
    }
}

#[derive(Clone, Copy)]
pub enum Tool {
    Git,
    Gh,
    Brew,
}

pub async fn detect(tool: Tool, call: Call, caller: Caller) -> Answer {
    if caller.relayed {
        let (shape, meta) = procedure_error("FORBIDDEN", RELAYED, &call.path);
        return Answer::Error(shape, meta);
    }
    let env = crate::git_env::tool_env().await;
    let run = |command: &'static str, args: &'static [&'static str]| -> BoxFuture<'static, _> {
        let env = env.clone();
        Box::pin(async move { run_with(&env, command, args, RUN_TIMEOUT).await })
    };
    let value = match tool {
        Tool::Git => detect_git(cfg!(target_os = "macos"), &run, &|path| path.exists()).await,
        Tool::Gh => detect_gh(&run).await,
        Tool::Brew => detect_brew(&run).await,
    };
    Answer::Value(Output::json(value))
}

#[cfg(test)]
mod tests;
