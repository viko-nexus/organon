//! Project creation without the network (trpc/router/project, wave 3e first part):
//! `project.create` in the `empty`, `folder` and `importLocal` modes, and
//! `project.initializeGit` (handlers.ts, utils/resolve-repo.ts).
//!
//! Only the way through is answered here. Every refusal comes before a write, or after one the
//! original makes again to the same end: a claimed folder is removed first, `git init` in place
//! and the empty first commit are what the original's own retry finds done (`adoptLocalRepo`
//! commits onto an unborn branch, and the scaffold commit runs no hooks). So a refusal goes to
//! the original, which gives its own answer. Git runs with this process's environment, as
//! `createUserSimpleGit(path)` without an `env` runs it; the branch `initializeGit` reads runs
//! with git's resolved environment (`ctx.git`).

use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Map, Value, json};

use super::git_write::says_permission_denied;
use super::project::git_entry_above;
use super::{Answer, Caller, Ctx, read_db, write_db};
use crate::bridge::{Bridge, Change, Message, WorkspaceChange};
use crate::github_remote::{GitHubRemote, parse_github_remote};
use crate::trpc::{Call, Output};

/// Runs `git <args>` in `cwd` as `createUserSimpleGit(cwd)` does: this process's environment,
/// with what simple-git adds. `Err` when simple-git would reject: a failed start, or a non-zero
/// exit with something on stderr; the text is stdout, then stderr.
pub(super) async fn run(cwd: &str, args: &[&str]) -> Result<String, String> {
    run_with(cwd, args, &[]).await
}

/// Without the owner's git config in tests, with a fixed identity there for the first commit.
const TEST_SCAFFOLD_ENV: [(&str, &str); 6] = [
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_AUTHOR_NAME", "T"),
    ("GIT_AUTHOR_EMAIL", "t@t"),
    ("GIT_COMMITTER_NAME", "T"),
    ("GIT_COMMITTER_EMAIL", "t@t"),
];

/// [`run`] for a new repository's scaffold (`git init` and the first commit).
async fn scaffold(cwd: &str, args: &[&str]) -> Result<String, String> {
    let env: &[(&str, &str)] = if cfg!(test) { &TEST_SCAFFOLD_ENV } else { &[] };
    run_with(cwd, args, env).await
}

async fn run_with(cwd: &str, args: &[&str], env: &[(&str, &str)]) -> Result<String, String> {
    let output = crate::git_binary::command()
        .env("GIT_TEST_DISALLOW_ABBREVIATED_OPTIONS", "false")
        .envs(env.iter().copied())
        .args(args)
        .current_dir(cwd)
        .stdin(std::process::Stdio::null())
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

/// `getPathState(path) === "directory"`: a directory this process may open.
pub(super) fn readable_directory(path: &str) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_dir()) && std::fs::File::open(path).is_ok()
}

/// `tryRevParseGitRoot`: the repository's top folder, `None` for a folder git says is not in
/// one. `Err` for what the original refuses or reads its own way: git that cannot run, a
/// refused permission (git's own, or a folder it cannot even start in), a `.git` entry above
/// that git skipped, a folder that is gone.
pub(super) async fn toplevel(path: &str) -> Result<Option<String>, ()> {
    match run(path, &["rev-parse", "--show-toplevel"]).await {
        Ok(out) => {
            let root = out.strip_suffix('\n').unwrap_or(&out);
            if root.is_empty() {
                Err(())
            } else {
                Ok(Some(root.to_owned()))
            }
        }
        Err(text) => {
            if text.contains("xcode-select:")
                || says_permission_denied(&text)
                || git_entry_above(path)
                || !readable_directory(path)
            {
                Err(())
            } else {
                Ok(None)
            }
        }
    }
}

/// `scaffoldCommitArgs` and the `--allow-empty` first commit (`commitInitialEmpty`).
pub(super) async fn commit_initial_empty(repo: &str) -> Result<(), ()> {
    scaffold(
        repo,
        &[
            "-c",
            "core.hooksPath=",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--no-verify",
            "--allow-empty",
            "-m",
            "Initial commit",
        ],
    )
    .await
    .map(|_| ())
    .map_err(|_| ())
}

/// `ensureNotUnborn`: a repository with no commit gets the empty first one.
pub(super) async fn ensure_not_unborn(repo: &str) -> Result<(), ()> {
    if run(repo, &["rev-parse", "--verify", "HEAD"]).await.is_ok() {
        return Ok(());
    }
    run(repo, &["symbolic-ref", "-q", "HEAD"])
        .await
        .map_err(|_| ())?;
    commit_initial_empty(repo).await
}

