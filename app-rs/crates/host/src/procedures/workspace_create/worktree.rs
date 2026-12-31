//! The git and disk steps of `workspaces.create` (trpc/router/workspaces/workspaces.ts) for a
//! new worktree: prune, ref planning (runtime/git/refs.ts, resolve-start-point.ts,
//! resolve-new-branch-start-point.ts), `git worktree add` with sparse checkout
//! (add-branch-worktree.ts, sparse-checkout.ts), the rollback, the config the create records,
//! and `shareClaudeContext` (share-claude-context.ts).
//!
//! git runs as the create's simple-git client runs it (`git_write::run`): in the project's
//! folder, with the project's git environment, failing as simple-git fails. Where the original
//! only logs a failure, so does this.

use std::path::Path;
use std::time::Duration;

#[cfg(test)]
use serde_json::{Value, json};

use super::super::git_write::run;
use super::super::workspace_creation::{normalize, parse_worktrees};
use crate::git_env::Env;
use crate::js;
use crate::node_path;

/// `createWorkerBaseRefFetcher`'s worker-pool limit.
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);
const REMOTE: &str = "origin";

fn warn(message: &str, error: &str) {
    eprintln!("[workspaces.create] {message}: {error}");
}

/// A ref classified at the boundary (`ResolvedRef`, runtime/git/refs.ts).
#[derive(Debug, Clone, PartialEq)]
pub(in crate::procedures) enum Ref {
    Local { short_name: String },
    RemoteTracking { short_name: String, remote: String },
    Tag { short_name: String },
    Head,
}

impl Ref {
    fn local(name: &str) -> Self {
        Ref::Local {
            short_name: name.to_owned(),
        }
    }

    fn remote_tracking(remote: &str, name: &str) -> Self {
        Ref::RemoteTracking {
            short_name: name.to_owned(),
            remote: remote.to_owned(),
        }
    }

    /// `remoteShortName`: `<remote>/<branch>`.
    fn remote_short_name(remote: &str, name: &str) -> String {
        format!("{remote}/{name}")
    }

    /// The original's object, as its callers and the renderer read it.
    #[cfg(test)]
    pub(in crate::procedures) fn json(&self) -> Value {
        match self {
            Ref::Local { short_name } => json!({
                "kind": "local",
                "fullRef": format!("refs/heads/{short_name}"),
                "shortName": short_name,
            }),
            Ref::RemoteTracking { short_name, remote } => json!({
                "kind": "remote-tracking",
                "fullRef": format!("refs/remotes/{remote}/{short_name}"),
                "shortName": short_name,
                "remote": remote,
                "remoteShortName": Ref::remote_short_name(remote, short_name),
            }),
            Ref::Tag { short_name } => json!({
                "kind": "tag",
                "fullRef": format!("refs/tags/{short_name}"),
                "shortName": short_name,
            }),
            Ref::Head => json!({ "kind": "head" }),
        }
    }
}

/// `/^[0-9a-f]{40,}/` on the trimmed output: a sha was printed.
fn printed_sha(out: &str) -> bool {
    let hex = js::trim(out)
        .bytes()
        .take_while(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
        .count();
    hex >= 40
}

/// `refExists`: `rev-parse --verify <ref>^{commit}` printed a sha.
async fn ref_exists(env: &Env, repo: &str, full_ref: &str) -> bool {
    run(
        env,
        repo,
        &["rev-parse", "--verify", &format!("{full_ref}^{{commit}}")],
    )
    .await
    .is_ok_and(|out| printed_sha(&out))
}

/// `listBranchShortNames`: local branches and `origin`'s, as git stores their names. A failed
/// `for-each-ref` is an error, never "no branches".
async fn branch_short_names(env: &Env, repo: &str) -> Result<(Vec<String>, Vec<String>), String> {
    let remote_prefix = format!("refs/remotes/{REMOTE}/");
    let raw = run(
        env,
        repo,
        &[
            "for-each-ref",
            "--format=%(refname)",
            "refs/heads/",
            &remote_prefix,
        ],
    )
    .await?;
    let (mut local, mut remote) = (Vec::new(), Vec::new());
    for refname in js::trim(&raw).split('\n').filter(|r| !r.is_empty()) {
        if let Some(name) = refname.strip_prefix("refs/heads/") {
            local.push(name.to_owned());
        } else if let Some(name) = refname.strip_prefix(&remote_prefix)
            && name != "HEAD"
        {
            remote.push(name.to_owned());
        }
    }
    Ok((local, remote))
}

fn case_twin<'a>(names: &'a [String], input: &str) -> Option<&'a String> {
    let lower = input.to_lowercase();
    names.iter().find(|n| n.to_lowercase() == lower)
}

