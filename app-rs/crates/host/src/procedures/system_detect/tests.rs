use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use super::{RunError, detect_brew, detect_gh, detect_git};
use crate::procedures::{Answer, Caller};
use crate::trpc::Call;

const VERSION: &str = "git version 2.50.1 (Apple Git-155)\n";
const INSTALLER: &str =
    "/usr/bin/pgrep -f /System/Library/CoreServices/Install Command Line Developer Tools.app/";

fn failed(stderr: &str) -> Result<String, RunError> {
    Err(RunError {
        stderr: stderr.into(),
        message: "Command failed".into(),
        ..RunError::default()
    })
}

/// Canned answers by command line; anything else fails as unexpected.
struct Fake {
    answers: HashMap<&'static str, Result<String, RunError>>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    fn new(answers: Vec<(&'static str, Result<String, RunError>)>) -> Self {
        Self {
            answers: answers.into_iter().collect(),
            calls: Arc::default(),
        }
    }

    fn run(
        &self,
    ) -> impl Fn(
        &'static str,
        &'static [&'static str],
    ) -> BoxFuture<'static, Result<String, RunError>>
    + Sync
    + '_ {
        move |command, args| {
            let key = std::iter::once(command)
                .chain(args.iter().copied())
                .collect::<Vec<_>>()
                .join(" ");
            self.calls
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(key.clone());
            let answer = self
                .answers
                .get(key.as_str())
                .cloned()
                .unwrap_or_else(|| failed(&format!("unexpected: {key}")));
            Box::pin(async move { answer })
        }
    }

    fn called(&self, key: &str) -> bool {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|c| c == key)
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

fn files(existing: &'static [&'static str]) -> impl Fn(&Path) -> bool + Sync {
    move |path| existing.iter().any(|p| Path::new(p) == path)
}

fn git(installed: bool, version: Value, needs: bool, installer: bool, error: Value) -> Value {
    json!({
        "installed": installed,
        "version": version,
        "needsCommandLineTools": needs,
        "installerRunning": installer,
        "error": error,
    })
}

#[tokio::test]
async fn does_not_run_the_apple_stub_when_no_developer_tools_are_installed() {
    let fake = Fake::new(vec![
        ("/usr/bin/which git", Ok("/usr/bin/git\n".into())),
        (
            "/usr/bin/xcode-select -p",
            failed("xcode-select: error: unable to get active developer directory"),
        ),
        (INSTALLER, failed("")),
    ]);
    assert_eq!(
        detect_git(true, &fake.run(), &files(&[])).await,
        git(false, Value::Null, true, false, Value::Null)
    );
    assert!(!fake.called("git --version"));
}

#[tokio::test]
async fn reports_when_apple_s_installer_window_is_open() {
    let fake = Fake::new(vec![
        ("/usr/bin/which git", Ok("/usr/bin/git\n".into())),
        ("/usr/bin/xcode-select -p", failed("unable to get")),
        (INSTALLER, Ok("812\n".into())),
    ]);
    let result = detect_git(true, &fake.run(), &files(&[])).await;
    assert_eq!(result["needsCommandLineTools"], true);
    assert_eq!(result["installerRunning"], true);
}

#[tokio::test]
async fn treats_a_developer_directory_without_git_as_missing_tools() {
    let fake = Fake::new(vec![
        ("/usr/bin/which git", Ok("/usr/bin/git\n".into())),
        (
            "/usr/bin/xcode-select -p",
            Ok("/Library/Developer/CommandLineTools\n".into()),
        ),
        (INSTALLER, failed("")),
    ]);
    let result = detect_git(true, &fake.run(), &files(&[])).await;
    assert_eq!(result["needsCommandLineTools"], true);
    assert!(!fake.called("git --version"));
}

#[tokio::test]
async fn reports_git_from_the_command_line_tools() {
    let fake = Fake::new(vec![
        ("/usr/bin/which git", Ok("/usr/bin/git\n".into())),
        (
            "/usr/bin/xcode-select -p",
            Ok("/Library/Developer/CommandLineTools\n".into()),
        ),
        ("git --version", Ok(VERSION.into())),
    ]);
    let exists = files(&["/Library/Developer/CommandLineTools/usr/bin/git"]);
    assert_eq!(
        detect_git(true, &fake.run(), &exists).await,
        git(true, json!("2.50.1"), false, false, Value::Null)
    );
}

