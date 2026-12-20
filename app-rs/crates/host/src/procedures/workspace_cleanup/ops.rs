//! The disk and git steps `destroy` takes (`runDestroyPhases` steps 3b to 5,
//! workspace-cleanup.ts), and the texts it builds from their results.

use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use rusqlite::OptionalExtension;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::git_env::Env;
use crate::js;

/// `cleanupGitOps.removeWorktree`'s worker-pool limit.
const REMOVE_TIMEOUT: Duration = Duration::from_secs(120);
/// The worker pool's `DEFAULT_TIMEOUT_MS`, which `deleteLocalBranch` takes.
const BRANCH_TIMEOUT: Duration = Duration::from_secs(60);

const EACCES: i32 = 13;

/// The worker pool's timeout error (`WorkerTaskRunner.handleTaskTimeout`).
fn timed_out(task: &str, limit: Duration, phase: Option<&str>) -> String {
    let phase = phase
        .map(|p| format!(" in phase \"{p}\""))
        .unwrap_or_default();
    format!(
        "[host-worker] Task \"{task}\" timed out after {}ms{phase}",
        limit.as_millis()
    )
}

/// Bytes, so a path that is not UTF-8 never compares equal to another by accident.
fn strictly_inside(path: &Path, root: &Path) -> bool {
    let (path, root) = (path.as_os_str().as_bytes(), root.as_os_str().as_bytes());
    path != root && path.starts_with(root) && path.get(root.len()) == Some(&b'/')
}

fn absolute(path: &str) -> PathBuf {
    js::resolve(&std::env::current_dir().unwrap_or_default(), path)
}

/// `isInsideSessionsRoot` (shared/session-paths.ts): strictly inside `<app home>/sessions`, both
/// sides through `realpath`. Reads the disk.
#[allow(dead_code, reason = "destroy (6-4e-3b-3) calls it")]
pub(super) fn is_inside_sessions_root(path: &str, app_home: &str) -> bool {
    let root = super::normalize(&crate::node_path::join(&[app_home, "sessions"]));
    strictly_inside(&super::normalize(path), &root)
}

/// `normalizePath` (shared/worktree-paths.ts): `realpath`, else the real parent with the leaf.
fn canonical(path: &str) -> PathBuf {
    let abs = absolute(path);
    if let Ok(real) = std::fs::canonicalize(&abs) {
        return real;
    }
    match (abs.parent(), abs.file_name()) {
        (Some(parent), Some(leaf)) => {
            std::fs::canonicalize(parent).map_or(abs.clone(), |p| p.join(leaf))
        }
        _ => abs,
    }
}

/// `toFolderName` (shared/worktree-paths.ts).
fn folder_name(project_name: &str) -> String {
    static DEVICE: LazyLock<Option<regex::Regex>> = LazyLock::new(|| {
        // JavaScript's `.` stops at U+2028 and U+2029; `\n` and `\r` are gone by here.
        regex::Regex::new(r"(?i)^(con|prn|aux|nul|com[0-9]|lpt[0-9])(\.[^\x{2028}\x{2029}]*)?$")
            .ok()
    });
    let nfc = icu_normalizer::ComposingNormalizerBorrowed::new_nfc().normalize(project_name);
    let mut collapsed = String::new();
    for c in nfc.chars() {
        let c = if "<>:\"/\\|?*".contains(c) || u32::from(c) < 0x20 {
            '-'
        } else {
            c
        };
        if js::is_space(c) {
            if !collapsed.ends_with(' ') {
                collapsed.push(' ');
            }
            continue;
        }
        collapsed.push(c);
    }
    // shortcut: a surrogate pair at the 80-unit cut is dropped whole where JavaScript keeps half
    // of it; such a folder fails the guard (left on disk), never passes it wrongly.
    let name = js::slice_utf16(&collapsed, 80).trim_matches(['.', ' ']);
    if DEVICE.as_ref().is_some_and(|d| d.is_match(name)) {
        format!("_{name}")
    } else {
        name.to_owned()
    }
}

/// `projectWorktreesFolderCandidates`: the name's folder, its suffixed form, and the id.
fn folder_candidates(project_id: &str, project_name: &str) -> Vec<String> {
    let folder = folder_name(project_name);
    if folder.is_empty() {
        return vec![project_id.to_owned()];
    }
    let suffixed = format!("{folder}-{}", js::slice_utf16(project_id, 8));
    vec![folder, suffixed, project_id.to_owned()]
}