/// `resolveRef(git, input)` with `origin` and no HEAD fallback: local, remote-tracking (with or
/// without `origin/`), tag, then a branch that differs only in case. `Err`: `for-each-ref`
/// failed, which the original throws.
pub(in crate::procedures) async fn resolve_ref(
    env: &Env,
    repo: &str,
    input: &str,
) -> Result<Option<Ref>, String> {
    let trimmed = js::trim(input);
    if trimmed.is_empty() {
        return Ok(None);
    }
    let (local, remote) = branch_short_names(env, repo).await?;
    let remote_name = trimmed
        .strip_prefix(&format!("{REMOTE}/"))
        .unwrap_or(trimmed);
    if local.iter().any(|n| n == trimmed) {
        return Ok(Some(Ref::local(trimmed)));
    }
    if remote.iter().any(|n| n == remote_name) {
        return Ok(Some(Ref::remote_tracking(REMOTE, remote_name)));
    }
    if ref_exists(env, repo, &format!("refs/tags/{trimmed}")).await {
        return Ok(Some(Ref::Tag {
            short_name: trimmed.to_owned(),
        }));
    }
    if let Some(twin) = case_twin(&local, trimmed) {
        return Ok(Some(Ref::local(twin)));
    }
    Ok(case_twin(&remote, remote_name).map(|twin| Ref::remote_tracking(REMOTE, twin)))
}

/// `resolveDefaultBranchName`: `origin/HEAD`'s branch, else `main`.
async fn default_branch_name(env: &Env, repo: &str) -> String {
    match run(
        env,
        repo,
        &["symbolic-ref", "refs/remotes/origin/HEAD", "--short"],
    )
    .await
    {
        Ok(out) => {
            let name = js::trim(&out);
            name.strip_prefix("origin/").unwrap_or(name).to_owned()
        }
        Err(_) => "main".to_owned(),
    }
}

/// `resolveUpstream`: `branch.<name>.remote` and `.merge`, `None` when either is unset.
async fn resolve_upstream(env: &Env, repo: &str, branch: &str) -> Option<(String, String)> {
    let remote_key = format!("branch.{branch}.remote");
    let merge_key = format!("branch.{branch}.merge");
    let (remote_args, merge_args) = (
        ["config", "--get", &remote_key],
        ["config", "--get", &merge_key],
    );
    let (remote, merge) = tokio::join!(run(env, repo, &remote_args), run(env, repo, &merge_args),);
    let (remote, merge) = (remote.ok()?, merge.ok()?);
    let merge = js::trim(&merge);
    let remote_branch = merge.strip_prefix("refs/heads/").unwrap_or(merge);
    let remote = js::trim(&remote);
    (!remote.is_empty() && !remote_branch.is_empty())
        .then(|| (remote.to_owned(), remote_branch.to_owned()))
}

/// `resolveStartPoint`: the base (else the default branch) as a local branch, else as
/// `origin`'s, else HEAD.
pub(in crate::procedures) async fn resolve_start_point(
    env: &Env,
    repo: &str,
    base_branch: Option<&str>,
) -> Ref {
    let given = base_branch.map(js::trim).filter(|b| !b.is_empty());
    let branch = match given {
        Some(b) => b.to_owned(),
        None => default_branch_name(env, repo).await,
    };
    if ref_exists(env, repo, &format!("refs/heads/{branch}")).await {
        return Ref::local(&branch);
    }
    if ref_exists(env, repo, &format!("refs/remotes/{REMOTE}/{branch}")).await {
        return Ref::remote_tracking(REMOTE, &branch);
    }
    Ref::Head
}

