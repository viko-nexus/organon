//! The disk and git steps `destroy` takes (`runDestroyPhases` steps 3b to 5,
//! workspace-cleanup.ts), and the texts it builds from their results.

use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use rusqlite::OptionalExtension;
use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags};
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
pub(super) fn timed_out(task: &str, limit: Duration, phase: Option<&str>) -> String {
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

/// The path with `.` and `..` folded, or `None` when it is relative: this host's working folder
/// is not host-service's, so a relative path is refused rather than resolved (fail closed).
fn absolute(path: &str) -> Option<PathBuf> {
    Path::new(path)
        .is_absolute()
        .then(|| js::resolve(Path::new("/"), path))
}

/// `realpath`. Unlike Node's `realpathSync`, macOS `canonicalize` also corrects the letter case,
/// so a path Node refuses for its case can pass here; it still names a folder inside the root.
fn realpath(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

/// `isInsideSessionsRoot` (shared/session-paths.ts): strictly inside `<app home>/sessions`, both
/// sides through `realpath`, else `resolve`. Reads the disk.
fn is_inside_sessions_root(path: &str, app_home: &str) -> bool {
    let normalize = |p: PathBuf| realpath(&p).unwrap_or(p);
    let root = absolute(&crate::node_path::join(&[app_home, "sessions"])).map(normalize);
    let resolved = absolute(path).map(normalize);
    root.zip(resolved)
        .is_some_and(|(root, resolved)| strictly_inside(&resolved, &root))
}

/// `normalizePath` (shared/worktree-paths.ts): `realpath` of the nearest folder on disk, with the
/// missing rest joined as written. `abs` has no `.` or `..` left, so the rest cannot climb out.
/// Node resolves only one missing level; this walks every one (32-4). `None`, taken as outside,
/// when a link on the way does not resolve (dangling, a loop): it could point anywhere later.
fn canonical(abs: &Path) -> Option<PathBuf> {
    let mut missing = Vec::new();
    let mut at = abs;
    loop {
        if let Some(real) = realpath(at) {
            return Some(
                missing
                    .iter()
                    .rev()
                    .fold(real, |path, leaf| path.join(leaf)),
            );
        }
        if std::fs::symlink_metadata(at).is_ok() {
            return None;
        }
        missing.push(at.file_name()?);
        at = at.parent()?;
    }
}

/// `toFolderName` (shared/worktree-paths.ts).
pub(in crate::procedures) fn folder_name(project_name: &str) -> String {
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
    let name = cut_utf16(&collapsed, 80);
    let name = name.trim_matches(['.', ' ']);
    if DEVICE.as_ref().is_some_and(|d| d.is_match(name)) {
        format!("_{name}")
    } else {
        name.to_owned()
    }
}

/// `value.slice(0, units)` as it lands on disk: a pair the cut splits leaves its high half,
/// which becomes U+FFFD when Node writes the name.
fn cut_utf16(value: &str, units: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for c in value.chars() {
        if used + c.len_utf16() > units {
            if used < units {
                out.push('\u{FFFD}');
            }
            break;
        }
        used += c.len_utf16();
        out.push(c);
    }
    out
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

/// Where a project's worktrees may live: `isInsideProjectWorktreesRoot`'s arguments.
pub(in crate::procedures) struct ProjectRoot {
    pub project_id: String,
    pub project_name: String,
    /// The project's `worktreeBaseDir`, else the host's; `None` is `<app home>/worktrees`.
    pub base_dir: Option<String>,
    pub app_home: String,
}

/// `isInsideProjectWorktreesRoot` (shared/worktree-paths.ts): strictly inside one of the
/// project's folders under the base dir, every prefix canonicalised so a symlinked folder cannot
/// widen it. A relative or empty base dir or path is outside. Reads the disk.
pub(in crate::procedures) fn is_inside_project_worktrees_root(
    path: &str,
    project: &ProjectRoot,
) -> bool {
    let base_dir = project
        .base_dir
        .clone()
        .unwrap_or_else(|| crate::node_path::join(&[&project.app_home, "worktrees"]));
    let (Some(base_dir), Some(resolved)) = (absolute(&base_dir), absolute(path)) else {
        return false;
    };
    let (Some(base), Some(resolved)) = (canonical(&base_dir), canonical(&resolved)) else {
        return false;
    };
    folder_candidates(&project.project_id, &project.project_name)
        .iter()
        .any(|folder| {
            canonical(&js::resolve(&base_dir, folder)).is_some_and(|root| {
                strictly_inside(&root, &base) && strictly_inside(&resolved, &root)
            })
        })
}

/// `getHostWorktreeBaseDir`, read only: `None` when there is no settings row yet, which the
/// original inserts first (from `ORGANON_LEGACY_WORKTREE_BASE_DIR`), so the caller hands over.
pub(in crate::procedures) fn host_worktree_base_dir(
    conn: &rusqlite::Connection,
) -> rusqlite::Result<Option<Option<String>>> {
    conn.query_row(
        "select worktree_base_dir from host_settings where id = 1",
        [],
        |r| r.get(0),
    )
    .optional()
}

/// `getHostWorktreeBaseDir`'s first run, under the write lock: the row another process may
/// have written meanwhile, else a new row with `legacy`, the normalized v1 setting.
pub(in crate::procedures) fn seed_host_worktree_base_dir(
    tx: &rusqlite::Transaction<'_>,
    legacy: Option<String>,
) -> rusqlite::Result<Option<String>> {
    if let Some(stored) = host_worktree_base_dir(tx)? {
        return Ok(stored);
    }
    tx.execute(
        "insert into host_settings (id, worktree_base_dir) values (1, ?1)",
        [&legacy],
    )?;
    Ok(legacy)
}

/// What `git worktree remove` left: `gitWorktreeRemoveTask`'s result.
#[derive(Debug, PartialEq)]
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
pub(super) async fn remove_worktree(
    env: &Env,
    repo: &str,
    worktree: &str,
    force: bool,
) -> Result<Removed, String> {
    remove_worktree_within(env, repo, worktree, force, REMOVE_TIMEOUT).await
}

async fn remove_worktree_within(
    env: &Env,
    repo: &str,
    worktree: &str,
    force: bool,
    limit: Duration,
) -> Result<Removed, String> {
    let deadline = tokio::time::Instant::now() + limit;
    let late = |phase: &str| timed_out("git/removeWorktree", limit, Some(phase));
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

/// `removeDirectoryTree` (remove-directory-tree.ts): `rm -rf`, and when a directory with its
/// owner write bit cleared blocks it (EACCES, or ENOTEMPTY), give every directory in the tree
/// back its owner access and try once more.
fn remove_directory_tree(path: &Path) -> io::Result<()> {
    match rm_rf(path) {
        Err(e)
            if e.raw_os_error() == Some(EACCES) || e.kind() == io::ErrorKind::DirectoryNotEmpty =>
        {
            restore_owner_access(rustix::fs::CWD, path);
            rm_rf(path)
        }
        other => other,
    }
}

/// `restoreOwnerDirectoryAccess`: owner rwx on every directory, root first. Each step works
/// on `name` under the already open `parent` without following a link, so a directory swapped
/// for a link cannot point the pass outside the tree; a node that fails is left for the retry.
fn restore_owner_access<Fd: std::os::fd::AsFd>(parent: Fd, name: &Path) {
    let Ok(stat) = rustix::fs::statat(&parent, name, AtFlags::SYMLINK_NOFOLLOW) else {
        return;
    };
    if FileType::from_raw_mode(stat.st_mode) != FileType::Directory {
        return;
    }
    let mode = Mode::from_raw_mode(stat.st_mode);
    if !mode.contains(Mode::RWXU)
        && rustix::fs::chmodat(&parent, name, mode | Mode::RWXU, AtFlags::SYMLINK_NOFOLLOW).is_err()
    {
        return;
    }
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let Ok(dir) = rustix::fs::openat(&parent, name, flags, Mode::empty()) else {
        return;
    };
    let Ok(entries) = Dir::read_from(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let child = entry.file_name().to_bytes();
        let maybe_dir = matches!(entry.file_type(), FileType::Directory | FileType::Unknown);
        if maybe_dir && child != b"." && child != b".." {
            restore_owner_access(&dir, Path::new(std::ffi::OsStr::from_bytes(child)));
        }
    }
}

/// What a guarded delete did.
#[derive(Debug, PartialEq)]
pub(in crate::procedures) enum Deleted {
    Removed,
    /// The root guard refused the path; nothing was touched.
    OutsideRoot,
    /// The delete's error text.
    Failed(String),
}

/// The guard and the delete in one blocking task, so nothing can delete without the guard.
async fn guarded(
    path: &str,
    inside: impl FnOnce(&str) -> bool + Send + 'static,
    delete: fn(&Path) -> io::Result<()>,
) -> Deleted {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        // The guard checks the path with `..` folded, but the delete's `..` after a link climbs
        // out of the link's target: a path with `.` or `..` in it is refused, never folded.
        if path.split('/').any(|part| part == "." || part == "..") || !inside(&path) {
            return Deleted::OutsideRoot;
        }
        match delete(Path::new(&path)) {
            Ok(()) => Deleted::Removed,
            Err(e) => Deleted::Failed(e.to_string()),
        }
    })
    .await
    .unwrap_or_else(|e| Deleted::Failed(e.to_string()))
}

/// The session branch: `isInsideSessionsRoot`, then a plain `rm -rf`. `OutsideRoot` is
/// `Skipped folder removal at {path}: not inside the managed sessions root`; `Failed(err)` is
/// `Failed to remove session folder at {path}: {err}`.
pub(in crate::procedures) async fn remove_inside_sessions_root(
    path: &str,
    app_home: &str,
) -> Deleted {
    let app_home = app_home.to_owned();
    guarded(path, move |p| is_inside_sessions_root(p, &app_home), rm_rf).await
}

/// The repository-is-gone branch: `isInsideProjectWorktreesRoot`, then a plain `rm -rf`.
/// `OutsideRoot` is `Skipped worktree removal at {path}: project repo at {repo} is missing and
/// the folder is outside the managed worktrees root`; `Failed(err)` is `Failed to remove worktree
/// at {path}: {err}`.
pub(super) async fn remove_inside_project_root(path: &str, project: ProjectRoot) -> Deleted {
    guarded(
        path,
        move |p| is_inside_project_worktrees_root(p, &project),
        rm_rf,
    )
    .await
}

/// The unregistered-but-left-behind fallback: `isInsideProjectWorktreesRoot`, then
/// `removeDirectoryTree`. `OutsideRoot` is `Worktree at {path} is no longer registered with git,
/// but its folder is outside the managed worktrees root and was left on disk`; `Failed(err)` is
/// `Worktree at {path} is no longer registered with git, but its folder could not be removed:
/// {err}` plus ` (git worktree remove: {remove_error})` when there is one.
pub(super) async fn remove_tree_inside_project_root(path: &str, project: ProjectRoot) -> Deleted {
    guarded(
        path,
        move |p| is_inside_project_worktrees_root(p, &project),
        remove_directory_tree,
    )
    .await
}

/// Electron's `appData` folder (`resolveAppDataDir`, shared/dev-app-profile.ts).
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
    // `Number(pidText)`: digits too many for a finite number fail closed.
    let Ok(number) = pid.parse::<f64>() else {
        return true;
    };
    if !number.is_finite() || number <= 0.0 {
        return true;
    }
    match pid.trim_start_matches('0').parse::<i32>() {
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
/// A missing `exitCode` reads as null here, where Node prints `exit code undefined`; only
/// malformed input has none, and `run_teardown` never builds it.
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