/// `isInsideProjectWorktreesRoot` (shared/worktree-paths.ts): strictly inside one of the
/// project's folders under `base_dir` (the project's `worktreeBaseDir`, else the host's, else
/// `<app home>/worktrees`), every prefix canonicalised so a symlinked folder cannot widen it.
/// Reads the disk.
#[allow(dead_code, reason = "destroy (6-4e-3b-3) calls it")]
pub(super) fn is_inside_project_worktrees_root(
    path: &str,
    project_id: &str,
    project_name: &str,
    base_dir: Option<&str>,
    app_home: &str,
) -> bool {
    let base_dir = base_dir.map_or_else(
        || crate::node_path::join(&[app_home, "worktrees"]),
        str::to_owned,
    );
    let base = canonical(&base_dir);
    let resolved = canonical(path);
    folder_candidates(project_id, project_name)
        .iter()
        .any(|folder| {
            let root = js::resolve(&absolute(&base_dir), folder);
            let root = canonical(&root.to_string_lossy());
            strictly_inside(&root, &base) && strictly_inside(&resolved, &root)
        })
}

/// `getHostWorktreeBaseDir`, read only: `None` when there is no settings row yet, which the
/// original inserts first (from `ORGANON_LEGACY_WORKTREE_BASE_DIR`), so the caller hands over.
#[allow(dead_code, reason = "destroy (6-4e-3b-3) calls it")]
pub(super) fn host_worktree_base_dir(
    conn: &rusqlite::Connection,
) -> rusqlite::Result<Option<Option<String>>> {
    conn.query_row(
        "select worktree_base_dir from host_settings where id = 1",
        [],
        |r| r.get(0),
    )
    .optional()
}

/// What `git worktree remove` left: `gitWorktreeRemoveTask`'s result.
#[derive(Debug, PartialEq)]
#[allow(dead_code, reason = "destroy (6-4e-3b-3) calls it")]
pub(super) struct Removed {
    /// git still lists the worktree: removal failed.
    pub still_registered: bool,
    /// `git worktree remove`'s error, trimmed; the folder may still be there even when
    /// unregistered.
    pub remove_error: Option<String>,
}