/// `gitFetchBaseRefTask`: `fetch <remote> <branch> --quiet --no-tags` within the pool's 30 s.
async fn fetch_base_ref(env: &Env, repo: &str, remote: &str, branch: &str) -> Result<(), String> {
    // `--`: a remote or branch name from the config cannot be read as an option.
    let args = ["fetch", "--quiet", "--no-tags", "--", remote, branch];
    let fetch = run(env, repo, &args);
    match tokio::time::timeout(FETCH_TIMEOUT, fetch).await {
        Ok(done) => done.map(drop),
        Err(_) => Err("[host-worker] Task \"git/fetchBaseRef\" timed out after 30000ms".into()),
    }
}

/// `resolveNewBranchStartPoint` with the worker's fetch: a local base with an upstream that
/// exists forks from the upstream instead, and a remote-tracking base is fetched first. A
/// failed fetch is only logged.
pub(in crate::procedures) async fn resolve_new_branch_start_point(
    env: &Env,
    repo: &str,
    base_branch: Option<&str>,
) -> Ref {
    let mut start = resolve_start_point(env, repo, base_branch).await;
    if let Ref::Local { short_name } = &start
        && let Some((remote, remote_branch)) = resolve_upstream(env, repo, short_name).await
        && ref_exists(env, repo, &format!("refs/remotes/{remote}/{remote_branch}")).await
    {
        start = Ref::remote_tracking(&remote, &remote_branch);
    }
    if let Ref::RemoteTracking { short_name, remote } = &start
        && let Err(e) = fetch_base_ref(env, repo, remote, short_name).await
    {
        let shown = Ref::remote_short_name(remote, short_name);
        warn(&format!("fetch {shown} failed"), &e);
    }
    start
}

/// `BranchSourcePlan` (add-branch-worktree.ts).
#[derive(Debug, Clone, PartialEq)]
pub(in crate::procedures) struct Plan {
    pub branch: String,
    pub start_point: Ref,
    pub used_existing_branch: bool,
}

#[derive(Debug, PartialEq)]
pub(in crate::procedures) enum PlanError {
    /// The original's BAD_REQUEST message: a tag, or a name git would read as an option.
    BadRequest(String),
    /// `for-each-ref` failed; the original throws it as it is.
    Git(String),
}

/// `planBranchSource` (workspaces.ts): an existing local or remote-tracking branch is checked
/// out under its own casing; a tag is refused; anything else is a new branch from the base.
pub(in crate::procedures) async fn plan_branch_source(
    env: &Env,
    repo: &str,
    branch: &str,
    base_branch: Option<&str>,
) -> Result<Plan, PlanError> {
    // git reads a name starting with "-" as an option (`-b -D` deletes a branch).
    if branch.starts_with('-') {
        return Err(PlanError::BadRequest(format!(
            "\"{branch}\" is not a valid branch name"
        )));
    }
    let found = resolve_ref(env, repo, branch)
        .await
        .map_err(PlanError::Git)?;
    match found {
        // Its own casing: `-b <input casing>` would make a case twin sharing one ref file.
        Some(
            ref
            start @ (Ref::Local { ref short_name } | Ref::RemoteTracking { ref short_name, .. }),
        ) => Ok(Plan {
            branch: short_name.clone(),
            start_point: start.clone(),
            used_existing_branch: true,
        }),
        Some(Ref::Tag { .. }) => Err(PlanError::BadRequest(format!(
            "\"{branch}\" is a tag, not a branch — cannot check out into a workspace"
        ))),
        _ => Ok(Plan {
            branch: branch.to_owned(),
            start_point: resolve_new_branch_start_point(env, repo, base_branch).await,
            used_existing_branch: false,
        }),
    }
}

/// `listBranchNames` (list-branch-names.ts): local and `origin` branch names, newest commit
/// first, each once; none when git fails.
pub(in crate::procedures) async fn list_branch_names(env: &Env, repo: &str) -> Vec<String> {
    let args = [
        "for-each-ref",
        "--sort=-committerdate",
        "--format=%(refname)",
        "refs/heads/",
        "refs/remotes/origin/",
    ];
    let Ok(raw) = run(env, repo, &args).await else {
        return Vec::new();
    };
    let mut names: Vec<String> = Vec::new();
    for refname in js::trim(&raw).split('\n').filter(|r| !r.is_empty()) {
        let name = refname
            .strip_prefix("refs/heads/")
            .or_else(|| refname.strip_prefix("refs/remotes/origin/"));
        if let Some(name) = name
            && !name.is_empty()
            && name != "HEAD"
            && !names.iter().any(|n| n == name)
        {
            names.push(name.to_owned());
        }
    }
    names
}