/// `gitInitMainBranch`: `git init --initial-branch=main`, else plain `git init`.
pub(super) async fn init_main_branch(path: &str) -> Result<(), ()> {
    if let Err(text) = scaffold(path, &["init", "--initial-branch=main"]).await {
        if text.contains("xcode-select:") {
            return Err(());
        }
        scaffold(path, &["init"]).await.map_err(|_| ())?;
    }
    Ok(())
}

/// `ResolvedRepo`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Resolved {
    pub(super) repo_path: String,
    pub(super) remote_name: Option<String>,
    pub(super) parsed: Option<GitHubRemote>,
}

/// `getAllRemoteUrls`: remote name to URL from `git config`, in the order git lists them; a
/// name seen again keeps its place and takes the later URL, as a JavaScript `Map` does.
pub(super) fn remote_urls(output: &str) -> Vec<(String, String)> {
    let mut remotes: Vec<(String, String)> = Vec::new();
    for line in output.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let Some(space) = line.find(' ').filter(|&i| i > 0) else {
            continue;
        };
        let (key, url) = (&line[..space], &line[space + 1..]);
        let Some(name) = key
            .strip_prefix("remote.")
            .and_then(|k| k.strip_suffix(".url"))
            .filter(|n| !n.is_empty())
        else {
            continue;
        };
        if url.is_empty() {
            continue;
        }
        match remotes.iter_mut().find(|(n, _)| n == name) {
            Some(entry) => entry.1 = url.to_owned(),
            None => remotes.push((name.to_owned(), url.to_owned())),
        }
    }
    remotes
}

/// `resolveRemotesFor`: `origin` when it is a GitHub remote, else the first that is.
async fn resolve_remotes(root: &str) -> Resolved {
    let output = run(root, &["config", "--get-regexp", r"^remote\..*\.url$"])
        .await
        .unwrap_or_default();
    let github: Vec<(String, GitHubRemote)> = remote_urls(&output)
        .into_iter()
        .filter_map(|(name, url)| parse_github_remote(&url).map(|p| (name, p)))
        .collect();
    let chosen = github
        .iter()
        .find(|(name, _)| name == "origin")
        .or_else(|| github.first())
        .cloned();
    Resolved {
        repo_path: root.to_owned(),
        remote_name: chosen.as_ref().map(|(n, _)| n.clone()),
        parsed: chosen.map(|(_, p)| p),
    }
}

/// `adoptLocalRepo`.
pub(super) async fn adopt(path: &str) -> Result<Resolved, ()> {
    if !readable_directory(path) {
        return Err(());
    }
    let root = toplevel(path).await?.ok_or(())?;
    ensure_not_unborn(&root).await?;
    Ok(resolve_remotes(&root).await)
}

/// `initLocalRepoInPlace`.
async fn init_in_place(path: &str) -> Result<Resolved, ()> {
    if !readable_directory(path) {
        return Err(());
    }
    if let Some(root) = toplevel(path).await? {
        return adopt(&root).await;
    }
    init_main_branch(path).await?;
    commit_initial_empty(path).await?;
    // `resolveLocalRepo`.
    if !readable_directory(path) {
        return Err(());
    }
    let root = toplevel(path).await?.ok_or(())?;
    Ok(resolve_remotes(&root).await)
}

/// `dirNameForEmpty`: the name with every run of other characters made one `-`, trimmed of
/// `-`; `None` when nothing is left.
pub(super) fn dir_name(name: &str) -> Option<String> {
    let mut slug = String::new();
    let mut in_run = false;
    for c in crate::js::trim(name).chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
            slug.push(c);
            in_run = false;
        } else if !in_run {
            slug.push('-');
            in_run = true;
        }
    }
    let slug = slug.trim_matches('-');
    (!slug.is_empty()).then(|| slug.to_owned())
}

/// `claimNewProjectDir`: the parent made when missing, then the new folder made alone, so a
/// folder that is there already is never taken. `None` for the original.
pub(super) fn claim_new_dir(parent: &str, name: &str) -> Option<String> {
    if !crate::node_path::is_absolute(parent) {
        return None;
    }
    let parent = crate::node_path::resolve(&[parent])?;
    match std::fs::metadata(&parent) {
        Ok(meta) if meta.is_dir() => {
            if std::fs::File::open(&parent).is_err() {
                return None;
            }
        }
        Ok(_) => return None,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(&parent).ok()?;
        }
        Err(_) => return None,
    }
    let target = crate::node_path::join(&[&parent, name]);
    std::fs::create_dir(&target).ok()?;
    Some(target)
}