/// `cleanupGitOps.removeWorktree`: `worktree remove [--force --force] <realpath>` in `repo`, then
/// `worktree list --porcelain` decides `still_registered`. `Err` is the task failing, so the
/// state is unknown: a failed list, or the 120 s limit (git is killed). The saga reports it as
/// `Failed to verify worktree removal at {worktree}: {err}`.
#[allow(dead_code, reason = "destroy (6-4e-3b-3) calls it")]
pub(super) async fn remove_worktree(
    env: &Env,
    repo: &str,
    worktree: &str,
    force: bool,
) -> Result<Removed, String> {
    let deadline = tokio::time::Instant::now() + REMOVE_TIMEOUT;
    let late = |phase: &str| timed_out("git/removeWorktree", REMOVE_TIMEOUT, Some(phase));
    let path = worktree.to_owned();
    // `normalizeWorktreePath`: git registers the canonical path (macOS `/var` is `/private/var`).
    let target = tokio::time::timeout_at(
        deadline,
        tokio::task::spawn_blocking(move || super::normalize(&path)),
    )
    .await
    .map_err(|_| late("resolve-path"))?
    .map_err(|e| e.to_string())?;
    let target = target.to_string_lossy().into_owned();
    let mut args = vec!["worktree", "remove"];
    if force {
        args.extend(["--force", "--force"]);
    }
    args.push(&target);
    let removed = tokio::time::timeout_at(deadline, super::super::git_write::run(env, repo, &args))
        .await
        .map_err(|_| late("worktree-remove"))?;
    let remove_error = removed.err().map(|e| js::trim(&e).to_owned());
    let raw = tokio::time::timeout_at(
        deadline,
        super::super::git_write::run(env, repo, &["worktree", "list", "--porcelain"]),
    )
    .await
    .map_err(|_| late("worktree-list"))??;
    let still_registered = tokio::task::spawn_blocking(move || {
        let target = PathBuf::from(target);
        super::super::workspace_creation::parse_worktrees(&raw)
            .iter()
            .any(|w| super::normalize(&w.path) == target)
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(Removed {
        still_registered,
        remove_error,
    })
}

/// `cleanupGitOps.deleteLocalBranch`: `Ok(false)` when `branch --list` shows no such branch,
/// which already counts as gone; else `branch -D`. `Err` (git's text, or the 60 s limit) is the
/// saga's `Failed to delete branch {branch}: {err}`.
#[allow(dead_code, reason = "destroy (6-4e-3b-3) calls it")]
pub(super) async fn delete_branch(env: &Env, repo: &str, branch: &str) -> Result<bool, String> {
    let delete = async {
        let listed = super::super::git_write::run(env, repo, &["branch", "--list", branch]).await?;
        if js::trim(&listed).is_empty() {
            return Ok(false);
        }
        super::super::git_write::run(env, repo, &["branch", "-D", branch]).await?;
        Ok::<_, String>(true)
    };
    tokio::time::timeout(BRANCH_TIMEOUT, delete)
        .await
        .unwrap_or_else(|_| Err(timed_out("git/deleteLocalBranch", BRANCH_TIMEOUT, None)))
}

/// `rm(path, { recursive: true, force: true })`: a missing path is no error, and a link is
/// removed itself, never followed.
fn rm_rf(path: &Path) -> io::Result<()> {
    let removed = match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
    };
    match removed {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// The saga's plain `rm -rf` (a session folder, or a worktree whose repository is gone), off
/// the async threads. `Err` is the message for `Failed to remove session folder at {path}: {err}`
/// or `Failed to remove worktree at {path}: {err}`. The caller checks the root guard first.
#[allow(dead_code, reason = "destroy (6-4e-3b-3) calls it")]
pub(super) async fn remove_folder(path: &str) -> Result<(), String> {
    let path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || rm_rf(&path).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

/// `removeDirectoryTree` (remove-directory-tree.ts): `rm -rf`, and when a directory with its
/// owner write bit cleared blocks it (EACCES, or ENOTEMPTY), give every directory in the tree
/// back its owner access and try once more. `Err` is the message for `Worktree at {path} is no
/// longer registered with git, but its folder could not be removed: {err}`. The caller checks
/// the root guard first.
#[allow(dead_code, reason = "destroy (6-4e-3b-3) calls it")]
pub(super) async fn remove_directory_tree(path: &str) -> Result<(), String> {
    let path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || {
        match rm_rf(&path) {
            Err(e)
                if e.raw_os_error() == Some(EACCES)
                    || e.kind() == io::ErrorKind::DirectoryNotEmpty =>
            {
                restore_owner_access(&path);
                rm_rf(&path)
            }
            other => other,
        }
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// `restoreOwnerDirectoryAccess`: owner rwx on every directory, root first. Links are never
/// followed; a node that fails is left for the retry to report.
fn restore_owner_access(dir: &Path) {
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return;
    };
    if !meta.is_dir() {
        return;
    }
    let mode = meta.permissions().mode() & 0o7777;
    if mode & 0o700 != 0o700
        && std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode | 0o700)).is_err()
    {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            restore_owner_access(&entry.path());
        }
    }
}

/// Electron's `appData` folder (`resolveAppDataDir`, shared/dev-app-profile.ts).
#[allow(dead_code, reason = "destroy (6-4e-3b-3) calls it")]
pub(super) fn app_data_dir(home: &str) -> String {
    if cfg!(target_os = "macos") {
        return crate::node_path::join(&[home, "Library", "Application Support"]);
    }
    std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| crate::node_path::join(&[home, ".config"]))
}

/// The profile folder name `removeDevAppProfile` reaps: by id when there is one, else the legacy
/// name; `None` for neither, or a name that is not one safe segment of a dev profile.
fn profile_dir_name(workspace_id: Option<&str>, workspace_name: Option<&str>) -> Option<String> {
    let name = workspace_name.map(js::trim).unwrap_or_default();
    let dir = match workspace_id.map(js::trim).filter(|id| !id.is_empty()) {
        Some(id) => {
            let hex: String = Sha256::digest(format!("id:{id}").as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            format!("Organon Dev Workspace ({hex})")
        }
        None if !name.is_empty() => format!("Organon ({name})"),
        None => return None,
    };
    is_profile_dir_name(&dir).then_some(dir)
}

/// `isDevAppProfileDirName`: never an installed build's profile, always one path segment.
fn is_profile_dir_name(name: &str) -> bool {
    static ID: LazyLock<Option<regex::Regex>> =
        LazyLock::new(|| regex::Regex::new(r"^Organon Dev Workspace \([a-f0-9]{64}\)$").ok());
    !["Organon", "Organon Dev", "Organon Canary"].contains(&name)
        && (name.starts_with("Organon (") || ID.as_ref().is_some_and(|r| r.is_match(name)))
        && !name.contains(['/', '\\'])
}

/// `isProfileLockHeld`: Chromium's `SingletonLock` link names a live `<host>-<pid>`. Anything
/// unreadable counts as held.
fn profile_lock_held(dir: &Path) -> bool {
    let target = match std::fs::read_link(dir.join("SingletonLock")) {
        Ok(target) => target,
        Err(e) => return e.kind() != io::ErrorKind::NotFound,
    };
    let target = target.to_string_lossy();
    let pid = target.rsplit_once('-').map_or("", |(_, pid)| pid);
    if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    match pid.parse::<i32>() {
        // `process.kill` throws a type error, not EPERM, for a pid past 32 bits.
        Err(_) => false,
        Ok(pid) => match rustix::process::Pid::from_raw(pid) {
            None => true,
            Some(pid) => match rustix::process::test_kill_process(pid) {
                Ok(()) => true,
                Err(e) => e == rustix::io::Errno::PERM,
            },
        },
    }
}

/// `removeDevAppProfile` (runtime/teardown/dev-app-profile.ts): the workspace's dev app profile
/// under `app_data_dir`, unless the running dev app holds it. Best effort: every failure is
/// swallowed.
#[allow(dead_code, reason = "destroy (6-4e-3b-3) calls it")]
pub(super) async fn remove_dev_app_profile(
    app_data_dir: String,
    workspace_id: Option<String>,
    workspace_name: Option<String>,
) {
    let _ = tokio::task::spawn_blocking(move || {
        let Some(dir) = profile_dir_name(workspace_id.as_deref(), workspace_name.as_deref()) else {
            return;
        };
        let target = Path::new(&app_data_dir).join(dir);
        if !profile_lock_held(&target) {
            let _ = rm_rf(&target);
        }
    })
    .await;
}

/// `sharesProfileWithLiveWorkspace`: another unarchived workspace has the same trimmed name, so
/// the legacy name profile stays. A failed read counts as shared.
#[allow(dead_code, reason = "destroy (6-4e-3b-3) calls it")]
pub(super) fn shares_profile_with_live_workspace(
    conn: &rusqlite::Connection,
    id: &str,
    name: &str,
) -> bool {
    let key = js::trim(name);
    if key.is_empty() {
        return false;
    }
    let rows = conn
        .prepare("select id, name from workspaces where archived_at is null")
        .and_then(|mut s| {
            s.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
        });
    let Ok(rows) = rows else {
        return true;
    };
    rows.iter()
        .any(|(other, n)| other != id && n.as_deref().map(js::trim) == Some(key))
}

/// `archiveReasonFor`: `merged` when the linked pull request was seen merged, else `deleted`,
/// also when the read fails. (`coercePullRequestState` is `merged` only for `merged`.)
#[allow(dead_code, reason = "destroy (6-4e-3b-3) calls it")]
pub(super) fn archive_reason(
    conn: &rusqlite::Connection,
    pull_request_id: Option<&str>,
) -> &'static str {
    let Some(id) = pull_request_id.filter(|id| !id.is_empty()) else {
        return "deleted";
    };
    let state = conn
        .query_row(
            "select state from pull_requests where id = ?1 limit 1",
            [id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional();
    match state {
        Ok(Some(Some(state))) if state == "merged" => "merged",
        _ => "deleted",
    }
}

/// A JSON value as a template literal prints it.
fn template(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// `formatTeardownWarning`: a failed `TeardownResult` (from `run_teardown`) as a warning line.
#[allow(dead_code, reason = "destroy (6-4e-3b-3) calls it")]
pub(super) fn teardown_warning(teardown: &Value) -> String {
    let field = |key| teardown.get(key).unwrap_or(&Value::Null);
    let detail = if teardown["timedOut"].as_bool().unwrap_or(false) {
        "timed out".to_owned()
    } else if !field("exitCode").is_null() {
        format!("exit code {}", template(field("exitCode")))
    } else if !field("signal").is_null() {
        format!("signal {}", template(field("signal")))
    } else {
        "unknown failure".to_owned()
    };
    let tail = crate::terminal::sanitize_prompt_for_pty(
        teardown["outputTail"].as_str().unwrap_or_default(),
    );
    let tail = js::trim(&tail);
    if tail.is_empty() {
        format!("Teardown script failed ({detail})")
    } else {
        format!("Teardown script failed ({detail}): {tail}")
    }
}

#[cfg(test)]
mod tests;