/// `listGitWorktrees`: a failed list reads as none.
async fn worktrees(env: &Env, repo: &str) -> Vec<super::super::workspace_creation::Worktree> {
    match run(env, repo, &["worktree", "list", "--porcelain"]).await {
        Ok(raw) => parse_worktrees(&raw),
        Err(e) => {
            eprintln!("[workspace-creation] git worktree list failed: {e}");
            Vec::new()
        }
    }
}

/// `listWorktreeBranches(git).worktreeMap`: branch to path, for worktrees with a branch that
/// are not prunable, in the map's order (a later duplicate replaces the value in place).
pub(in crate::procedures) async fn worktree_branches(
    env: &Env,
    repo: &str,
) -> Vec<(String, String)> {
    let mut map: Vec<(String, String)> = Vec::new();
    for wt in worktrees(env, repo).await {
        let Some(branch) = wt.branch.filter(|b| !b.is_empty()) else {
            continue;
        };
        if wt.prunable {
            continue;
        }
        match map.iter_mut().find(|(b, _)| *b == branch) {
            Some(entry) => entry.1 = wt.path,
            None => map.push((branch, wt.path)),
        }
    }
    map
}

/// `worktreeMap.get(branch)`.
pub(in crate::procedures) async fn worktree_of_branch(
    env: &Env,
    repo: &str,
    branch: &str,
) -> Option<String> {
    worktree_branches(env, repo)
        .await
        .into_iter()
        .find(|(b, _)| b == branch)
        .map(|(_, path)| path)
}

/// `getWorktreeBranchAtPath`: the branch of the worktree registered at `path`.
pub(in crate::procedures) async fn branch_at_path(
    env: &Env,
    repo: &str,
    path: &str,
) -> Option<String> {
    let target = normalize(path);
    let list = worktrees(env, repo).await;
    let found = list.into_iter().find(|wt| normalize(&wt.path) == target)?;
    found.branch
}

/// `isBranchInUseByWorktreeError`.
pub(in crate::procedures) fn is_branch_in_use_by_worktree_error(message: &str) -> bool {
    let lower = message.to_lowercase();
    lower.contains("is already used by worktree") || lower.contains("already checked out")
}

/// `git worktree prune`, so a branch whose worktree folder is gone can be checked out again.
pub(in crate::procedures) async fn prune_worktrees(env: &Env, repo: &str) {
    if let Err(e) = run(env, repo, &["worktree", "prune"]).await {
        warn("worktree prune failed", &e);
    }
}

/// `enablePushAutoSetupRemote` (git-config.ts).
pub(in crate::procedures) async fn enable_push_auto_setup_remote(
    env: &Env,
    repo: &str,
    worktree: &str,
) {
    let args = [
        "-C",
        worktree,
        "config",
        "--local",
        "push.autoSetupRemote",
        "true",
    ];
    if let Err(e) = run(env, repo, &args).await {
        warn("failed to set push.autoSetupRemote", &e);
    }
}

/// `git config branch.<branch>.base <base>` in the project, as `create` records a new
/// branch's base.
pub(in crate::procedures) async fn record_base_branch(
    env: &Env,
    repo: &str,
    branch: &str,
    base: &str,
) {
    let key = format!("branch.{branch}.base");
    if let Err(e) = run(env, repo, &["config", &key, base]).await {
        warn(&format!("failed to record base branch {base}"), &e);
    }
}

/// Why no worktree was added.
#[derive(Debug, PartialEq)]
pub(in crate::procedures) enum AddFailure {
    /// Something is at the path already, or its parent folder could not be made: the
    /// original's call. Nothing at the path was touched.
    HandBack,
    /// git's error text, the original's CONFLICT message (or, when
    /// `is_branch_in_use_by_worktree_error`, its cue to adopt). git leaves nothing at the path.
    Git(String),
}