/// `rollbackTargetDir`: never fails.
pub(super) fn roll_back(target: &str) {
    if let Err(error) = std::fs::remove_dir_all(target) {
        eprintln!("[front-door] could not remove {target} after a failed create: {error}");
    }
}

/// `initEmptyRepo` or, without git, `createEmptyFolder`.
pub(in crate::procedures) async fn create_empty(
    parent: &str,
    name: &str,
    init_git: bool,
) -> Option<Resolved> {
    let target = claim_new_dir(parent, name)?;
    let repo_path = if init_git {
        let made = async {
            init_main_branch(&target).await?;
            commit_initial_empty(&target).await
        };
        made.await.ok().map(|()| target.clone())
    } else {
        std::fs::canonicalize(&target)
            .ok()
            .and_then(|p| p.to_str().map(str::to_owned))
    };
    let Some(repo_path) = repo_path else {
        roll_back(&target);
        return None;
    };
    Some(Resolved {
        repo_path,
        remote_name: None,
        parsed: None,
    })
}

/// The row `persistLocalProject` inserts for a new project.
fn insert_project(
    tx: &Transaction<'_>,
    id: &str,
    resolved: &Resolved,
    name: &str,
    now: i64,
) -> rusqlite::Result<()> {
    let parsed = resolved.parsed.as_ref();
    tx.execute(
        "insert into \"projects\" (\"id\", \"repo_path\", \"repo_provider\", \"repo_owner\", \"repo_name\", \"repo_url\", \"remote_name\", \"name\", \"updated_at\", \"created_at\") values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            id,
            resolved.repo_path,
            parsed.map(|_| "github"),
            parsed.map(|p| p.owner.as_str()),
            parsed.map(|p| p.name.as_str()),
            parsed.map(|p| p.url.as_str()),
            resolved.remote_name,
            name,
            now,
            now,
        ],
    )?;
    Ok(())
}

enum Persisted {
    Created(String),
    /// A live project already has the folder (`persistExistingFolder`).
    Existing(String),
    /// Only a deleted one has it: the original restores it.
    Deleted,
}

/// `persistFromResolved`, or with `reuse` `persistExistingFolder`. `None` when nothing was
/// written and the original should take the call.
async fn persist(ctx: &Ctx, name: String, resolved: &Resolved, reuse: bool) -> Option<Persisted> {
    let id = crate::js::random_uuid()?;
    let now = super::agent_configs::now_ms();
    let resolved = resolved.clone();
    write_db(ctx, move |tx| {
        if reuse {
            let at_path = |live: bool| -> rusqlite::Result<Option<String>> {
                let sql = if live {
                    "select \"id\" from \"projects\" where (\"projects\".\"repo_path\" = ?1 and \"projects\".\"deleted_at\" is null) limit 1"
                } else {
                    "select \"id\" from \"projects\" where \"projects\".\"repo_path\" = ?1 limit 1"
                };
                tx.query_row(sql, [&resolved.repo_path], |r| r.get(0))
                    .optional()
            };
            if let Some(existing) = at_path(true)? {
                return Ok(Persisted::Existing(existing));
            }
            if at_path(false)?.is_some() {
                return Ok(Persisted::Deleted);
            }
        }
        insert_project(tx, &id, &resolved, &name, now)?;
        Ok(Persisted::Created(id))
    })
    .await
}

pub(super) fn created(project_id: &str, repo_path: &str, created: bool) -> Answer {
    Answer::Value(Output::json(json!({
        "projectId": project_id,
        "repoPath": repo_path,
        "created": created,
    })))
}

pub(super) async fn announce(bridge: &Bridge, messages: &[Message], what: &str) {
    if let Err(error) = bridge.publish(messages).await {
        eprintln!("[front-door] {what} was not reported to the original: {error:#}");
    }
}

/// A new project, or the live one that has the folder already.
pub(super) async fn finish(
    ctx: &Ctx,
    bridge: &Bridge,
    name: String,
    resolved: &Resolved,
    reuse: bool,
) -> Option<Answer> {
    match persist(ctx, name, resolved, reuse).await? {
        Persisted::Created(id) => {
            let message = Message::Project {
                project_id: id.clone(),
                change: Change::Created,
            };
            announce(bridge, &[message], &format!("project {id}")).await;
            Some(created(&id, &resolved.repo_path, true))
        }
        Persisted::Existing(id) => Some(created(&id, &resolved.repo_path, false)),
        Persisted::Deleted => None,
    }
}