#[tokio::test]
async fn uses_a_git_outside_the_stub_without_asking_xcode_select() {
    let fake = Fake::new(vec![
        ("/usr/bin/which git", Ok("/usr/local/bin/git\n".into())),
        ("git --version", Ok("git version 2.51.0\n".into())),
    ]);
    assert_eq!(
        detect_git(true, &fake.run(), &files(&[])).await["installed"],
        true
    );
    assert!(!fake.called("/usr/bin/xcode-select -p"));
}

#[tokio::test]
async fn passes_on_the_reason_when_the_tools_exist_but_git_refuses_to_run() {
    let license = "You have not agreed to the Xcode license agreements. Please run 'sudo xcodebuild -license'.";
    let fake = Fake::new(vec![
        ("/usr/bin/which git", Ok("/usr/bin/git\n".into())),
        (
            "/usr/bin/xcode-select -p",
            Ok("/Applications/Xcode.app/Contents/Developer\n".into()),
        ),
        ("git --version", failed(&format!("{license}\n"))),
    ]);
    let exists = files(&["/Applications/Xcode.app/Contents/Developer/usr/bin/git"]);
    assert_eq!(
        detect_git(true, &fake.run(), &exists).await,
        git(false, Value::Null, false, false, json!(license))
    );
}

#[tokio::test]
async fn elsewhere_never_asks_xcode_select_and_hides_a_raw_spawn_error() {
    let fake = Fake::new(vec![("git --version", Ok(VERSION.into()))]);
    assert_eq!(
        detect_git(false, &fake.run(), &files(&[])).await["installed"],
        true
    );
    assert_eq!(fake.calls(), ["git --version"]);

    let missing = Fake::new(vec![(
        "git --version",
        Err(RunError {
            not_found: true,
            message: "spawn git ENOENT".into(),
            ..RunError::default()
        }),
    )]);
    assert_eq!(
        detect_git(false, &missing.run(), &files(&[])).await,
        git(false, Value::Null, false, false, Value::Null)
    );
}

#[tokio::test]
async fn gh_is_signed_in_by_either_status_form() {
    let fake = Fake::new(vec![
        (
            "gh --version",
            Ok("gh version 2.62.0 (2024-11-14)\nhttps://x\n".into()),
        ),
        ("gh auth status --hostname github.com", Ok(String::new())),
    ]);
    assert_eq!(
        detect_gh(&fake.run()).await,
        json!({ "installed": true, "authenticated": true, "version": "2.62.0", "path": "gh" })
    );
    let missing = Fake::new(vec![]);
    assert_eq!(
        detect_gh(&missing.run()).await,
        json!({ "installed": false, "authenticated": false, "version": null, "path": null })
    );
}

#[tokio::test]
async fn brew_reports_its_version() {
    let fake = Fake::new(vec![("brew --version", Ok("Homebrew 4.4.9\n".into()))]);
    assert_eq!(
        detect_brew(&fake.run()).await,
        json!({ "installed": true, "version": "4.4.9" })
    );
    let missing = Fake::new(vec![]);
    assert_eq!(
        detect_brew(&missing.run()).await,
        json!({ "installed": false, "version": null })
    );
}

#[tokio::test]
async fn a_relayed_caller_is_refused() {
    let relayed = Caller {
        relayed: true,
        ..Caller::default()
    };
    let call = Call {
        path: "system.detectGit".into(),
        input: None,
    };
    let Answer::Error(shape, _) = super::detect(super::Tool::Git, call, relayed).await else {
        panic!("not refused");
    };
    assert_eq!(shape["data"]["code"], "FORBIDDEN");
}

#[tokio::test]
async fn run_with_kills_the_whole_group_at_its_timeout() {
    let dir = tempfile::tempdir().expect("tempdir");
    let pid_file = dir.path().join("pid");
    let script = format!("sleep 30 & echo $! > '{}'; wait", pid_file.display());
    let env: crate::git_env::Env = std::env::vars().collect();
    let started = std::time::Instant::now();
    let result = super::run_with(
        &env,
        "/bin/sh",
        &["-c", &script],
        std::time::Duration::from_millis(500),
    )
    .await;
    assert!(result.is_err());
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    let pid = std::fs::read_to_string(&pid_file).expect("pid");
    let alive = || {
        std::process::Command::new("kill")
            .args(["-0", pid.trim()])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while alive() {
        assert!(
            std::time::Instant::now() < deadline,
            "sleep {pid} outlived the timeout"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