/// A worktree this create added. Only `add_branch_worktree` makes one, and only after the path
/// was free, so a rollback can never take a folder that was there before.
#[derive(Debug)]
#[must_use = "a created worktree is rolled back or kept"]
pub(in crate::procedures) struct CreatedWorktree {
    path: String,
    /// Its real path right after the add.
    real: Option<std::path::PathBuf>,
    /// Its folder's device and inode right after the add: a folder made again at the path is
    /// another one.
    folder: Option<(u64, u64)>,
}

/// The device and inode of the folder at `path` itself, not of a link there.
fn folder_id(path: &str) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path).ok()?;
    meta.is_dir().then(|| (meta.dev(), meta.ino()))
}

impl CreatedWorktree {
    fn new(path: &str) -> Self {
        CreatedWorktree {
            path: path.to_owned(),
            real: std::fs::canonicalize(path).ok(),
            folder: folder_id(path),
        }
    }

    #[cfg(test)]
    pub(in crate::procedures) fn path(&self) -> &str {
        &self.path
    }

    /// `rollbackWorktree`: `git worktree remove --force <the path we added>`, only while the
    /// path still resolves to the folder that was added and git still lists it as a worktree;
    /// anything else is left alone. The original only logs a failure; the text is returned for
    /// the caller to do the same.
    pub(in crate::procedures) async fn roll_back(
        self,
        env: &Env,
        repo: &str,
    ) -> Result<(), String> {
        let real = self
            .real
            .as_deref()
            .and_then(Path::to_str)
            .ok_or("the added worktree had no real path")?;
        if self.folder.is_none()
            || folder_id(&self.path) != self.folder
            || std::fs::canonicalize(&self.path).ok().as_deref() != Some(Path::new(real))
        {
            return Err(format!(
                "{} is no longer the worktree this create added",
                self.path
            ));
        }
        let listed = worktrees(env, repo).await;
        if !listed
            .iter()
            .any(|w| normalize(&w.path).as_deref() == Some(real))
        {
            return Err(format!("{} is not a worktree of {repo}", self.path));
        }
        run(env, repo, &["worktree", "remove", "--force", &self.path])
            .await
            .map(drop)
    }
}

/// `runWithPostCheckoutHookTolerance` with `addBranchWorktree`'s check: a failed command still
/// counts when the worktree is registered at `path` on `branch` and its HEAD resolves (a
/// post-checkout hook failed after the checkout).
async fn run_checkoutish(
    env: &Env,
    repo: &str,
    args: &[&str],
    path: &str,
    branch: &str,
    tolerate_hook: bool,
) -> Result<(), String> {
    let Err(error) = run(env, repo, args).await else {
        return Ok(());
    };
    if !tolerate_hook {
        return Err(error);
    }
    let landed = branch_at_path(env, repo, path).await.as_deref() == Some(branch)
        && run(env, repo, &["-C", path, "rev-parse", "--verify", "HEAD"])
            .await
            .is_ok();
    if !landed {
        return Err(error);
    }
    eprintln!(
        "[git] Worktree created at {path} but the command reported failure — likely a \
         post-checkout hook (non-fatal): {error}"
    );
    Ok(())
}

/// `addBranchWorktree` with `addWorktreeWithSparseCheckout`, after `create`'s
/// `mkdirSync(dirname(path))`: check out `plan.branch` at `path`. With sparse folders the
/// worktree is added without a checkout, given the cone (a full checkout when git refuses it),
/// then checked out; a failure there removes the worktree again.
pub(in crate::procedures) async fn add_branch_worktree(
    env: &Env,
    repo: &str,
    plan: &Plan,
    path: &str,
    sparse_paths: &[String],
) -> Result<CreatedWorktree, AddFailure> {
    add_worktree(env, repo, plan, path, sparse_paths, true).await
}