/// `requireProjectFolderPath`: absolute, and not inside `.git`.
fn project_folder_path(path: &str) -> bool {
    crate::node_path::is_absolute(path) && !path.split(['/', '\\']).any(|s| s == ".git")
}

/// `name: z.string().min(1)` and the mode, as `project.create`'s schema reads them; `None`
/// for the original. `clone` and `template` are read in `project_clone`.
enum Mode {
    Empty { parent: String, init_git: bool },
    Folder { path: String },
    ImportLocal { path: String, init_if_needed: bool },
}

pub(super) fn non_empty(map: &Map<String, Value>, key: &str) -> Option<String> {
    map.get(key)?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub(super) fn flag(map: &Map<String, Value>, key: &str, default: bool) -> Option<bool> {
    match map.get(key) {
        None => Some(default),
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => None,
    }
}

fn create_input(input: &Map<String, Value>) -> Option<(String, Mode)> {
    let name = non_empty(input, "name")?;
    let mode = input.get("mode")?.as_object()?;
    let mode = match mode.get("kind")?.as_str()? {
        "empty" => Mode::Empty {
            parent: non_empty(mode, "parentDir")?,
            init_git: flag(mode, "initGit", true)?,
        },
        "folder" => Mode::Folder {
            path: non_empty(mode, "path")?,
        },
        "importLocal" => Mode::ImportLocal {
            path: non_empty(mode, "repoPath")?,
            init_if_needed: flag(mode, "initIfNeeded", false)?,
        },
        _ => return None,
    };
    Some((name, mode))
}

pub async fn create(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    let Some(bridge) = ctx.bridge.clone() else {
        return Answer::Original;
    };
    let Some(input) = super::input::object(&call) else {
        return Answer::Original;
    };
    if let Some(remote) = input.get("mode").and_then(Value::as_object).filter(|m| {
        matches!(
            m.get("kind").and_then(Value::as_str),
            Some("clone" | "template")
        )
    }) {
        let Some(name) = non_empty(&input, "name") else {
            return Answer::Original;
        };
        return super::project_clone::create(&ctx, &bridge, name, remote, &call.path, &caller.gone)
            .await;
    }
    let Some((name, mode)) = create_input(&input) else {
        return Answer::Original;
    };
    let answered = match mode {
        Mode::Empty { parent, init_git } => {
            let Some(folder) = dir_name(&name) else {
                return Answer::Original;
            };
            let Some(resolved) = create_empty(&parent, &folder, init_git).await else {
                return Answer::Original;
            };
            let answered = finish(&ctx, &bridge, name, &resolved, false).await;
            if answered.is_none() {
                roll_back(&resolved.repo_path);
            }
            answered
        }
        Mode::Folder { path } => {
            if !project_folder_path(&path) || !readable_directory(&path) {
                return Answer::Original;
            }
            let resolved = match toplevel(&path).await {
                Err(()) => return Answer::Original,
                Ok(Some(root)) => adopt(&root).await,
                Ok(None) => std::fs::canonicalize(&path)
                    .ok()
                    .and_then(|p| p.to_str().map(str::to_owned))
                    .map(|repo_path| Resolved {
                        repo_path,
                        remote_name: None,
                        parsed: None,
                    })
                    .ok_or(()),
            };
            let Ok(resolved) = resolved else {
                return Answer::Original;
            };
            finish(&ctx, &bridge, name, &resolved, true).await
        }
        Mode::ImportLocal {
            path,
            init_if_needed,
        } => {
            // A relative path is read against host-service's working folder.
            if !crate::node_path::is_absolute(&path) {
                return Answer::Original;
            }
            let resolved = if !init_if_needed {
                adopt(&path).await
            } else {
                match toplevel(&path).await {
                    Err(()) => Err(()),
                    Ok(Some(root)) => adopt(&root).await,
                    Ok(None) => init_in_place(&path).await,
                }
            };
            let Ok(resolved) = resolved else {
                return Answer::Original;
            };
            finish(&ctx, &bridge, name, &resolved, true).await
        }
    };
    answered.unwrap_or(Answer::Original)
}

/// `getCurrentBranchName` with git's resolved environment: `symbolic-ref`, else `rev-parse`
/// when that throws; `None` for a detached `HEAD`.
pub(super) async fn current_branch(repo: &str) -> Option<String> {
    let env = crate::git_env::for_repo(repo).await;
    match super::git_write::run(&env, repo, &["symbolic-ref", "--short", "HEAD"]).await {
        Ok(out) => Some(crate::js::trim(&out).to_owned()).filter(|b| !b.is_empty()),
        Err(_) => {
            let out = super::git_write::run(&env, repo, &["rev-parse", "--abbrev-ref", "HEAD"])
                .await
                .ok()?;
            Some(crate::js::trim(&out).to_owned()).filter(|b| !b.is_empty() && b != "HEAD")
        }
    }
}

/// The live project's folder (`requireLocalProject`, `requireProjectRepoPath`).
async fn live_project_folder(ctx: &Ctx, project_id: String) -> Option<String> {
    let repo_path: Option<String> = read_db(ctx, move |conn| {
        conn.query_row(
            "select \"repo_path\" from \"projects\" where (\"projects\".\"id\" = ?1 and \"projects\".\"deleted_at\" is null) limit 1",
            [&project_id],
            |r| r.get(0),
        )
        .optional()
    })
    .await?;
    repo_path.filter(|p| std::fs::metadata(p).is_ok_and(|m| m.is_dir()))
}

/// The local workspaces with no branch get `branch`, as `updateLocalWorkspace` writes it: the
/// ids, oldest first.
async fn give_branch(ctx: &Ctx, project_id: String, branch: String) -> Option<Vec<String>> {
    let now = super::agent_configs::now_ms();
    write_db(ctx, move |tx| {
        let mut select = tx.prepare(
            "select \"id\", \"branch\" from \"workspaces\" where (\"workspaces\".\"project_id\" = ?1 and \"workspaces\".\"type\" = 'local' and \"workspaces\".\"archived_at\" is null) order by \"workspaces\".\"created_at\" asc",
        )?;
        let rows: Vec<(String, Option<String>)> = select
            .query_map([&project_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut given = Vec::new();
        for (id, current) in rows {
            if current.is_some() {
                continue;
            }
            tx.execute(
                "update \"workspaces\" set \"branch\" = ?1, \"updated_at\" = ?2 where \"workspaces\".\"id\" = ?3",
                params![branch, now, id],
            )?;
            given.push(id);
        }
        Ok(given)
    })
    .await
}

/// What `updateLocalWorkspace` sends for each workspace given a branch.
fn branch_messages(ids: &[String]) -> Vec<Message> {
    ids.iter()
        .flat_map(|id| {
            [
                Message::BranchChosen {
                    workspace_id: id.clone(),
                },
                Message::Workspace {
                    workspace_id: id.clone(),
                    change: WorkspaceChange::Updated,
                },
            ]
        })
        .collect()
}

pub async fn initialize_git(ctx: Ctx, call: Call) -> Answer {
    let Some(bridge) = ctx.bridge.clone() else {
        return Answer::Original;
    };
    let Some(project_id) = super::project::uuid_input(&call, "projectId") else {
        return Answer::Original;
    };
    let Some(repo_path) = live_project_folder(&ctx, project_id.clone()).await else {
        return Answer::Original;
    };
    let real = std::fs::canonicalize(&repo_path)
        .ok()
        .and_then(|p| p.to_str().map(str::to_owned));
    match toplevel(&repo_path).await {
        Err(()) => return Answer::Original,
        Ok(Some(root)) if Some(&root) != real.as_ref() => return Answer::Original,
        Ok(_) => {}
    }
    if init_in_place(&repo_path).await.is_err() {
        return Answer::Original;
    }
    let Some(branch) = current_branch(&repo_path).await else {
        return Answer::Original;
    };
    let Some(given) = give_branch(&ctx, project_id.clone(), branch.clone()).await else {
        return Answer::Original;
    };
    if !given.is_empty() {
        announce(
            &bridge,
            &branch_messages(&given),
            &format!("the branch of project {project_id}'s workspaces"),
        )
        .await;
    }
    Answer::Value(Output::json(json!({ "branch": branch })))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn folder_names_follow_dir_name_for_empty() {
        assert_eq!(dir_name("My App!").as_deref(), Some("My-App"));
        assert_eq!(dir_name("  a  b  ").as_deref(), Some("a-b"));
        assert_eq!(dir_name("--x--").as_deref(), Some("x"));
        assert_eq!(dir_name("café au lait").as_deref(), Some("caf-au-lait"));
        assert_eq!(dir_name("v1.2_rc").as_deref(), Some("v1.2_rc"));
        assert_eq!(dir_name(".").as_deref(), Some("."));
        assert_eq!(dir_name("!!!"), None);
        assert_eq!(dir_name("   "), None);
    }

    #[test]
    fn remotes_are_read_as_get_all_remote_urls_reads_them() {
        let out = "remote.upstream.url git@github.com:acme/up.git\r\nremote.origin.url https://github.com/acme/demo\nremote.foo.url.url x\nremote..url y\nremote.empty.url \nbroken\nremote.upstream.url git@github.com:acme/later.git\n";
        assert_eq!(
            remote_urls(out),
            [
                (
                    "upstream".to_owned(),
                    "git@github.com:acme/later.git".to_owned()
                ),
                (
                    "origin".to_owned(),
                    "https://github.com/acme/demo".to_owned()
                ),
                ("foo.url".to_owned(), "x".to_owned()),
            ]
        );
    }

    #[test]
    fn a_project_folder_is_absolute_and_outside_git() {
        assert!(project_folder_path("/r/app"));
        assert!(!project_folder_path("r/app"));
        assert!(!project_folder_path("/r/.git/x"));
        assert!(!project_folder_path("/r/.git"));
        assert!(project_folder_path("/r/.github"));
    }

    fn git(root: &str, args: &[&str]) -> std::io::Result<String> {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }

    #[tokio::test]
    async fn an_empty_project_is_made_and_rolled_back_as_the_original_does() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let parent = format!("{}/deep/er", dir.path().canonicalize()?.display());
        let made = create_empty(&parent, "app", false)
            .await
            .ok_or_else(|| anyhow::anyhow!("not made"))?;
        assert_eq!(made.repo_path, format!("{parent}/app"));
        assert!(!std::path::Path::new(&format!("{parent}/app/.git")).exists());
        // The folder is there now: never taken.
        assert!(create_empty(&parent, "app", true).await.is_none());
        assert!(claim_new_dir("relative/dir", "x").is_none());
        let file = format!("{parent}/file");
        std::fs::write(&file, "f")?;
        assert!(claim_new_dir(&file, "x").is_none());
        Ok(())
    }

    #[tokio::test]
    async fn an_unborn_repository_gets_its_first_commit() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?.display().to_string();
        git(&root, &["init", "-q", "-b", "main"])?;
        git(&root, &["config", "user.name", "T"])?;
        git(&root, &["config", "user.email", "t@t"])?;
        git(
            &root,
            &["remote", "add", "origin", "git@github.com:acme/demo.git"],
        )?;
        let adopted = adopt(&root)
            .await
            .map_err(|()| anyhow::anyhow!("refused"))?;
        assert_eq!(adopted.repo_path, root);
        assert_eq!(adopted.remote_name.as_deref(), Some("origin"));
        assert_eq!(
            adopted.parsed.map(|p| p.url),
            Some("https://github.com/acme/demo".to_owned())
        );
        assert_eq!(git(&root, &["log", "--format=%s"])?, "Initial commit");
        // Adopted again: nothing more is committed.
        adopt(&root)
            .await
            .map_err(|()| anyhow::anyhow!("refused"))?;
        assert_eq!(git(&root, &["rev-list", "--count", "HEAD"])?, "1");
        Ok(())
    }

    #[tokio::test]
    async fn a_folder_is_initialized_in_place() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?.display().to_string();
        std::fs::write(format!("{root}/a.txt"), "a")?;
        assert_eq!(toplevel(&root).await, Ok(None));
        let made = init_in_place(&root)
            .await
            .map_err(|()| anyhow::anyhow!("refused"))?;
        assert_eq!(made.repo_path, root);
        assert_eq!(made.remote_name, None);
        assert_eq!(git(&root, &["branch", "--show-current"])?, "main");
        assert_eq!(git(&root, &["status", "--porcelain"])?, "?? a.txt");
        assert_eq!(current_branch(&root).await.as_deref(), Some("main"));
        git(&root, &["checkout", "-q", "--detach"])?;
        assert_eq!(current_branch(&root).await, None);
        // A folder that is gone, and one inside `.git`, are the original's.
        assert_eq!(toplevel(&format!("{root}/gone")).await, Err(()));
        assert!(!readable_directory(&format!("{root}/gone")));
        Ok(())
    }

    #[test]
    fn workspaces_given_a_branch_report_as_update_local_workspace_does() {
        let kinds =
            serde_json::to_value(branch_messages(&["a".into(), "b".into()])).unwrap_or_default();
        assert_eq!(
            kinds,
            json!([
                { "kind": "branchChosen", "workspaceId": "a" },
                { "kind": "workspace", "workspaceId": "a", "change": "updated" },
                { "kind": "branchChosen", "workspaceId": "b" },
                { "kind": "workspace", "workspaceId": "b", "change": "updated" },
            ])
        );
    }

    /// A host database with the two tables these procedures write, and a context with a
    /// bridge that records what it is sent.
    pub(crate) async fn host()
    -> anyhow::Result<(tempfile::TempDir, Ctx, crate::bridge::testing::Seen)> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("host.db");
        let conn = rusqlite::Connection::open(&path)?;
        conn.execute_batch(
            "create table projects (id text primary key, repo_path text not null,
                repo_provider text, repo_owner text, repo_name text, repo_url text,
                remote_name text, worktree_base_dir text, branch_prefix_mode text,
                branch_prefix_custom text, icon text, color text, sparse_checkout_paths text,
                naming_instructions text, name text not null default '', deleted_at integer,
                deleted_by_user_id text, updated_at integer not null default 0,
                created_at integer not null);
             create table workspaces (id text primary key, project_id text,
                worktree_path text not null, branch text, name text not null default '',
                type text not null default 'worktree', created_at integer not null,
                updated_at integer not null default 0, archived_at integer,
                archive_reason text);",
        )?;
        drop(conn);
        let (base, seen) = crate::bridge::testing::server(axum::http::StatusCode::OK).await;
        let path = path.to_string_lossy().into_owned();
        let mut ctx = super::super::tests::ctx(&[("HOST_DB_PATH", &path)]);
        ctx.bridge = Some(Bridge::new(&base, "s".into(), reqwest::Client::new()));
        Ok((dir, ctx, seen))
    }

    pub(crate) fn call(path: &str, input: Value) -> Call {
        Call {
            path: path.into(),
            input: Some(json!({ "json": input })),
        }
    }

    pub(crate) fn value(answer: Answer) -> Option<Value> {
        match answer {
            Answer::Value(out) => Some(out.json_value()),
            _ => None,
        }
    }

    pub(crate) fn sent(seen: &crate::bridge::testing::Seen) -> Vec<Value> {
        seen.lock()
            .map(|s| s.iter().map(|(_, body)| body["messages"].clone()).collect())
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn a_project_is_created_reused_or_left_to_the_original() -> anyhow::Result<()> {
        let (db_dir, ctx, seen) = host().await?;
        let parent = db_dir.path().canonicalize()?.display().to_string();
        let empty = json!({ "name": "My App", "mode": { "kind": "empty", "parentDir": parent, "initGit": false } });
        let made = value(
            create(
                ctx.clone(),
                call("project.create", empty),
                Caller::default(),
            )
            .await,
        )
        .ok_or_else(|| anyhow::anyhow!("not created"))?;
        let repo = format!("{parent}/My-App");
        let id = made["projectId"].as_str().unwrap_or_default().to_owned();
        assert_eq!(
            made,
            json!({ "projectId": id, "repoPath": repo, "created": true })
        );
        assert!(super::super::config::is_uuid(&id));
        let conn = rusqlite::Connection::open(ctx.db_path.clone().unwrap_or_default())?;
        let (name, path, created_at): (String, String, i64) = conn.query_row(
            "select name, repo_path, created_at from projects where id = ?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        assert_eq!((name.as_str(), path.as_str()), ("My App", repo.as_str()));
        assert!(created_at > 0);
        assert_eq!(
            sent(&seen),
            [json!([{ "kind": "project", "projectId": id, "change": "created" }])]
        );
        // The same folder again: the live project, unchanged, and no event.
        let folder = json!({ "name": "Other", "mode": { "kind": "folder", "path": repo } });
        let again = value(
            create(
                ctx.clone(),
                call("project.create", folder.clone()),
                Caller::default(),
            )
            .await,
        );
        assert_eq!(
            again,
            Some(json!({ "projectId": id, "repoPath": repo, "created": false }))
        );
        assert_eq!(sent(&seen).len(), 1);
        // Only a deleted project has it: the original restores it.
        conn.execute("update projects set deleted_at = 5 where id = ?1", [&id])?;
        assert!(matches!(
            create(
                ctx.clone(),
                call("project.create", folder),
                Caller::default()
            )
            .await,
            Answer::Original
        ));
        // A name with nothing left for a folder, and a folder that is there already.
        let bang = json!({ "name": "!!!", "mode": { "kind": "empty", "parentDir": parent } });
        assert!(matches!(
            create(ctx.clone(), call("project.create", bang), Caller::default()).await,
            Answer::Original
        ));
        let taken = json!({ "name": "My App", "mode": { "kind": "empty", "parentDir": parent } });
        assert!(matches!(
            create(
                ctx.clone(),
                call("project.create", taken),
                Caller::default()
            )
            .await,
            Answer::Original
        ));
        Ok(())
    }

    #[tokio::test]
    async fn initializing_git_gives_the_local_workspaces_their_branch() -> anyhow::Result<()> {
        let (db_dir, ctx, seen) = host().await?;
        let folder = tempfile::tempdir()?;
        let root = folder.path().canonicalize()?.display().to_string();
        let project = "11111111-1111-4111-8111-111111111111";
        let conn = rusqlite::Connection::open(ctx.db_path.clone().unwrap_or_default())?;
        conn.execute(
            "insert into projects (id, repo_path, name, created_at) values (?1, ?2, 'p', 1)",
            params![project, root],
        )?;
        conn.execute_batch(&format!(
            "insert into workspaces (id, project_id, worktree_path, branch, type, created_at) values
               ('second', '{project}', '{root}', null, 'local', 3),
               ('first', '{project}', '{root}', null, 'local', 2),
               ('named', '{project}', '{root}', 'kept', 'local', 1),
               ('worktree', '{project}', '{root}/w', null, 'worktree', 1);"
        ))?;
        let input = json!({ "projectId": project });
        let answer = value(initialize_git(ctx.clone(), call("project.initializeGit", input)).await);
        assert_eq!(answer, Some(json!({ "branch": "main" })));
        assert_eq!(git(&root, &["log", "--format=%s"])?, "Initial commit");
        let branch = |id: &str| -> rusqlite::Result<Option<String>> {
            conn.query_row("select branch from workspaces where id = ?1", [id], |r| {
                r.get(0)
            })
        };
        assert_eq!(branch("first")?.as_deref(), Some("main"));
        assert_eq!(branch("second")?.as_deref(), Some("main"));
        assert_eq!(branch("named")?.as_deref(), Some("kept"));
        assert_eq!(branch("worktree")?, None);
        assert_eq!(
            sent(&seen),
            [json!([
                { "kind": "branchChosen", "workspaceId": "first" },
                { "kind": "workspace", "workspaceId": "first", "change": "updated" },
                { "kind": "branchChosen", "workspaceId": "second" },
                { "kind": "workspace", "workspaceId": "second", "change": "updated" },
            ])]
        );
        // A folder inside another repository is the original's to refuse.
        let inner = format!("{root}/inner");
        std::fs::create_dir(&inner)?;
        conn.execute(
            "update projects set repo_path = ?1 where id = ?2",
            params![inner, project],
        )?;
        let input = json!({ "projectId": project });
        assert!(matches!(
            initialize_git(ctx.clone(), call("project.initializeGit", input)).await,
            Answer::Original
        ));
        drop(db_dir);
        Ok(())
    }

    #[tokio::test]
    async fn without_the_bridge_the_original_creates() {
        let call = Call {
            path: "project.create".into(),
            input: Some(
                json!({ "json": { "name": "x", "mode": { "kind": "empty", "parentDir": "/tmp" } } }),
            ),
        };
        let ctx = super::super::tests::ctx(&[]);
        assert!(matches!(
            create(ctx, call, Caller::default()).await,
            Answer::Original
        ));
    }

    #[test]
    fn the_schema_is_read_as_project_create_reads_it() {
        let read = |v: Value| create_input(v.as_object().unwrap_or(&Map::new())).is_some();
        assert!(read(
            json!({ "name": "a", "mode": { "kind": "empty", "parentDir": "/p" } })
        ));
        assert!(read(
            json!({ "name": "a", "mode": { "kind": "empty", "parentDir": "/p", "initGit": false } })
        ));
        assert!(!read(
            json!({ "name": "a", "mode": { "kind": "empty", "parentDir": "/p", "initGit": null } })
        ));
        assert!(!read(
            json!({ "name": "", "mode": { "kind": "folder", "path": "/p" } })
        ));
        assert!(!read(
            json!({ "name": "a", "mode": { "kind": "folder", "path": "" } })
        ));
        assert!(read(
            json!({ "name": "a", "mode": { "kind": "importLocal", "repoPath": "/p", "initIfNeeded": true } })
        ));
        assert!(!read(
            json!({ "name": "a", "mode": { "kind": "clone", "parentDir": "/p", "url": "u" } })
        ));
        assert!(!read(json!({ "name": "a" })));
    }
}
