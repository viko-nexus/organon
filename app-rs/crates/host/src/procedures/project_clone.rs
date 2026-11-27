//! Projects that reach a remote (trpc/router/project, wave 3e second part): `project.create` in
//! the `clone` and `template` modes, and `project.setup` (handlers.ts, project.ts,
//! utils/resolve-repo.ts, utils/persist-project.ts).
//!
//! The clone runs with what `credentials.getCredentials(url)` gives (`git_env::for_remote`): the
//! login shell's environment, `GIT_TERMINAL_PROMPT=0` and, for an https remote with a token, an
//! askpass. A failed clone is answered here as the original answers it, after the claimed folder
//! is removed: sending the call on would reach the remote a second time. Every other refusal
//! comes before a write, or after the claimed folder is removed, and goes to the original, which
//! runs the same steps to its own end. Steps after the clone that use git run with this
//! process's environment, as `createUserSimpleGit(path)` without an `env` runs them.

use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Map, Value, json};

use super::git_remote::{bad_request, environmental, git_failure, tools_missing};
use super::project_create::{
    Resolved, adopt, announce, claim_new_dir, dir_name, ensure_not_unborn, finish, flag,
    init_main_branch, non_empty, readable_directory, remote_urls, roll_back, run, toplevel,
};
use super::{Answer, Ctx, Gone, read_db, write_db};
use crate::bridge::{Bridge, Change, Message, WorkspaceChange};
use crate::git_env::Env;
use crate::github_remote::parse_github_remote;
use crate::trpc::{Call, Output, procedure_error};

/// `deriveCloneDirectoryName`: the last segment of the URL without its query, trailing slashes
/// and `.git`; `None` when nothing usable is left. A URL with a line break goes to the original
/// (JavaScript's `.` stops there).
fn clone_dir_name(url: &str) -> Option<String> {
    let url = crate::js::trim(url);
    if url.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
        return None;
    }
    let url = url.find(['?', '#']).map_or(url, |at| &url[..at]);
    let url = url.trim_end_matches(['/', '\\']);
    let url = match url.len().checked_sub(4) {
        Some(at) if url.is_char_boundary(at) && url[at..].eq_ignore_ascii_case(".git") => {
            &url[..at]
        }
        _ => url,
    };
    let last = url.split(['/', ':', '\\']).rfind(|s| !s.is_empty())?;
    (last != "." && last != "..").then(|| last.to_owned())
}

/// git's `is_url`: a letter, then letters, digits, `+`, `-` or `.`, then `://`.
fn is_url(url: &str) -> bool {
    let Some(colon) = url.find(':') else {
        return false;
    };
    let mut scheme = url[..colon].chars();
    scheme.next().is_some_and(|c| c.is_ascii_alphabetic())
        && scheme.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        && url[colon..].starts_with("://")
}

/// A source git reads as a path relative to its working folder: not a URL, no `:` before the
/// first `/` (`url_is_local_not_ssh`), and not absolute. Such a clone goes to the original,
/// which reads it against its own working folder.
fn relative_source(url: &str) -> bool {
    if is_url(url) || url.starts_with('/') {
        return false;
    }
    match (url.find(':'), url.find('/')) {
        (Some(colon), Some(slash)) => slash < colon,
        (Some(_), None) => false,
        (None, _) => true,
    }
}

enum Cloned {
    Done,
    /// git did not start: the original's own try says why.
    Unstarted,
    Failed(String),
    /// The client went away and git was stopped (`signal` aborted).
    Abandoned,
}