/// The PR path's `addWorktreeWithSparseCheckout` with `[path, branch]`: an existing local
/// branch, and no tolerance for a failed post-checkout hook.
pub(in crate::procedures) async fn add_existing_branch_worktree(
    env: &Env,
    repo: &str,
    branch: &str,
    path: &str,
    sparse_paths: &[String],
) -> Result<CreatedWorktree, AddFailure> {
    let plan = Plan {
        branch: branch.to_owned(),
        start_point: Ref::Local {
            short_name: branch.to_owned(),
        },
        used_existing_branch: true,
    };
    add_worktree(env, repo, &plan, path, sparse_paths, false).await
}

async fn add_worktree(
    env: &Env,
    repo: &str,
    plan: &Plan,
    path: &str,
    sparse_paths: &[String],
    tolerate_hook: bool,
) -> Result<CreatedWorktree, AddFailure> {
    // Ours only: whatever is at the path already stays the original's call.
    if !node_path::is_absolute(path) || std::fs::symlink_metadata(path).is_ok() {
        return Err(AddFailure::HandBack);
    }
    let parent = node_path::dirname(path);
    if std::fs::create_dir_all(&parent).is_err() {
        return Err(AddFailure::HandBack);
    }
    let branch = plan.branch.as_str();
    let mut args: Vec<&str> = Vec::new();
    let remote_start;
    match (&plan.start_point, plan.used_existing_branch) {
        (Ref::RemoteTracking { short_name, remote }, true) => {
            remote_start = Ref::remote_short_name(remote, short_name);
            args.extend(["--track", "-b", branch, path, &remote_start]);
        }
        (start, true) => args.extend([path, start_arg(start)]),
        (Ref::RemoteTracking { short_name, remote }, false) => {
            remote_start = Ref::remote_short_name(remote, short_name);
            args.extend(["--no-track", "-b", branch, path, &remote_start]);
        }
        (start, false) => args.extend(["--no-track", "-b", branch, path, start_arg(start)]),
    }
    // A start point git would read as an option is the original's to refuse.
    if args.last().is_some_and(|start| start.starts_with('-')) {
        return Err(AddFailure::HandBack);
    }
    let created = || CreatedWorktree::new(path);
    if sparse_paths.is_empty() {
        let add: Vec<&str> = ["worktree", "add"].into_iter().chain(args).collect();
        return match run_checkoutish(env, repo, &add, path, branch, tolerate_hook).await {
            Ok(()) => Ok(created()),
            Err(e) => Err(AddFailure::Git(e)),
        };
    }
    let add: Vec<&str> = ["worktree", "add", "--no-checkout"]
        .into_iter()
        .chain(args)
        .collect();
    run(env, repo, &add).await.map_err(AddFailure::Git)?;
    // The worktree is on disk from here: a failure takes it back down.
    let mut set = vec!["-C", path, "sparse-checkout", "set", "--cone"];
    set.extend(sparse_paths.iter().map(String::as_str));
    if let Err(e) = run(env, repo, &set).await {
        warn(
            "sparse checkout failed, falling back to a full checkout",
            &e,
        );
        let _ = run(env, repo, &["-C", path, "sparse-checkout", "disable"]).await;
    }
    let checkout = ["-C", path, "checkout"];
    if let Err(e) = run_checkoutish(env, repo, &checkout, path, branch, tolerate_hook).await {
        if let Err(remove) = created().roll_back(env, repo).await {
            warn(
                "failed to remove the worktree after a failed checkout",
                &remove,
            );
        }
        return Err(AddFailure::Git(e));
    }
    Ok(created())
}

/// The start point argument of a local, tag or HEAD start.
fn start_arg(start: &Ref) -> &str {
    match start {
        Ref::Local { short_name }
        | Ref::Tag { short_name }
        | Ref::RemoteTracking { short_name, .. } => short_name,
        Ref::Head => "HEAD",
    }
}

// ── shareClaudeContext ───────────────────────────────────────────────

/// `SHARED_CLAUDE_FILES`: copied once, when git ignores them in the main checkout.
const SHARED_CLAUDE_FILES: [&str; 3] = [
    ".claude/settings.json",
    ".claude/settings.local.json",
    "CLAUDE.local.md",
];
/// `SHARED_AGENT_MEMORY_DIR`: linked, so every worktree shares the main checkout's notes.
const SHARED_AGENT_MEMORY_DIR: &str = ".claude/agent-memory-local";

