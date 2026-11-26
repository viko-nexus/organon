//! `git` index writes (trpc/router/git/git.ts, wave 3c, first part): `stageFile`,
//! `unstageFile`, `stageAll`, `unstageAll`, `discardChanges`, `discardAllUnstaged`,
//! `discardAllStaged` and `setBaseBranch`.
//!
//! git runs with this host's environment, which the desktop builds from the user's shell as it
//! does host-service's, plus what `createGitEnvResolver` pins (`LC_ALL=C`,
//! `GIT_OPTIONAL_LOCKS=0`, `GIT_TERMINAL_PROMPT=0`). A git command fails as simple-git fails
//! it: a non-zero exit with something on stderr. Each write here either changes nothing when
//! it fails, or can be run again from where it stopped, so a failure goes to the original,
//! which runs the same commands and gives its own error. After the write, the bridge marks the
//! workspace's git status as changed, as `invalidateStatus` does (`setBaseBranch` does not).

use serde_json::{Map, Value, json};

use super::git::{parse_status, safe_relative_path, worktree};
use super::{Answer, Ctx};
use crate::bridge::{Bridge, Message};
use crate::trpc::{Call, Output, procedure_error};

/// Runs `git <args>` in `cwd` as a write; `Err` when simple-git would reject, with the text its
/// error carries: stdout, then stderr.
async fn run(cwd: &str, args: &[&str]) -> Result<String, String> {
    let output = crate::git_binary::command()
        .args(args)
        .current_dir(cwd)
        .env("LC_ALL", "C")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.status.success() && !output.stderr.is_empty() {
        return Err(format!(
            "{stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(stdout)
}

/// `gitConfigWrite` (git/utils/config-write.ts): up to five tries while another writer holds
/// `.git/config.lock`, 30, 60, 120 and 240 ms apart.
async fn config_write(cwd: &str, args: &[&str]) -> Result<String, String> {
    let mut last = String::new();
    for attempt in 0..5u32 {
        match run(cwd, args).await {
            Ok(out) => return Ok(out),
            Err(e) if e.contains("could not lock config file") => last = e,
            Err(e) => return Err(e),
        }
        if attempt < 4 {
            tokio::time::sleep(std::time::Duration::from_millis(30 << attempt)).await;
        }
    }
    Err(last)
}

/// What failed once `discardAllStaged` had started writing.
enum Failure {
    Git(String),
    Io(std::io::Error, String),
}

/// `PERMISSION_MESSAGE_PATTERN` (runtime/path-state): `/operation not permitted|: permission
/// denied(?! \()/i`.
fn says_permission_denied(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("operation not permitted")
        || lower
            .match_indices(": permission denied")
            .any(|(at, m)| !lower[at + m.len()..].starts_with(" ("))
}

/// `inaccessiblePathMessage`.
fn inaccessible(path: Option<&str>) -> String {
    let hint = if cfg!(target_os = "macos") {
        " Allow Organon to access this location in System Settings > Privacy & Security > Files & Folders, then restart Organon."
    } else {
        ""
    };
    let subject = path.unwrap_or("a folder this action needs");
    format!("Organon does not have permission to read {subject}.{hint}")
}

/// The error the original answers when a step throws: simple-git's text as an
/// `INTERNAL_SERVER_ERROR`, which `permissionDeniedMiddleware` turns into `FORBIDDEN` for a
/// refused permission. Node words an fs error its own way; that text is approximated.
fn failure_answer(failure: Failure, path: &str) -> Answer {
    let (code, message) = match failure {
        Failure::Git(text) if says_permission_denied(&text) => ("FORBIDDEN", inaccessible(None)),
        Failure::Git(text) => ("INTERNAL_SERVER_ERROR", text),
        Failure::Io(e, at) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            ("FORBIDDEN", inaccessible(Some(&at)))
        }
        Failure::Io(e, at) => ("INTERNAL_SERVER_ERROR", format!("{e}, rm '{at}'")),
    };
    let (shape, meta) = procedure_error(code, &message, path);
    Answer::Error(shape, meta)
}

fn success() -> Answer {
    Answer::Value(Output::json(json!({ "success": true })))
}

/// The input object, its `workspaceId` and the bridge; `None` for the original.
fn input(ctx: &Ctx, call: &Call) -> Option<(Map<String, Value>, String, Bridge)> {
    let input = super::input::object(call)?;
    let id = input.get("workspaceId")?.as_str()?.to_owned();
    Some((input, id, ctx.bridge.clone()?))
}

/// `invalidateStatus` through the bridge, after the write.
async fn mark(bridge: &Bridge, workspace_id: String) {
    let message = Message::GitStatus {
        workspace_id: workspace_id.clone(),
    };
    if let Err(error) = bridge.publish(&[message]).await {
        eprintln!("[front-door] git status mark for {workspace_id} was not sent: {error:#}");
    }
}

/// `resolveStagingTargetPaths`: the file, and the rename's old path when it differs.
fn staging_paths(input: &Map<String, Value>) -> Option<Vec<String>> {
    let file = input.get("filePath")?.as_str()?;
    if !safe_relative_path(file) {
        return None;
    }
    let old = match input.get("oldPath") {
        None => None,
        Some(Value::String(old)) => Some(old.as_str()),
        Some(_) => return None,
    };
    match old {
        Some(old) if old != file => {
            safe_relative_path(old).then(|| vec![file.to_owned(), old.to_owned()])
        }
        _ => Some(vec![file.to_owned()]),
    }
}

/// `gitStagePathsTask`: `git --literal-pathspecs add -A|reset HEAD -- <paths>`.
async fn stage_paths(ctx: Ctx, call: Call, command: &[&str]) -> Answer {
    let Some((input, id, bridge)) = input(&ctx, &call) else {
        return Answer::Original;
    };
    let Some(paths) = staging_paths(&input) else {
        return Answer::Original;
    };
    let Some(root) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let mut args = vec!["--literal-pathspecs"];
    args.extend_from_slice(command);
    args.push("--");
    args.extend(paths.iter().map(String::as_str));
    if run(&root, &args).await.is_err() {
        return Answer::Original;
    }
    mark(&bridge, id).await;
    success()
}

pub async fn stage_file(ctx: Ctx, call: Call) -> Answer {
    stage_paths(ctx, call, &["add", "-A"]).await
}

pub async fn unstage_file(ctx: Ctx, call: Call) -> Answer {
    stage_paths(ctx, call, &["reset", "HEAD"]).await
}

/// A write of the whole worktree: each command in turn, then the mark.
async fn whole(ctx: Ctx, call: Call, commands: &[&[&str]]) -> Answer {
    let Some((_, id, bridge)) = input(&ctx, &call) else {
        return Answer::Original;
    };
    let Some(root) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    for command in commands {
        if run(&root, command).await.is_err() {
            return Answer::Original;
        }
    }
    mark(&bridge, id).await;
    success()
}

pub async fn stage_all(ctx: Ctx, call: Call) -> Answer {
    whole(ctx, call, &[&["add", "-A"]]).await
}

pub async fn unstage_all(ctx: Ctx, call: Call) -> Answer {
    whole(ctx, call, &[&["reset", "HEAD"]]).await
}

pub async fn discard_all_unstaged(ctx: Ctx, call: Call) -> Answer {
    whole(ctx, call, &[&["checkout", "--", "."], &["clean", "-fd"]]).await
}

/// `removeFromWorktree`: `rm(path, { recursive: true, force: true })`, which removes a
/// symlink itself and ignores a path that is gone.
fn remove(root: &str, relative: &str) -> std::io::Result<()> {
    let path = std::path::Path::new(root).join(relative);
    let result = match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&path),
        Ok(_) => std::fs::remove_file(&path),
        Err(e) => Err(e),
    };
    match result {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

async fn status(root: &str) -> Option<super::git::Status> {
    let raw = super::git::git(root, &["status", "--porcelain", "-b", "-u", "--null"])
        .await
        .ok()?;
    Some(parse_status(&raw))
}

pub async fn discard_changes(ctx: Ctx, call: Call) -> Answer {
    let Some((input, id, bridge)) = input(&ctx, &call) else {
        return Answer::Original;
    };
    let Some(file) = input
        .get("filePath")
        .and_then(Value::as_str)
        .filter(|f| safe_relative_path(f))
        .map(str::to_owned)
    else {
        return Answer::Original;
    };
    let Some(root) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let Some(status) = status(&root).await else {
        return Answer::Original;
    };
    let untracked = status
        .files
        .iter()
        .any(|f| f.index == "?" && f.working == "?" && f.path == file);
    let done = if untracked {
        remove(&root, &file).is_ok()
    } else {
        run(&root, &["checkout", "HEAD", "--", &file]).await.is_ok()
    };
    if !done {
        return Answer::Original;
    }
    mark(&bridge, id).await;
    success()
}

/// What `discardAllStaged` does with each file the index changed: (reset, checkout from HEAD,
/// delete), in the original's order.
fn staged_plan(status: &super::git::Status) -> (Vec<String>, Vec<String>, Vec<String>) {
    let (mut reset, mut checkout, mut delete) = (Vec::new(), Vec::new(), Vec::new());
    for f in status
        .files
        .iter()
        .filter(|f| f.index != " " && f.index != "?")
    {
        match f.index.as_str() {
            "A" | "C" => {
                reset.push(f.path.clone());
                delete.push(f.path.clone());
            }
            "R" => {
                reset.push(f.path.clone());
                delete.push(f.path.clone());
                if let Some(from) = f.from.as_ref().filter(|from| !from.is_empty()) {
                    reset.push(from.clone());
                    checkout.push(from.clone());
                }
            }
            _ => checkout.push(f.path.clone()),
        }
    }
    (reset, checkout, delete)
}

pub async fn discard_all_staged(ctx: Ctx, call: Call) -> Answer {
    let Some((_, id, bridge)) = input(&ctx, &call) else {
        return Answer::Original;
    };
    let Some(root) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let Some(status) = status(&root).await else {
        return Answer::Original;
    };
    let (reset, checkout, delete) = staged_plan(&status);
    // The original refuses an unsafe path partway, after git has run; none is taken here.
    if !delete.iter().all(|p| safe_relative_path(p)) {
        return Answer::Original;
    }
    // From here on a failure is answered, not handed on: the plan comes from the status, so
    // the original running it again after a partial write would plan less and report success.
    for (command, paths) in [
        (["reset", "HEAD"], &reset),
        (["checkout", "HEAD"], &checkout),
    ] {
        if paths.is_empty() {
            continue;
        }
        let mut args: Vec<&str> = command.to_vec();
        args.push("--");
        args.extend(paths.iter().map(String::as_str));
        if let Err(text) = run(&root, &args).await {
            return failure_answer(Failure::Git(text), &call.path);
        }
    }
    for path in &delete {
        if let Err(e) = remove(&root, path) {
            let at = crate::node_path::join(&[&root, path]);
            return failure_answer(Failure::Io(e, at), &call.path);
        }
    }
    mark(&bridge, id).await;
    success()
}

pub async fn set_base_branch(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = super::input::object(&call) else {
        return Answer::Original;
    };
    if !input.get("workspaceId").is_some_and(Value::is_string) {
        return Answer::Original;
    }
    let base = match input.get("baseBranch") {
        Some(Value::Null) => None,
        Some(Value::String(b)) => Some(b.clone()),
        _ => return Answer::Original,
    };
    let Some(root) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let current = super::git::git(&root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .await
        .unwrap_or_default();
    let current = crate::js::trim(&current);
    if current.is_empty() || current == "HEAD" {
        let (shape, meta) = procedure_error(
            "PRECONDITION_FAILED",
            "Cannot set base branch on detached HEAD",
            &call.path,
        );
        return Answer::Error(shape, meta);
    }
    let key = format!("branch.{current}.base");
    match base.as_deref().filter(|b| !b.is_empty()) {
        Some(branch) => {
            if config_write(&root, &["config", &key, branch])
                .await
                .is_err()
            {
                return Answer::Original;
            }
        }
        // The original swallows a failed unset (no such key, or a lock held throughout).
        None => {
            let _ = config_write(&root, &["config", "--unset", &key]).await;
        }
    }
    Answer::Value(Output::json(json!({ "baseBranch": base })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::procedures::git::StatusFile;

    fn file(path: &str, index: &str, from: Option<&str>) -> StatusFile {
        StatusFile {
            path: path.into(),
            index: index.into(),
            working: " ".into(),
            from: from.map(str::to_owned),
        }
    }

    #[test]
    fn staged_files_are_undone_as_the_original_plans_it() {
        let status = super::super::git::Status {
            current: Some("main".into()),
            files: vec![
                file("added.rs", "A", None),
                file("new.rs", "R", Some("old.rs")),
                file("copy.rs", "C", None),
                file("changed.rs", "M", None),
                file("gone.rs", "D", None),
                StatusFile {
                    working: "M".into(),
                    ..file("only-worktree.rs", " ", None)
                },
                StatusFile {
                    working: "?".into(),
                    ..file("untracked.rs", "?", None)
                },
            ],
        };
        let (reset, checkout, delete) = staged_plan(&status);
        assert_eq!(reset, ["added.rs", "new.rs", "old.rs", "copy.rs"]);
        assert_eq!(checkout, ["old.rs", "changed.rs", "gone.rs"]);
        assert_eq!(delete, ["added.rs", "new.rs", "copy.rs"]);
    }

    #[test]
    fn staging_paths_follow_resolve_staging_target_paths() {
        let paths = |v: Value| staging_paths(v.as_object().unwrap_or(&Map::new()));
        assert_eq!(
            paths(json!({ "filePath": "a.rs" })),
            Some(vec!["a.rs".into()])
        );
        assert_eq!(
            paths(json!({ "filePath": "a.rs", "oldPath": "a.rs" })),
            Some(vec!["a.rs".into()])
        );
        assert_eq!(
            paths(json!({ "filePath": "b.rs", "oldPath": "a.rs" })),
            Some(vec!["b.rs".into(), "a.rs".into()])
        );
        assert_eq!(paths(json!({ "filePath": "../x" })), None);
        assert_eq!(
            paths(json!({ "filePath": "b.rs", "oldPath": "/etc/x" })),
            None
        );
        assert_eq!(paths(json!({ "filePath": "b.rs", "oldPath": null })), None);
    }

    #[test]
    fn removing_takes_files_folders_and_links_and_ignores_what_is_gone() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().to_str().unwrap_or_default();
        std::fs::create_dir_all(dir.path().join("d/e"))?;
        std::fs::write(dir.path().join("d/e/f"), "x")?;
        std::fs::write(dir.path().join("t"), "x")?;
        std::os::unix::fs::symlink(dir.path().join("t"), dir.path().join("l"))?;
        remove(root, "d")?;
        remove(root, "l")?;
        remove(root, "missing")?;
        assert!(!dir.path().join("d").exists());
        assert!(std::fs::symlink_metadata(dir.path().join("l")).is_err());
        assert!(dir.path().join("t").exists());
        Ok(())
    }

    #[test]
    fn a_failure_after_a_write_answers_as_the_original_would() {
        let message = |answer: Answer| match answer {
            Answer::Error(shape, _) => (
                shape["data"]["code"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                shape["message"].as_str().unwrap_or_default().to_owned(),
            ),
            _ => (String::new(), String::new()),
        };
        let git = Failure::Git("Unstaged changes\nfatal: bad path\n".into());
        assert_eq!(
            message(failure_answer(git, "git.discardAllStaged")),
            (
                "INTERNAL_SERVER_ERROR".into(),
                "Unstaged changes\nfatal: bad path\n".into()
            )
        );
        let denied = Failure::Git("error: unable to unlink old 'a': Permission denied\n".into());
        let (code, text) = message(failure_answer(denied, "git.discardAllStaged"));
        assert_eq!(code, "FORBIDDEN");
        assert!(
            text.starts_with(
                "Organon does not have permission to read a folder this action needs."
            )
        );
        let not_this = Failure::Git("fatal: permission denied (publickey)\n".into());
        assert_eq!(
            message(failure_answer(not_this, "p")).0,
            "INTERNAL_SERVER_ERROR"
        );
        let io = Failure::Io(
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
            "/r/ro/a.txt".into(),
        );
        let (code, text) = message(failure_answer(io, "p"));
        assert_eq!(code, "FORBIDDEN");
        assert!(text.starts_with("Organon does not have permission to read /r/ro/a.txt."));
    }

    #[tokio::test]
    async fn the_mark_names_the_workspace() {
        let (base, seen) = crate::bridge::testing::server(axum::http::StatusCode::OK).await;
        let bridge = Bridge::new(&base, "s".into(), reqwest::Client::new());
        mark(&bridge, "w1".into()).await;
        let seen = seen.lock().map(|s| s.clone()).unwrap_or_default();
        assert_eq!(
            seen[0].1,
            json!({ "messages": [{ "kind": "gitStatus", "workspaceId": "w1" }] })
        );
    }

    #[tokio::test]
    async fn a_write_without_the_bridge_goes_to_the_original() {
        let call = Call {
            path: "git.stageAll".into(),
            input: Some(json!({ "json": { "workspaceId": "w" } })),
        };
        let ctx = super::super::tests::ctx(&[]);
        assert!(matches!(stage_all(ctx, call).await, Answer::Original));
    }
}