/// `createUserSimpleGit(undefined, { env, abort }).clone(url, target, extra)`: `git clone
/// <extra> -- <url> <target>` with `env` alone, as simple-git's `.env()` sets it, in this
/// process's working folder (host-service's runs it in its own). A failure is what simple-git
/// rejects: a non-zero exit with something on stderr, its text stdout then stderr. git is
/// stopped when the client goes away.
async fn git_clone(env: &Env, url: &str, target: &str, extra: &[&str], gone: &Gone) -> Cloned {
    let output = crate::git_binary::command_with_env(env)
        .env("GIT_TEST_DISALLOW_ABBREVIATED_OPTIONS", "false")
        .arg("clone")
        .args(extra)
        .args(["--", url, target])
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::select! {
        output = output => output,
        () = gone.wait() => return Cloned::Abandoned,
    };
    let Ok(output) = output else {
        return Cloned::Unstarted;
    };
    if !output.status.success() && !output.stderr.is_empty() {
        return Cloned::Failed(format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Cloned::Done
}

/// `resolveMatchingSlug`: the repository, its first commit when it has none, and the first
/// GitHub remote whose `owner/name` is `slug`, ignoring case.
async fn matching_slug(path: &str, slug: &str) -> Result<Resolved, ()> {
    if !readable_directory(path) {
        return Err(());
    }
    let root = toplevel(path).await?.ok_or(())?;
    ensure_not_unborn(&root).await?;
    let output = run(&root, &["config", "--get-regexp", r"^remote\..*\.url$"])
        .await
        .unwrap_or_default();
    let wanted = slug.to_lowercase();
    remote_urls(&output)
        .into_iter()
        .filter_map(|(name, url)| parse_github_remote(&url).map(|p| (name, p)))
        .find(|(_, p)| format!("{}/{}", p.owner, p.name).to_lowercase() == wanted)
        .map(|(name, parsed)| Resolved {
            repo_path: root,
            remote_name: Some(name),
            parsed: Some(parsed),
        })
        .ok_or(())
}

/// How a step ended when it did not give a repository.
enum Refused {
    /// Nothing is left of the try: the original takes the call.
    Original,
    /// The original's own answer, given here.
    Answer(Answer),
}

/// `cloneRepoInto(url, parentDir, credentials, signal)`: the folder claimed under the parent,
/// the clone, then the repository adopted or checked against the GitHub URL's `owner/name`. The
/// folder is removed on every failure, and when the client goes away during the clone or right
/// after it; the claimed folder is returned with what was resolved.
async fn clone_into(
    url: &str,
    parent: &str,
    path: &str,
    gone: &Gone,
) -> Result<(Resolved, String), Refused> {
    if relative_source(url) {
        return Err(Refused::Original);
    }
    let parsed = parse_github_remote(url);
    let slug = parsed.as_ref().map(|p| format!("{}/{}", p.owner, p.name));
    let name = match parsed {
        Some(p) => p.name,
        None => clone_dir_name(url).ok_or(Refused::Original)?,
    };
    let target = claim_new_dir(parent, &name).ok_or(Refused::Original)?;
    let env = crate::git_env::for_remote(url).await;
    match git_clone(&env, url, &target, &[], gone).await {
        Cloned::Done if gone.is_gone() => {
            roll_back(&target);
            return Err(Refused::Answer(abandoned(path)));
        }
        Cloned::Done => {}
        Cloned::Abandoned => {
            roll_back(&target);
            return Err(Refused::Answer(abandoned(path)));
        }
        Cloned::Unstarted => {
            roll_back(&target);
            return Err(Refused::Original);
        }
        Cloned::Failed(message) => {
            roll_back(&target);
            if tools_missing(&message) {
                return Err(Refused::Original);
            }
            let answer = environmental(&message, path).unwrap_or_else(|| {
                bad_request(&format!("Failed to clone repository: {message}"), path)
            });
            return Err(Refused::Answer(answer));
        }
    }
    let resolved = match slug {
        Some(slug) => matching_slug(&target, &slug).await,
        None => adopt(&target).await,
    };
    match resolved {
        Ok(resolved) => Ok((resolved, target)),
        Err(()) => {
            roll_back(&target);
            Err(Refused::Original)
        }
    }
}

/// What a clone the client left is answered with. Nothing reads it; it must not go to the
/// original, which would clone again.
fn abandoned(path: &str) -> Answer {
    bad_request(
        "Failed to clone repository: This operation was aborted",
        path,
    )
}

/// `asInitialCommitTrpcError`.
fn initial_commit_failure(message: &str, path: &str) -> Answer {
    let (code, text) = if message.contains("empty ident")
        || message.contains("user.email")
        || message.contains("user.name")
    {
        (
            "PRECONDITION_FAILED",
            r#"Git user is not configured. Run: git config --global user.name "Your Name" && git config --global user.email "you@example.com""#.to_owned(),
        )
    } else {
        (
            "INTERNAL_SERVER_ERROR",
            format!("Failed to create initial commit: {message}"),
        )
    };
    let (shape, meta) = procedure_error(code, &text, path);
    Answer::Error(shape, meta)
}

/// `cloneTemplateInto` under `classifyGitFailure`: a shallow clone, its history dropped, then a
/// new repository with one commit of every file. The folder is removed on every failure.
async fn template_into(
    url: &str,
    parent: &str,
    folder: &str,
    path: &str,
) -> Result<String, Refused> {
    let target = claim_new_dir(parent, folder).ok_or(Refused::Original)?;
    let refused = |refused: Refused| {
        roll_back(&target);
        Err(refused)
    };
    let env = crate::git_env::for_remote(url).await;
    // No `signal` reaches a template's clone.
    match git_clone(&env, url, &target, &["--depth=1"], &Gone::default()).await {
        Cloned::Done => {}
        Cloned::Unstarted | Cloned::Abandoned => return refused(Refused::Original),
        Cloned::Failed(message) => return refused(Refused::Answer(git_failure(message, path))),
    }
    let git_dir = crate::node_path::join(&[&target, ".git"]);
    match std::fs::remove_dir_all(&git_dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return refused(Refused::Original),
    }
    if init_main_branch(&target).await.is_err() || run(&target, &["add", "."]).await.is_err() {
        return refused(Refused::Original);
    }
    let commit = run(
        &target,
        &[
            "-c",
            "core.hooksPath=",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--no-verify",
            "-m",
            "Initial commit",
        ],
    )
    .await;
    if let Err(message) = commit {
        return refused(Refused::Answer(initial_commit_failure(&message, path)));
    }
    Ok(target)
}

/// `project.create`'s `clone` and `template` modes; `name` is already read.
pub(super) async fn create(
    ctx: &Ctx,
    bridge: &Bridge,
    name: String,
    mode: &Map<String, Value>,
    path: &str,
    gone: &Gone,
) -> Answer {
    let (Some(kind), Some(parent), Some(url)) = (
        mode.get("kind").and_then(Value::as_str),
        non_empty(mode, "parentDir"),
        non_empty(mode, "url"),
    ) else {
        return Answer::Original;
    };
    let made = match kind {
        "clone" => clone_into(&url, &parent, path, gone).await,
        "template" => {
            // `z.string().min(1).refine(/^https?:\/\//i)`, then `dirNameForEmpty(name)`.
            let http = url
                .get(..8)
                .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
                || url
                    .get(..7)
                    .is_some_and(|s| s.eq_ignore_ascii_case("http://"));
            let Some(folder) = dir_name(&name).filter(|_| http) else {
                return Answer::Original;
            };
            template_into(&url, &parent, &folder, path)
                .await
                .map(|target| {
                    let resolved = Resolved {
                        repo_path: target.clone(),
                        remote_name: None,
                        parsed: None,
                    };
                    (resolved, target)
                })
        }
        _ => return Answer::Original,
    };
    let (resolved, target) = match made {
        Ok(made) => made,
        Err(Refused::Original) => return Answer::Original,
        Err(Refused::Answer(answer)) => return answer,
    };
    match finish(ctx, bridge, name, &resolved, false).await {
        Some(answer) => answer,
        None => {
            // `persistFromResolved` removes what it was given when the row is not written.
            roll_back(&target);
            Answer::Original
        }
    }
}

/// `project.setup`'s input.
struct SetupInput {
    project_id: String,
    /// `origin`: `repoCloneUrl` (nullish) and `name`.
    origin: Option<(Option<String>, Option<String>)>,
    mode: SetupMode,
}

enum SetupMode {
    Clone { parent: String },
    Import { path: String, allow_relocate: bool },
}

fn setup_input(input: &Map<String, Value>) -> Option<SetupInput> {
    let project_id = input.get("projectId")?.as_str()?;
    if !super::config::is_uuid(project_id) {
        return None;
    }
    let origin = match input.get("origin") {
        None => None,
        Some(Value::Object(origin)) => {
            let url = match origin.get("repoCloneUrl") {
                None | Some(Value::Null) => None,
                Some(Value::String(url)) => Some(url.clone()),
                Some(_) => return None,
            };
            let name = match origin.get("name") {
                None => None,
                Some(Value::String(name)) if !name.is_empty() => Some(name.clone()),
                Some(_) => return None,
            };
            Some((url, name))
        }
        Some(_) => return None,
    };
    let mode = input.get("mode")?.as_object()?;
    let mode = match mode.get("kind")?.as_str()? {
        "clone" => SetupMode::Clone {
            parent: non_empty(mode, "parentDir")?,
        },
        "import" => SetupMode::Import {
            path: non_empty(mode, "repoPath")?,
            allow_relocate: flag(mode, "allowRelocate", false)?,
        },
        _ => return None,
    };
    Some(SetupInput {
        project_id: project_id.to_owned(),
        origin,
        mode,
    })
}

/// The project's row, deleted or not: its folder and whether it is deleted.
async fn project_row(ctx: &Ctx, id: String) -> Option<Option<(String, bool)>> {
    read_db(ctx, move |conn| {
        conn.query_row(
            "select \"repo_path\", \"deleted_at\" from \"projects\" where \"projects\".\"id\" = ?1 limit 1",
            [&id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?.is_some())),
        )
        .optional()
    })
    .await
}

/// `persistLocalProject(ctx, id, resolved, { name })`: the row inserted, or its folder, remote
/// and name written over; `true` when it was there already.
fn upsert_project(
    tx: &Transaction<'_>,
    id: &str,
    resolved: &Resolved,
    name: Option<&str>,
    now: i64,
) -> rusqlite::Result<bool> {
    let existing: Option<String> = tx
        .query_row(
            "select \"name\" from \"projects\" where \"projects\".\"id\" = ?1 limit 1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    let name = name
        .map(str::to_owned)
        .or_else(|| existing.clone())
        .unwrap_or_else(|| crate::js::basename(&resolved.repo_path));
    let parsed = resolved.parsed.as_ref();
    tx.execute(
        "insert into \"projects\" (\"id\", \"repo_path\", \"repo_provider\", \"repo_owner\", \"repo_name\", \"repo_url\", \"remote_name\", \"name\", \"updated_at\", \"created_at\") values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) on conflict (\"id\") do update set \"repo_path\" = ?2, \"repo_provider\" = ?3, \"repo_owner\" = ?4, \"repo_name\" = ?5, \"repo_url\" = ?6, \"remote_name\" = ?7, \"name\" = ?8, \"updated_at\" = ?9",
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
    Ok(existing.is_some())
}

fn project_message(id: &str, existed: bool) -> Message {
    Message::Project {
        project_id: id.to_owned(),
        change: if existed {
            Change::Updated
        } else {
            Change::Created
        },
    }
}

fn repo_path_answer(repo_path: &str) -> Answer {
    Answer::Value(Output::json(json!({ "repoPath": repo_path })))
}

/// What an import writes, or why it stops before writing.
enum Imported {
    /// Another live project has the folder, or the project would move without `allowRelocate`.
    Refused,
    /// The project has the folder already: nothing is written.
    Unchanged(String),
    Written {
        existed: bool,
        moved: Vec<String>,
    },
}

/// The checks and writes of `setup`'s `import` once the folder is resolved.
async fn import_rows(
    ctx: &Ctx,
    id: String,
    resolved: Resolved,
    name: Option<String>,
    allow_relocate: bool,
) -> Option<Imported> {
    let now = super::agent_configs::now_ms();
    write_db(ctx, move |tx| {
        let owner: Option<String> = tx
            .query_row(
                "select \"id\" from \"projects\" where (\"projects\".\"repo_path\" = ?1 and \"projects\".\"deleted_at\" is null) limit 1",
                [&resolved.repo_path],
                |r| r.get(0),
            )
            .optional()?;
        if owner.is_some_and(|owner| owner != id) {
            return Ok(Imported::Refused);
        }
        let existing: Option<String> = tx
            .query_row(
                "select \"repo_path\" from \"projects\" where \"projects\".\"id\" = ?1 limit 1",
                [&id],
                |r| r.get(0),
            )
            .optional()?;
        match existing {
            Some(at) if at == resolved.repo_path => return Ok(Imported::Unchanged(at)),
            Some(_) if !allow_relocate => return Ok(Imported::Refused),
            _ => {}
        }
        let existed = upsert_project(tx, &id, &resolved, name.as_deref(), now)?;
        // Local workspaces are the checkout: when it moves, so do they.
        let mut select = tx.prepare(
            "select \"id\", \"worktree_path\" from \"workspaces\" where (\"workspaces\".\"project_id\" = ?1 and \"workspaces\".\"type\" = 'local' and \"workspaces\".\"archived_at\" is null) order by \"workspaces\".\"created_at\" asc",
        )?;
        let rows: Vec<(String, String)> = select
            .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut moved = Vec::new();
        for (workspace, at) in rows {
            if at == resolved.repo_path {
                continue;
            }
            tx.execute(
                "update \"workspaces\" set \"worktree_path\" = ?1, \"updated_at\" = ?2 where \"workspaces\".\"id\" = ?3",
                params![resolved.repo_path, now, workspace],
            )?;
            moved.push(workspace);
        }
        Ok(Imported::Written { existed, moved })
    })
    .await
}

pub async fn setup(ctx: Ctx, call: Call) -> Answer {
    if ctx.sandbox {
        return Answer::Original;
    }
    let Some(bridge) = ctx.bridge.clone() else {
        return Answer::Original;
    };
    let Some(input) = super::input::object(&call).as_ref().and_then(setup_input) else {
        return Answer::Original;
    };
    let SetupInput {
        project_id,
        origin,
        mode,
    } = input;
    // A deleted project is restored first (`restoreProject`), which is the third part's.
    let Some(existing) = project_row(&ctx, project_id.clone()).await else {
        return Answer::Original;
    };
    let existing = match existing {
        Some((_, true)) => return Answer::Original,
        Some((repo_path, false)) => Some(repo_path),
        None if origin.is_none() => return Answer::Original,
        None => None,
    };
    let (url, name) = origin.unwrap_or_default();
    match mode {
        SetupMode::Clone { parent } => {
            if let Some(repo_path) = existing {
                // The folder the clone would make; another parent would move the project.
                if !crate::node_path::is_absolute(&parent) {
                    return Answer::Original;
                }
                let base = crate::js::basename(&repo_path);
                return match crate::node_path::resolve(&[&parent, &base]) {
                    Some(at) if at == repo_path => repo_path_answer(&repo_path),
                    _ => Answer::Original,
                };
            }
            let Some(url) = url.filter(|u| parse_github_remote(u).is_some()) else {
                return Answer::Original;
            };
            // `setup` passes no `signal` to its clone.
            let cloned = clone_into(&url, &parent, &call.path, &Gone::default()).await;
            let (resolved, target) = match cloned {
                Ok(made) => made,
                Err(Refused::Original) => return Answer::Original,
                Err(Refused::Answer(answer)) => return answer,
            };
            let now = super::agent_configs::now_ms();
            let (id, row) = (project_id.clone(), resolved.clone());
            let written = write_db(&ctx, move |tx| {
                upsert_project(tx, &id, &row, name.as_deref(), now)
            })
            .await;
            let Some(existed) = written else {
                roll_back(&target);
                return Answer::Original;
            };
            let message = project_message(&project_id, existed);
            announce(&bridge, &[message], &format!("project {project_id}")).await;
            repo_path_answer(&resolved.repo_path)
        }
        SetupMode::Import {
            path,
            allow_relocate,
        } => {
            // A relative path is read against host-service's working folder.
            if !crate::node_path::is_absolute(&path) {
                return Answer::Original;
            }
            // An empty `repoCloneUrl` is falsy: the folder is adopted.
            let resolved = match url.filter(|u| !u.is_empty()) {
                Some(url) => match parse_github_remote(&url) {
                    Some(p) => matching_slug(&path, &format!("{}/{}", p.owner, p.name)).await,
                    None => return Answer::Original,
                },
                None => adopt(&path).await,
            };
            let Ok(resolved) = resolved else {
                return Answer::Original;
            };
            let repo_path = resolved.repo_path.clone();
            let imported =
                import_rows(&ctx, project_id.clone(), resolved, name, allow_relocate).await;
            match imported {
                None | Some(Imported::Refused) => Answer::Original,
                Some(Imported::Unchanged(at)) => repo_path_answer(&at),
                Some(Imported::Written { existed, moved }) => {
                    let mut messages = vec![project_message(&project_id, existed)];
                    messages.extend(moved.into_iter().map(|workspace_id| Message::Workspace {
                        workspace_id,
                        change: WorkspaceChange::Updated,
                    }));
                    announce(&bridge, &messages, &format!("project {project_id}")).await;
                    repo_path_answer(&repo_path)
                }
            }
        }
    }
}

/// `project.restore` (`restoreProject`): a deleted project back, with the workspaces deleted
/// with it whose folder is still there (a local one always), each announced as created;
/// `{ restoredWorkspaceCount }`. A project that is not deleted answers 0. One this host does
/// not have, one whose folder another live project has, or a folder `stat` cannot read goes
/// to the original, which refuses it before it writes.
pub async fn restore(ctx: Ctx, call: Call) -> Answer {
    if ctx.sandbox {
        return Answer::Original;
    }
    let Some(bridge) = ctx.bridge.clone() else {
        return Answer::Original;
    };
    let Some(project_id) = super::project::uuid_input(&call, "projectId") else {
        return Answer::Original;
    };
    let id = project_id.clone();
    let found = read_db(&ctx, move |conn| {
        let project: Option<(String, Option<i64>)> = conn
            .query_row(
                "select \"repo_path\", \"deleted_at\" from \"projects\" where \"projects\".\"id\" = ?1 limit 1",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((repo_path, Some(deleted_at))) = project else {
            return Ok(project.map(|_| None));
        };
        // `workspacesDeletedWith`, in the order the original reads them.
        let mut select = conn.prepare(
            "select \"id\", \"type\", \"worktree_path\" from \"workspaces\" where (\"workspaces\".\"project_id\" = ?1 and \"workspaces\".\"archived_at\" = ?2)",
        )?;
        let rows: Vec<(String, String, String)> = select
            .query_map(params![id, deleted_at], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Some(Some((repo_path, rows))))
    })
    .await;
    let (repo_path, rows) = match found {
        None | Some(None) => return Answer::Original,
        Some(Some(None)) => {
            return Answer::Value(Output::json(json!({ "restoredWorkspaceCount": 0 })));
        }
        Some(Some(Some(found))) => found,
    };
    let mut restorable = Vec::new();
    for (workspace, kind, worktree) in rows {
        let keep = kind == "local"
            || match crate::js::is_missing_path(std::path::Path::new(&worktree)) {
                Some(missing) => !missing,
                None => return Answer::Original,
            };
        if keep {
            restorable.push(workspace);
        }
    }
    let now = super::agent_configs::now_ms();
    let (id, ids) = (project_id.clone(), restorable.clone());
    let restored = write_db(&ctx, move |tx| {
        let taken: Option<String> = tx
            .query_row(
                "select \"id\" from \"projects\" where (\"projects\".\"repo_path\" = ?1 and \"projects\".\"deleted_at\" is null) limit 1",
                [&repo_path],
                |r| r.get(0),
            )
            .optional()?;
        if taken.is_some() {
            return Ok(false);
        }
        tx.execute(
            "update \"projects\" set \"deleted_at\" = null, \"deleted_by_user_id\" = null, \"updated_at\" = ?1 where \"projects\".\"id\" = ?2",
            params![now, id],
        )?;
        for workspace in &ids {
            tx.execute(
                "update \"workspaces\" set \"archived_at\" = null, \"archive_reason\" = null, \"updated_at\" = ?1 where (\"workspaces\".\"id\" = ?2 and \"workspaces\".\"archived_at\" is not null)",
                params![now, workspace],
            )?;
        }
        Ok(true)
    })
    .await;
    if restored != Some(true) {
        return Answer::Original;
    }
    let mut messages = vec![project_message(&project_id, false)];
    messages.extend(restorable.iter().map(|workspace_id| Message::Workspace {
        workspace_id: workspace_id.clone(),
        change: WorkspaceChange::Created,
    }));
    announce(&bridge, &messages, &format!("project {project_id}")).await;
    Answer::Value(Output::json(
        json!({ "restoredWorkspaceCount": restorable.len() }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clone_folders_are_named_as_derive_clone_directory_name_names_them() {
        let name = |url: &str| clone_dir_name(url);
        assert_eq!(name("https://host/a/b.git").as_deref(), Some("b"));
        assert_eq!(name("  /srv/repos/plain.GIT/  ").as_deref(), Some("plain"));
        assert_eq!(name("git@host:team/app?x=1#y").as_deref(), Some("app"));
        assert_eq!(name("host:app.git.git").as_deref(), Some("app.git"));
        assert_eq!(name(r"C:\work\tool\").as_deref(), Some("tool"));
        assert_eq!(name("/srv/repos/.."), None);
        assert_eq!(name("."), None);
        assert_eq!(name("///"), None);
        assert_eq!(name("a\nb"), None);
    }

    #[test]
    fn only_a_relative_path_is_a_relative_source() {
        assert!(relative_source("repos/app.git"));
        assert!(relative_source("~/app"));
        assert!(relative_source("a/b:c"));
        assert!(relative_source("foo/bar://x"));
        assert!(!relative_source("git+ssh://host/app"));
        assert!(!relative_source("/srv/app.git"));
        assert!(!relative_source("file:///srv/app.git"));
        assert!(!relative_source("git@github.com:acme/app.git"));
        assert!(!relative_source("host:app"));
    }

    #[test]
    fn setup_input_is_read_as_its_schema_reads_it() {
        let read = |v: Value| setup_input(v.as_object().unwrap_or(&Map::new())).is_some();
        let id = "11111111-1111-4111-8111-111111111111";
        assert!(read(
            json!({ "projectId": id, "mode": { "kind": "clone", "parentDir": "/p" } })
        ));
        assert!(read(
            json!({ "projectId": id, "origin": { "repoCloneUrl": null }, "mode": { "kind": "import", "repoPath": "/p" } })
        ));
        assert!(read(
            json!({ "projectId": id, "origin": {}, "mode": { "kind": "import", "repoPath": "/p", "allowRelocate": true } })
        ));
        assert!(!read(
            json!({ "projectId": id, "origin": null, "mode": { "kind": "clone", "parentDir": "/p" } })
        ));
        assert!(!read(
            json!({ "projectId": id, "origin": { "name": "" }, "mode": { "kind": "clone", "parentDir": "/p" } })
        ));
        assert!(!read(
            json!({ "projectId": "x", "mode": { "kind": "clone", "parentDir": "/p" } })
        ));
        assert!(!read(
            json!({ "projectId": id, "mode": { "kind": "import", "repoPath": "/p", "allowRelocate": 1 } })
        ));
    }

    #[test]
    fn a_failed_first_commit_is_worded_as_the_original_words_it() {
        let text = |answer: Answer| match answer {
            Answer::Error(shape, _) => (
                shape["data"]["code"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                shape["message"].as_str().unwrap_or_default().to_owned(),
            ),
            _ => Default::default(),
        };
        let (code, message) = text(initial_commit_failure(
            "fatal: empty ident name not allowed\n",
            "project.create",
        ));
        assert_eq!(code, "PRECONDITION_FAILED");
        assert!(message.starts_with("Git user is not configured."));
        let (code, message) = text(initial_commit_failure("boom\n", "project.create"));
        assert_eq!(code, "INTERNAL_SERVER_ERROR");
        assert_eq!(message, "Failed to create initial commit: boom\n");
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

    /// A bare repository with one commit at `<dir>/<name>.git`, whose GitHub-like URL a clone
    /// may use through `insteadOf`.
    fn bare(dir: &str, name: &str) -> anyhow::Result<String> {
        let seed = format!("{dir}/seed-{name}");
        std::fs::create_dir_all(&seed)?;
        git(&seed, &["init", "-q", "-b", "main"])?;
        std::fs::write(format!("{seed}/a.txt"), "a")?;
        git(&seed, &["add", "."])?;
        git(
            &seed,
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@t",
                "commit",
                "-qm",
                "a",
            ],
        )?;
        let bare = format!("{dir}/{name}.git");
        git(dir, &["clone", "-q", "--bare", &seed, &bare])?;
        Ok(bare)
    }

    #[tokio::test]
    async fn a_local_repository_is_cloned_and_a_missing_one_answered() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?.display().to_string();
        let source = bare(&root, "plain")?;
        let parent = format!("{root}/new/deep");
        let gone = Gone::default();
        let (resolved, target) = clone_into(&source, &parent, "project.create", &gone)
            .await
            .map_err(|_| anyhow::anyhow!("refused"))?;
        assert_eq!(target, format!("{parent}/plain"));
        assert_eq!(resolved.repo_path, target);
        assert_eq!(resolved.remote_name, None);
        assert_eq!(git(&target, &["log", "--format=%s"])?, "a");
        // The folder is there now: the original's to refuse.
        assert!(matches!(
            clone_into(&source, &parent, "project.create", &gone).await,
            Err(Refused::Original)
        ));
        // A source that is not there: answered, and nothing left behind.
        let missing = format!("{root}/missing.git");
        match clone_into(&missing, &parent, "project.create", &gone).await {
            Err(Refused::Answer(Answer::Error(shape, _))) => {
                assert_eq!(shape["data"]["code"], "BAD_REQUEST");
                let message = shape["message"].as_str().unwrap_or_default();
                assert!(
                    message.starts_with("Failed to clone repository: "),
                    "{message}"
                );
            }
            _ => anyhow::bail!("a missing source was not answered"),
        }
        assert!(!std::path::Path::new(&format!("{parent}/missing")).exists());
        assert!(matches!(
            clone_into("repos/x.git", &parent, "project.create", &gone).await,
            Err(Refused::Original)
        ));
        Ok(())
    }

    #[tokio::test]
    async fn a_clone_the_client_left_is_stopped_and_removed() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?.display().to_string();
        let source = bare(&root, "left")?;
        let (answers, stream) = tokio::sync::watch::channel(());
        let gone = Gone::watching(stream);
        assert!(!gone.is_gone());
        drop(answers);
        assert!(gone.is_gone());
        match clone_into(&source, &root, "project.create", &gone).await {
            Err(Refused::Answer(Answer::Error(shape, _))) => {
                assert_eq!(shape["data"]["code"], "BAD_REQUEST");
            }
            _ => anyhow::bail!("a clone with no client was not stopped"),
        }
        assert!(!std::path::Path::new(&format!("{root}/left")).exists());
        Ok(())
    }

    #[tokio::test]
    async fn a_template_becomes_a_new_repository_with_one_commit() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?.display().to_string();
        let source = bare(&root, "template")?;
        let made = template_into(&format!("file://{source}"), &root, "From-Template", "p").await;
        let target = made.map_err(|_| anyhow::anyhow!("refused"))?;
        assert_eq!(target, format!("{root}/From-Template"));
        assert_eq!(git(&target, &["log", "--format=%s"])?, "Initial commit");
        assert_eq!(git(&target, &["branch", "--show-current"])?, "main");
        assert_eq!(git(&target, &["remote"])?, "");
        assert_eq!(git(&target, &["ls-files"])?, "a.txt");
        Ok(())
    }

    #[tokio::test]
    async fn a_matching_remote_is_found_ignoring_case() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?.display().to_string();
        git(&root, &["init", "-q", "-b", "main"])?;
        git(
            &root,
            &["remote", "add", "upstream", "git@github.com:Acme/Other.git"],
        )?;
        git(
            &root,
            &["remote", "add", "fork", "https://github.com/ACME/demo"],
        )?;
        git(
            &root,
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "a",
            ],
        )?;
        let found = matching_slug(&root, "acme/Demo")
            .await
            .map_err(|()| anyhow::anyhow!("no match"))?;
        assert_eq!(found.remote_name.as_deref(), Some("fork"));
        assert!(matching_slug(&root, "acme/missing").await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn setup_moves_a_project_and_its_local_workspaces() -> anyhow::Result<()> {
        use super::super::project_create::tests::{call, host, sent, value};
        let (db_dir, ctx, seen) = host().await?;
        let folder = tempfile::tempdir()?;
        let root = folder.path().canonicalize()?.display().to_string();
        let (from, to) = (format!("{root}/from"), format!("{root}/to"));
        for repo in [&from, &to] {
            std::fs::create_dir(repo)?;
            git(repo, &["init", "-q", "-b", "main"])?;
            git(
                repo,
                &[
                    "-c",
                    "user.name=T",
                    "-c",
                    "user.email=t@t",
                    "commit",
                    "-q",
                    "--allow-empty",
                    "-m",
                    "a",
                ],
            )?;
        }
        let project = "22222222-2222-4222-8222-222222222222";
        let conn = rusqlite::Connection::open(ctx.db_path.clone().unwrap_or_default())?;
        conn.execute(
            "insert into projects (id, repo_path, name, created_at) values (?1, ?2, 'kept', 1)",
            params![project, from],
        )?;
        conn.execute_batch(&format!(
            "insert into workspaces (id, project_id, worktree_path, type, created_at, archived_at) values
               ('later', '{project}', '{from}', 'local', 3, null),
               ('there', '{project}', '{to}', 'local', 2, null),
               ('earlier', '{project}', '{from}', 'local', 1, null),
               ('archived', '{project}', '{from}', 'local', 1, 5),
               ('worktree', '{project}', '{from}/w', 'worktree', 1, null);"
        ))?;
        let import = |relocate: bool| json!({ "projectId": project, "mode": { "kind": "import", "repoPath": to, "allowRelocate": relocate } });
        // Without `allowRelocate` the move is the original's to refuse.
        assert!(matches!(
            setup(ctx.clone(), call("project.setup", import(false))).await,
            Answer::Original
        ));
        let answer = value(setup(ctx.clone(), call("project.setup", import(true))).await);
        assert_eq!(answer, Some(json!({ "repoPath": to })));
        let (path, name): (String, String) = conn.query_row(
            "select repo_path, name from projects where id = ?1",
            [project],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        assert_eq!((path.as_str(), name.as_str()), (to.as_str(), "kept"));
        let at = |id: &str| -> rusqlite::Result<String> {
            conn.query_row(
                "select worktree_path from workspaces where id = ?1",
                [id],
                |r| r.get(0),
            )
        };
        assert_eq!(at("earlier")?, to);
        assert_eq!(at("later")?, to);
        assert_eq!(at("archived")?, from);
        assert_eq!(at("worktree")?, format!("{from}/w"));
        assert_eq!(
            sent(&seen),
            [json!([
                { "kind": "project", "projectId": project, "change": "updated" },
                { "kind": "workspace", "workspaceId": "earlier", "change": "updated" },
                { "kind": "workspace", "workspaceId": "later", "change": "updated" },
            ])]
        );
        // There already: answered with nothing written.
        let again = value(setup(ctx.clone(), call("project.setup", import(false))).await);
        assert_eq!(again, Some(json!({ "repoPath": to })));
        assert_eq!(sent(&seen).len(), 1);
        // A clone set up already answers its folder; another parent would move it.
        let clone = |parent: &str| json!({ "projectId": project, "mode": { "kind": "clone", "parentDir": parent } });
        let same = value(
            setup(
                ctx.clone(),
                call("project.setup", clone(&format!("{root}/"))),
            )
            .await,
        );
        assert_eq!(same, Some(json!({ "repoPath": to })));
        assert!(matches!(
            setup(ctx.clone(), call("project.setup", clone("/elsewhere"))).await,
            Answer::Original
        ));
        // Another project's folder, a project this host does not have, a deleted one.
        let other = "33333333-3333-4333-8333-333333333333";
        let taken = json!({ "projectId": other, "origin": { "name": "o" }, "mode": { "kind": "import", "repoPath": to } });
        assert!(matches!(
            setup(ctx.clone(), call("project.setup", taken)).await,
            Answer::Original
        ));
        let unknown = json!({ "projectId": other, "mode": { "kind": "import", "repoPath": from } });
        assert!(matches!(
            setup(ctx.clone(), call("project.setup", unknown)).await,
            Answer::Original
        ));
        let fresh = json!({ "projectId": other, "origin": { "name": "new one" }, "mode": { "kind": "import", "repoPath": from } });
        let made = value(setup(ctx.clone(), call("project.setup", fresh)).await);
        assert_eq!(made, Some(json!({ "repoPath": from })));
        assert_eq!(
            sent(&seen).last(),
            Some(&json!([{ "kind": "project", "projectId": other, "change": "created" }]))
        );
        conn.execute(
            "update projects set deleted_at = 5 where id = ?1",
            [project],
        )?;
        assert!(matches!(
            setup(ctx.clone(), call("project.setup", import(true))).await,
            Answer::Original
        ));
        drop(db_dir);
        Ok(())
    }

    #[tokio::test]
    async fn a_restored_project_brings_back_what_was_deleted_with_it() -> anyhow::Result<()> {
        use super::super::project_create::tests::{call, host, sent, value};
        let (db_dir, ctx, seen) = host().await?;
        let folder = tempfile::tempdir()?;
        let root = folder.path().canonicalize()?.display().to_string();
        std::fs::create_dir(format!("{root}/wt"))?;
        let project = "44444444-4444-4444-8444-444444444444";
        let conn = rusqlite::Connection::open(ctx.db_path.clone().unwrap_or_default())?;
        conn.execute(
            "insert into projects (id, repo_path, name, created_at, deleted_at, deleted_by_user_id) values (?1, ?2, 'p', 1, 50, 'u')",
            params![project, root],
        )?;
        conn.execute_batch(&format!(
            "insert into workspaces (id, project_id, worktree_path, type, created_at, archived_at, archive_reason) values
               ('local', '{project}', '{root}', 'local', 1, 50, 'deleted'),
               ('there', '{project}', '{root}/wt', 'worktree', 2, 50, 'deleted'),
               ('gone', '{project}', '{root}/gone', 'worktree', 3, 50, 'deleted'),
               ('earlier', '{project}', '{root}/wt', 'worktree', 4, 40, 'merged');"
        ))?;
        let input = json!({ "projectId": project });
        // Another live project has the folder now: the original refuses.
        conn.execute(
            "insert into projects (id, repo_path, name, created_at) values ('other', ?1, 'o', 1)",
            [&root],
        )?;
        assert!(matches!(
            restore(ctx.clone(), call("project.restore", input.clone())).await,
            Answer::Original
        ));
        conn.execute("delete from projects where id = 'other'", [])?;
        let answer = value(restore(ctx.clone(), call("project.restore", input.clone())).await);
        assert_eq!(answer, Some(json!({ "restoredWorkspaceCount": 2 })));
        let deleted: (Option<i64>, Option<String>) = conn.query_row(
            "select deleted_at, deleted_by_user_id from projects where id = ?1",
            [project],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        assert_eq!(deleted, (None, None));
        let archived = |id: &str| -> rusqlite::Result<Option<i64>> {
            conn.query_row(
                "select archived_at from workspaces where id = ?1",
                [id],
                |r| r.get(0),
            )
        };
        assert_eq!(archived("local")?, None);
        assert_eq!(archived("there")?, None);
        assert_eq!(archived("gone")?, Some(50));
        assert_eq!(archived("earlier")?, Some(40));
        assert_eq!(
            sent(&seen),
            [json!([
                { "kind": "project", "projectId": project, "change": "created" },
                { "kind": "workspace", "workspaceId": "local", "change": "created" },
                { "kind": "workspace", "workspaceId": "there", "change": "created" },
            ])]
        );
        // Not deleted: nothing to restore. Unknown: the original's NOT_FOUND.
        let again = value(restore(ctx.clone(), call("project.restore", input)).await);
        assert_eq!(again, Some(json!({ "restoredWorkspaceCount": 0 })));
        let unknown = json!({ "projectId": "55555555-5555-4555-8555-555555555555" });
        assert!(matches!(
            restore(ctx.clone(), call("project.restore", unknown)).await,
            Answer::Original
        ));
        drop(db_dir);
        Ok(())
    }
}