/// `ShareClaudeContextResult`.
#[derive(Debug, Default, PartialEq)]
pub(in crate::procedures) struct Shared {
    pub copied: Vec<&'static str>,
    pub linked_agent_memory: bool,
}

/// `execFile("git", ...)`: stdout, or `Err` on any non-zero exit.
async fn exec_git(env: &Env, args: &[&str]) -> Result<String, String> {
    let output = crate::git_binary::command_with_env(env)
        .args(args)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn exists(path: &str) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

async fn is_ignored(env: &Env, cwd: &str, relative: &str) -> bool {
    exec_git(env, &["-C", cwd, "check-ignore", "-q", "--", relative])
        .await
        .is_ok()
}

/// `ignoreInRepo`: `pattern` appended to the repository's `info/exclude` once.
async fn ignore_in_repo(env: &Env, worktree: &str, pattern: &str) -> Result<(), String> {
    let out = exec_git(
        env,
        &["-C", worktree, "rev-parse", "--git-path", "info/exclude"],
    )
    .await?;
    let relative = js::trim(&out);
    let file = node_path::resolve(&[worktree, relative]).ok_or("relative worktree path")?;
    let current = std::fs::read(&file)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    if current.split('\n').any(|line| line == pattern) {
        return Ok(());
    }
    let io = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(node_path::dirname(&file)).map_err(io)?;
    let separator = if current.is_empty() || current.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    use std::io::Write;
    std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&file)
        .and_then(|mut f| f.write_all(format!("{separator}{pattern}\n").as_bytes()))
        .map_err(io)
}

/// `fs.copyFile` without a clone: on macOS a clone of a file the git watcher follows reads as
/// a change to it. The content and the permission bits are copied.
fn copy_file(source: &str, target: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let bytes = std::fs::read(source)?;
    let permissions = std::fs::metadata(source)?.permissions();
    // Made with the source's mode, so it is never more open than the source while written.
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(permissions.mode())
        .open(target)?;
    file.write_all(&bytes)?;
    // The umask may have taken bits the source has.
    file.set_permissions(permissions)
}

/// `shareClaudeContext`: copies the gitignored Claude files the worktree lacks and links the
/// main checkout's `agent-memory-local`, ignoring the link in the repository when no pattern
/// covers it. Each step skips what is there already. `Err` is what the original only logs.
pub(in crate::procedures) async fn share_claude_context(
    env: &Env,
    repo: &str,
    worktree: &str,
) -> Result<Shared, String> {
    let mut shared = Shared::default();
    let (Some(repo_abs), Some(worktree_abs)) =
        (node_path::resolve(&[repo]), node_path::resolve(&[worktree]))
    else {
        return Err("relative path".into());
    };
    if repo_abs == worktree_abs {
        return Ok(shared);
    }
    let io = |e: std::io::Error| e.to_string();
    for file in SHARED_CLAUDE_FILES {
        let source = node_path::join(&[repo, file]);
        let target = node_path::join(&[worktree, file]);
        if !exists(&source) || exists(&target) || !is_ignored(env, repo, file).await {
            continue;
        }
        std::fs::create_dir_all(node_path::dirname(&target)).map_err(io)?;
        copy_file(&source, &target).map_err(io)?;
        shared.copied.push(file);
    }
    let link = node_path::join(&[worktree, SHARED_AGENT_MEMORY_DIR]);
    if !exists(&link) {
        let memory = node_path::join(&[repo, SHARED_AGENT_MEMORY_DIR]);
        std::fs::create_dir_all(&memory).map_err(io)?;
        std::fs::create_dir_all(node_path::dirname(&link)).map_err(io)?;
        std::os::unix::fs::symlink(Path::new(&memory), Path::new(&link)).map_err(io)?;
        // A folder pattern such as `.claude/agent-memory-local/` does not match a link.
        if !is_ignored(env, worktree, SHARED_AGENT_MEMORY_DIR).await {
            ignore_in_repo(env, worktree, &format!("/{SHARED_AGENT_MEMORY_DIR}")).await?;
        }
        shared.linked_agent_memory = true;
    }
    Ok(shared)
}

#[cfg(test)]
mod tests;
