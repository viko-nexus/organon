//! `workspaces.create` and `workspaces.createLocal` (trpc/router/workspaces/workspaces.ts) and
//! their `Enqueued` variants, behind `ORGANON_NEXT_WORKSPACE_CREATE=1`: a new branch or a PR's
//! branch in its own worktree, or a local workspace on the project's checkout, with the side
//! effects in the original's order. The row and the git work are this host's; the
//! `workspace:changed` event, the naming job, the first agents and the settle of an enqueued
//! create are the original's, asked for over the bridge (6-4e-4c).
//!
//! Stay the original's, handed back before the worktree or the row is written: a `taskId`
//! (the cloud), a fork's PR, an adopted `worktreePath`, a branch git already has in a worktree,
//! input zod refuses, a project that is not set up, settings the original would first write,
//! and anything this host cannot reproduce, such as a setup config it reads another way. Only
//! the prune and the base ref fetch may have run then; the original runs both again.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, Mutex, Weak};

use rusqlite::{OptionalExtension, params};
use serde_json::{Map, Value, json};

use super::super::config::{initial_command, is_uuid};
use super::super::terminals::{error, internal, layer};
use super::super::workspace::find_workspace;
use super::super::workspace_cleanup::ops::{
    ProjectRoot, host_worktree_base_dir, is_inside_project_worktrees_root,
    seed_host_worktree_base_dir,
};
use super::super::workspace_creation::normalize;
use super::super::workspace_update::{tags_input, to_cloud_shape};
use super::super::{Answer, Caller, Ctx, read_db, write_db};
use super::pr;
use super::worktree::{self, AddFailure, Plan, PlanError, Ref};
use super::{
    PrefixSetting, deduplicate_branch_name, derive_pr_local_branch_name,
    generate_friendly_branch_name, get_project_worktrees_folder, prefix_source,
    project_branch_prefix, prompt_branch_slug, safe_resolve_worktree_path,
    sanitize_branch_candidate,
};
use crate::bridge::{Bridge, Message, WorkspaceChange};
use crate::git_env::Env;
use crate::js;
use crate::terminal::CreateOptions;
use crate::terminal_agents::launch::{self, LaunchInput, Places, Refused};
use crate::terminal_layer::TerminalLayer;
use crate::trpc::{Call, Output};

/// `NEW_WORKSPACE_NAME`.
const NEW_WORKSPACE_NAME: &str = "New workspace";
/// `DEFAULT_LOCAL_WORKSPACE_NAME`.
const DEFAULT_LOCAL_NAME: &str = "local";
/// The bridge's `id` schema: what a `startNaming` field may hold.
const BRIDGE_ID_MAX: usize = 200;
/// `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE: u64 = 9_007_199_254_740_991;

/// One of `agents`, as `agentLaunchSchema` reads it.
struct Launch {
    /// The fields zod keeps, sent on to the original as they came.
    raw: Value,
    agent: String,
    prompt: String,
    attachments: Vec<String>,
    model: Option<String>,
    effort: Option<String>,
    mode: Option<String>,
    chat: bool,
    /// Not in `agentLaunchSchema`, so zod drops it; checked only behind the live launch flag.
    fast: Option<Value>,
}

/// `createInputSchema`, for the cases this host runs.
struct Input {
    project_id: String,
    local: bool,
    name: Option<String>,
    branch: Option<String>,
    skip_branch_prefix: bool,
    /// The PR to check out (`pr`), never with `branch`.
    pr: Option<u64>,
    base_branch: Option<String>,
    agents: Vec<Launch>,
    wait_for_setup: bool,
    command: Option<String>,
    naming_prompt: Option<String>,
    naming_agent: Option<String>,
    id: Option<String>,
    run_setup: bool,
    tags: Option<Vec<String>>,
}

/// `z.string().min(1).optional()`.
fn text(input: &Map<String, Value>, key: &str) -> Result<Option<String>, ()> {
    match input.get(key) {
        None => Ok(None),
        Some(Value::String(s)) if !s.is_empty() => Ok(Some(s.clone())),
        Some(_) => Err(()),
    }
}

/// `z.string().optional()`.
fn any_text(input: &Map<String, Value>, key: &str) -> Result<Option<String>, ()> {
    match input.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(()),
    }
}

/// `z.boolean().optional()`.
fn flag(input: &Map<String, Value>, key: &str) -> Result<Option<bool>, ()> {
    match input.get(key) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(()),
    }
}

fn read_launch(value: &Value) -> Result<Launch, ()> {
    let input = value.as_object().ok_or(())?;
    let agent = text(input, "agent")?.ok_or(())?;
    let prompt = match input.get("prompt") {
        Some(Value::String(s)) => s.clone(),
        _ => return Err(()),
    };
    let attachments = match input.get("attachmentIds") {
        None => None,
        Some(Value::Array(ids)) => Some(
            ids.iter()
                .map(|id| id.as_str().filter(|id| is_uuid(id)).map(str::to_owned))
                .collect::<Option<Vec<_>>>()
                .ok_or(())?,
        ),
        Some(_) => return Err(()),
    };
    let surface = match input.get("surface") {
        None => None,
        Some(Value::String(s)) if s == "terminal" || s == "chat" => Some(s.clone()),
        Some(_) => return Err(()),
    };
    let (model, effort, mode) = (
        any_text(input, "model")?,
        any_text(input, "effort")?,
        any_text(input, "mode")?,
    );
    // The refine: a prompt or attachments.
    if prompt.is_empty() && attachments.as_ref().is_none_or(Vec::is_empty) {
        return Err(());
    }
    let mut raw = Map::new();
    raw.insert("agent".into(), json!(agent));
    raw.insert("prompt".into(), json!(prompt));
    for (key, value) in [
        ("attachmentIds", attachments.as_ref().map(|a| json!(a))),
        ("model", model.as_ref().map(|m| json!(m))),
        ("effort", effort.as_ref().map(|e| json!(e))),
        ("mode", mode.as_ref().map(|m| json!(m))),
        ("surface", surface.as_ref().map(|s| json!(s))),
    ] {
        if let Some(value) = value {
            raw.insert(key.into(), value);
        }
    }
    let fast = input.get("fast").cloned();
    // Only this host's chat create reads `fast`; the original's schema drops it.
    if let Some(fast) = fast.as_ref().filter(|_| surface.as_deref() == Some("chat")) {
        raw.insert("fast".into(), fast.clone());
    }
    Ok(Launch {
        raw: Value::Object(raw),
        agent,
        prompt,
        attachments: attachments.unwrap_or_default(),
        model,
        effort,
        mode,
        chat: surface.as_deref() == Some("chat"),
        fast,
    })
}

/// The input, or `Err` for the original: zod refuses it, or it asks for a path this host does
/// not run. `createLocal` is `create` with `checkout: "local"`, validated again.
fn read_input(input: &Map<String, Value>, create_local: bool) -> Result<Input, ()> {
    if ["taskId", "worktreePath"]
        .iter()
        .any(|key| input.contains_key(*key))
    {
        return Err(());
    }
    let project_id = match input.get("projectId") {
        Some(Value::String(id)) => id.clone(),
        _ => return Err(()),
    };
    let local = match input.get("checkout") {
        None => false,
        Some(Value::String(c)) if c == "worktree" => false,
        Some(Value::String(c)) if c == "local" => true,
        Some(_) => return Err(()),
    } || create_local;
    let agents = match input.get("agents") {
        None => Vec::new(),
        Some(Value::Array(list)) => list.iter().map(read_launch).collect::<Result<_, _>>()?,
        Some(_) => return Err(()),
    };
    let id = text(input, "id")?;
    if id.as_deref().is_some_and(|id| !is_uuid(id)) {
        return Err(());
    }
    let tags = match input.get("tags") {
        None => None,
        Some(tags) => Some(tags_input(tags).ok_or(())?),
    };
    // `z.number().int().positive()`, which refuses past the safe integers.
    let pr = match input.get("pr") {
        None => None,
        Some(n) => Some(
            n.as_u64()
                .filter(|n| (1..=MAX_SAFE).contains(n))
                .ok_or(())?,
        ),
    };
    let read = Input {
        project_id,
        local,
        name: text(input, "name")?,
        branch: text(input, "branch")?,
        skip_branch_prefix: flag(input, "skipBranchPrefix")?.unwrap_or(false),
        pr,
        base_branch: text(input, "baseBranch")?,
        agents,
        wait_for_setup: flag(input, "waitForSetupBeforeAgents")?.unwrap_or(false),
        command: text(input, "command")?,
        naming_prompt: text(input, "namingPrompt")?,
        naming_agent: text(input, "namingAgent")?,
        id,
        run_setup: flag(input, "runSetup")?.unwrap_or(true),
        tags,
    };
    // A local workspace uses the project's checkout.
    if read.local && (read.branch.is_some() || read.base_branch.is_some() || read.pr.is_some()) {
        return Err(());
    }
    if read.branch.is_some() && read.pr.is_some() {
        return Err(());
    }
    Ok(read)
}

/// `acquireWorkspaceCreateLock`: one create at a time per key.
async fn lock(key: String) -> tokio::sync::OwnedMutexGuard<()> {
    static LOCKS: LazyLock<Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>> =
        LazyLock::new(Mutex::default);
    let mutex = {
        let mut locks = LOCKS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        locks.retain(|_, held| held.strong_count() > 0);
        match locks.get(&key).and_then(Weak::upgrade) {
            Some(mutex) => mutex,
            None => {
                let mutex = Arc::new(tokio::sync::Mutex::new(()));
                locks.insert(key, Arc::downgrade(&mutex));
                mutex
            }
        }
    };
    mutex.lock_owned().await
}

/// The project columns the create reads (`requireLocalProject`).
struct Project {
    id: String,
    name: String,
    repo: String,
    worktree_base_dir: Option<String>,
    prefix_mode: Option<String>,
    prefix_custom: Option<String>,
    sparse: Option<String>,
    remote_name: Option<String>,
}

fn read_project(conn: &rusqlite::Connection, id: &str) -> rusqlite::Result<Option<Project>> {
    conn.query_row(
        "select id, name, repo_path, worktree_base_dir, branch_prefix_mode, branch_prefix_custom,
                sparse_checkout_paths, remote_name
         from projects where id = ?1 and deleted_at is null limit 1",
        [id],
        |r| {
            Ok(Project {
                id: r.get(0)?,
                name: r.get(1)?,
                repo: r.get(2)?,
                worktree_base_dir: r.get(3)?,
                prefix_mode: r.get(4)?,
                prefix_custom: r.get(5)?,
                sparse: r.get(6)?,
                remote_name: r.get(7)?,
            })
        },
    )
    .optional()
}

fn is_dir(path: &str) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_dir())
}

/// `getGitAuthorName`: the project's `user.name`, trimmed; `None` when blank or unreadable.
async fn author_name(env: &Env, repo: &str) -> Option<String> {
    let args = [
        "config",
        "--null",
        "--show-origin",
        "--get-all",
        "user.name",
    ];
    let out = super::super::git_write::run(env, repo, &args).await.ok()?;
    let name = super::super::settings::last_config_value(&out, "user.name")?;
    Some(js::trim(name).to_owned()).filter(|n| !n.is_empty())
}

/// `getGitHubUsername`: the login `gh` is signed in with.
async fn github_login(env: &Env) -> Option<String> {
    match super::super::issues::gh(&["api", "user", "--jq", ".login"], env).await {
        super::super::issues::Gh::Exited(out) if out.status.success() => {
            let login = String::from_utf8_lossy(&out.stdout);
            Some(js::trim(&login).to_owned()).filter(|l| !l.is_empty())
        }
        _ => None,
    }
}

/// What `resolveProjectBranchPrefix` reads before any git: the setting, and `gh`'s environment
/// when the mode asks for the login.
struct PrefixSource {
    mode: Option<String>,
    custom: Option<String>,
    gh_env: Option<Env>,
}

impl PrefixSource {
    async fn prefix(&self, env: &Env, repo: &str, existing: &[String]) -> Option<String> {
        let setting = PrefixSetting {
            mode: self.mode.as_deref(),
            custom: self.custom.as_deref(),
        };
        let (author, github) = match self.mode.as_deref() {
            Some("author") => (author_name(env, repo).await, None),
            Some("github") => {
                let login = async {
                    match &self.gh_env {
                        Some(env) => github_login(env).await,
                        None => None,
                    }
                };
                let (login, author) = tokio::join!(login, author_name(env, repo));
                (author, login)
            }
            _ => (None, None),
        };
        project_branch_prefix(setting, author.as_deref(), github.as_deref(), existing)
    }
}

/// The row as the create answers it: `toCloudShape`, no tags.
fn shape_of(ctx: &Ctx, row: &Map<String, Value>) -> Value {
    to_cloud_shape(ctx, row)
}

fn answer(workspace: Value, terminals: Vec<Value>, agents: Vec<Value>, exists: bool) -> Answer {
    let mut meta = BTreeMap::new();
    meta.insert("workspace.createdAt".to_owned(), json!(["Date"]));
    meta.insert("workspace.updatedAt".to_owned(), json!(["Date"]));
    Answer::Value(Output::Value {
        json: json!({
            "workspace": workspace,
            "terminals": terminals,
            "agents": agents,
            "alreadyExists": exists,
            "txid": null,
        }),
        meta,
    })
}

/// A row to insert, as `insertLocalWorkspace` writes it.
struct NewRow {
    id: String,
    /// `None` for a session workspace.
    project_id: Option<String>,
    worktree: String,
    branch: Option<String>,
    name: String,
    kind: &'static str,
    user: Option<String>,
    tags: Vec<String>,
}

/// The row and its tags in one transaction, read back. `Err` is the database's message.
async fn insert(ctx: &Ctx, row: NewRow) -> Result<Map<String, Value>, String> {
    let failure: Arc<Mutex<Option<String>>> = Arc::default();
    let seen = failure.clone();
    let now = super::super::agent_configs::now_ms();
    let written = write_db(ctx, move |tx| {
        let wrote = (|| {
            tx.execute(
                "insert into workspaces (id, project_id, worktree_path, branch, name, type,
                   task_id, created_by_user_id, created_at, updated_at)
                 values (?1, ?2, ?3, ?4, ?5, ?6, null, ?7, ?8, ?8)",
                params![
                    row.id,
                    row.project_id,
                    row.worktree,
                    row.branch,
                    row.name,
                    row.kind,
                    row.user,
                    now
                ],
            )?;
            // `toStoredTagCreator`: an unknown creator is stored as ''.
            let creator = row.user.clone().unwrap_or_default();
            for tag in &row.tags {
                tx.execute(
                    "insert into workspace_tags (workspace_id, tag, created_by_user_id, created_at)
                     values (?1, ?2, ?3, ?4)",
                    params![row.id, tag, creator, now],
                )?;
            }
            find_workspace(tx, &row.id)
        })();
        if let Err(e) = &wrote
            && let Ok(mut slot) = seen.lock()
        {
            *slot = Some(e.to_string());
        }
        wrote
    })
    .await;
    match written {
        Some(Some(row)) => Ok(row),
        Some(None) => Err("Workspace insert readback failed".into()),
        None => Err(failure
            .lock()
            .ok()
            .and_then(|f| f.clone())
            .unwrap_or_else(|| "the host database is not writable".into())),
    }
}

/// The environment git runs with in `repo`; in tests, without the owner's git config.
pub(in crate::procedures) async fn git_env(ctx: &Ctx, repo: &str) -> Env {
    let mut env = crate::git_env::for_repo(repo).await;
    if cfg!(test) || ctx.test_git_isolated {
        env.insert("GIT_CONFIG_GLOBAL".into(), "/dev/null".into());
        env.insert("GIT_CONFIG_NOSYSTEM".into(), "1".into());
    }
    if ctx.test_git_isolated {
        for key in ["GIT_AUTHOR", "GIT_COMMITTER"] {
            env.insert(format!("{key}_NAME"), "T".into());
            env.insert(format!("{key}_EMAIL"), "t@t".into());
        }
    }
    env
}

/// `dispatchSugarAgents`: one `runAgentInWorkspace` (`agents.run`) per launch, at once. With
/// `ORGANON_NEXT_FIRST_AGENTS=1` (7-13) this host's own `agents.run` starts each launch it
/// answers, and only the rest go to the original. One result per launch, in order.
/// A chat launch goes to this host's own chat create when it runs that agent (7-13b).
async fn launch_agents(
    ctx: &Ctx,
    native: Option<&Arc<crate::native_chat::NativeChat>>,
    bridge: &Bridge,
    workspace_id: &str,
    launches: &[Value],
) -> Vec<Value> {
    let here = if ctx.next_first_agents && super::super::agents::answers("agents.run", ctx) {
        futures_util::future::join_all(
            launches
                .iter()
                .map(|launch| run_here(ctx, native, workspace_id, launch)),
        )
        .await
    } else {
        vec![None; launches.len()]
    };
    let rest: Vec<Value> = launches
        .iter()
        .zip(&here)
        .filter(|(_, ran)| ran.is_none())
        .map(|(launch, _)| launch.clone())
        .collect();
    let there = if ctx.next_host_only {
        rest.iter().map(not_started_here).collect()
    } else {
        launch_in_original(bridge, workspace_id, &rest).await
    };
    in_order(here, there)
}

/// With no original (7-8c-5), a launch this host does not start: surely not started.
fn not_started_here(launch: &Value) -> Value {
    let error = if launch["surface"] == "chat" {
        crate::front_door::NO_CHAT_HERE
    } else {
        "This agent cannot start in this host"
    };
    json!({ "ok": false, "error": error, "notStarted": true })
}

/// The results of the launches started here, with the original's in the places it started.
fn in_order(here: Vec<Option<Value>>, there: Vec<Value>) -> Vec<Value> {
    let mut there = there.into_iter();
    here.into_iter()
        .map(|ran| ran.unwrap_or_else(|| there.next().unwrap_or(Value::Null)))
        .collect()
}

/// `runAgentInWorkspace` here, as `dispatchSugarAgents` reports it: `{ ok: true, ...result }` or
/// `{ ok: false, error }`. `None` when the original is the one to start it (a chat, a session
/// workspace, an agent this host cannot launch).
async fn run_here(
    ctx: &Ctx,
    native: Option<&Arc<crate::native_chat::NativeChat>>,
    workspace_id: &str,
    launch: &Value,
) -> Option<Value> {
    if launch["surface"] == "chat" {
        // `sessions.create` here, with `ORGANON_NEXT_CHAT_DIRECT` (7-3).
        let native = native.filter(|_| ctx.next_chat_direct)?.clone();
        let chat = super::super::sessions::launch_chat(
            ctx.clone(),
            native,
            workspace_id.to_owned(),
            launch.as_object()?.clone(),
        );
        let ran = match tokio::spawn(chat).await {
            Ok(Ok(answer)) => result_of(answer, false),
            Ok(Err(failed)) => result_of(failed.answer, !failed.started),
            Err(_) => unknown(&[Value::Null], "the launch stopped").pop(),
        };
        if ran.is_none() && ctx.next_live_launch_options && launch.get("fast").is_some() {
            eprintln!(
                "[workspaces.create] warn: the original starts a chat launch, so it drops its Fast mode"
            );
        }
        return ran;
    }
    let mut input = launch.as_object()?.clone();
    input.insert("workspaceId".into(), json!(workspace_id));
    let call = crate::trpc::Call {
        path: "agents.run".into(),
        input: Some(json!({ "json": input })),
    };
    answered(super::super::agents::run(ctx.clone(), call)).await
}

/// A launch's answer as the original's `dispatchSugarAgents` gives it; `None` when handed back.
/// The launch runs as its own task, so a panic fails only that launch, not the create.
async fn answered(run: impl Future<Output = Answer> + Send + 'static) -> Option<Value> {
    let Ok(answer) = tokio::spawn(run).await else {
        return unknown(&[Value::Null], "the launch stopped").pop();
    };
    result_of(answer, false)
}

/// `answered` for an answer in hand. `not_started` marks a failure that surely started nothing,
/// which the client may start again; without it a failure may have left an agent running.
fn result_of(answer: Answer, not_started: bool) -> Option<Value> {
    match answer {
        Answer::Original => None,
        Answer::Value(output) => {
            let mut result = output.json_value();
            let fields = result.as_object_mut()?;
            fields.insert("ok".into(), json!(true));
            Some(result)
        }
        Answer::Error(shape, _) if not_started => Some(json!({
            "ok": false, "error": shape["message"], "notStarted": true,
        })),
        Answer::Error(shape, _) => Some(json!({ "ok": false, "error": shape["message"] })),
    }
}

/// The launches sent to the original once more with the same launch id when the answer is lost:
/// the original then answers what it launched and starts nothing new.
async fn launch_in_original(bridge: &Bridge, workspace_id: &str, launches: &[Value]) -> Vec<Value> {
    if launches.is_empty() {
        return Vec::new();
    }
    let Some(launch_id) = js::random_uuid() else {
        return unknown(launches, "no launch id");
    };
    let mut last = String::new();
    // The second try only asks what the first one launched.
    for timeout in [LAUNCH_TIMEOUT, LAUNCH_ASKED_AGAIN] {
        match bridge
            .launch_agents(workspace_id, &launch_id, launches, timeout)
            .await
        {
            Ok(agents) => return agents,
            Err(e) => last = format!("{e:#}"),
        }
    }
    unknown(launches, &last)
}

/// Starting a chat can take a while. When the first runs out, the original may still be starting
/// the agents; the same call sent again waits for that launch and starts nothing new.
const LAUNCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
const LAUNCH_ASKED_AGAIN: std::time::Duration = std::time::Duration::from_secs(10);

/// The agent may be running: the answer was lost, not refused.
fn unknown(launches: &[Value], why: &str) -> Vec<Value> {
    let error = format!("Could not confirm that the agent started: {why}");
    launches
        .iter()
        .map(|_| json!({ "ok": false, "error": error }))
        .collect()
}

/// A setup terminal that fails and says why, as the original's `invalidConfigCommand` does for a
/// config it refuses: the worktree's config is read here only after the add, and this host does
/// not read every config the original does.
pub(in crate::procedures) fn unread_setup_command(worktree: &str) -> String {
    let line = format!(
        "Organon: the setup config of {worktree} could not be read here, so nothing was run."
    );
    eprintln!("[workspaces.create] {line}");
    let quoted = super::super::config::single_quote(&line);
    format!("printf '%s\\n' {quoted} >&2 && false")
}

/// `createTerminal` for the setup and command terminals: its id, or the failure's text.
pub(in crate::procedures) async fn start_terminal(
    layer: &Arc<TerminalLayer>,
    workspace_id: &str,
    command: String,
    cwd: Option<String>,
) -> Result<String, String> {
    let terminal = js::random_uuid().ok_or("no terminal id")?;
    let mut opts = CreateOptions::new(&terminal, workspace_id);
    opts.theme_type = crate::terminal::routes::theme(None);
    opts.initial_command = Some(command);
    opts.cwd = cwd;
    match layer.terminals.create(opts).await {
        Ok(session) => Ok(session.terminal_id.clone()),
        Err(failure) => Err(failure.error),
    }
}

/// `buildTerminalAgentLaunch` for the wait-for-setup chain: `Ok(None)` when it fails, as the
/// original then dispatches the agent in parallel; `Err` when only the original can build it.
async fn chain_command(
    ctx: &Ctx,
    layer: &Arc<TerminalLayer>,
    workspace_id: &str,
    launch: &Launch,
) -> Result<Option<launch::Launch>, ()> {
    let random = js::random_uuid().ok_or(())?;
    let app_home = layer.app_home.clone();
    let home = layer.store.home().to_owned();
    let attachments = super::super::attachments::root(ctx);
    let instructions = if ctx.paths_not_unicode {
        None
    } else {
        ctx.host_manifest_dir().or_else(|| {
            ctx.app_home()
                .map(|home| crate::node_path::join(&[&home, "host", "standalone"]))
        })
    };
    let (workspace, agent, prompt, attachment_ids, model, effort, mode) = (
        workspace_id.to_owned(),
        launch.agent.clone(),
        launch.prompt.clone(),
        launch.attachments.clone(),
        launch.model.clone(),
        launch.effort.clone(),
        launch.mode.clone(),
    );
    let built = read_db(ctx, move |c| {
        Ok(launch::terminal_launch(
            c,
            &LaunchInput {
                workspace_id: &workspace,
                agent: &agent,
                prompt: &prompt,
                attachment_ids: &attachment_ids,
                model: model.as_deref(),
                effort: effort.as_deref(),
                mode: mode.as_deref(),
                resume_session_id: None,
                fork_session_id: None,
            },
            &Places {
                app_home: app_home.as_deref(),
                home: &home,
                attachments: attachments.as_deref(),
                instructions_dir: instructions.as_deref(),
                random_id: &random,
            },
        ))
    })
    .await
    .ok_or(())?;
    match built {
        Ok(launch) => Ok(Some(launch)),
        Err(Refused::Original) => Err(()),
        Err(refused) => {
            eprintln!(
                "[workspaces.create] wait-for-setup chain unavailable, dispatching agent in parallel: {refused:?}"
            );
            Ok(None)
        }
    }
}

/// `nextLocalWorkspaceName`: "local", then "local 2", "local 3", ...
fn next_local_name(conn: &rusqlite::Connection, project_id: &str) -> rusqlite::Result<String> {
    let mut select = conn.prepare(
        "select name from workspaces where project_id = ?1 and type = 'local' and archived_at is null",
    )?;
    let taken = select
        .query_map([project_id], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if !taken.iter().any(|n| n == DEFAULT_LOCAL_NAME) {
        return Ok(DEFAULT_LOCAL_NAME.to_owned());
    }
    let mut n = 2;
    while taken.contains(&format!("{DEFAULT_LOCAL_NAME} {n}")) {
        n += 1;
    }
    Ok(format!("{DEFAULT_LOCAL_NAME} {n}"))
}

/// `findExistingWorkspaceByBranch`: the live worktree row on `branch`, unless it is the
/// project's own checkout.
pub(in crate::procedures) fn workspace_on_branch(
    conn: &rusqlite::Connection,
    project_id: &str,
    branch: &str,
    repo: &str,
) -> rusqlite::Result<Option<Map<String, Value>>> {
    let found: Option<(String, String)> = conn
        .query_row(
            "select id, worktree_path from workspaces where project_id = ?1 and branch = ?2
               and type = 'worktree' and archived_at is null limit 1",
            [project_id, branch],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match found {
        Some((_, path)) if normalize(&path) == normalize(repo) => Ok(None),
        Some((id, _)) => find_workspace(conn, &id),
        None => Ok(None),
    }
}

/// The environment `gh` runs with (`getToolEnvironment`), `None` while the login shell's was
/// never read. Tests get a stand-in, so none of them reaches a real `gh`.
#[cfg(not(test))]
async fn gh_env() -> Option<Env> {
    crate::git_env::shell_env().await
}

#[cfg(test)]
async fn gh_env() -> Option<Env> {
    Some(tests::FAKE_GH.clone())
}

pub(in crate::procedures) async fn publish(bridge: &Bridge, message: Message, what: &str) {
    if let Err(e) = bridge.publish(&[message]).await {
        eprintln!("[workspaces.create] {what} was not sent to the original: {e:#}");
    }
}

/// Where the create landed before its tail: the row, and whether it was there already.
struct Landed {
    row: Map<String, Value>,
    exists: bool,
    /// The branch was made up here, so naming may rename it.
    automatic: bool,
    /// The worktree's folder, for a new worktree.
    worktree: Option<String>,
}

pub(in crate::procedures) async fn create(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    let path = call.path.as_str();
    let Some(Ok(input)) = super::super::input::object(&call)
        .as_ref()
        .map(|i| read_input(i, path == "workspaces.createLocal"))
    else {
        return Answer::Original;
    };
    // `run` checks them again; here only to know whether a hand-back would lose a live pick.
    let here = chat_launches_here(&ctx, caller.native.as_ref());
    let picks = match check_launches(&ctx, here, &input.agents, path).await {
        Ok(picks) => picks,
        Err(answer) => return answer,
    };
    let refuse = (!picks.is_empty()).then(|| handed_back(&picks, &input.agents, path));
    match run(ctx, input, caller, path).await {
        // The original keeps to the catalog and drops Fast mode, and it gets the body unchanged.
        Answer::Original => refuse.unwrap_or(Answer::Original),
        answer => answer,
    }
}

/// The refusal for a create whose live picks were taken but that goes to the original before
/// anything is made.
fn handed_back(picks: &[LivePicks], launches: &[Launch], path: &str) -> Answer {
    let place = Place {
        attached: false,
        mode: false,
        runs_here: false,
    };
    let message = picks.first().and_then(|picks| {
        let launch = launches.get(picks.launch)?;
        refusal(picks, &launch.model, &launch.effort, place)
    });
    error(
        "BAD_REQUEST",
        message.as_deref().unwrap_or("This chat cannot start yet."),
        path,
    )
}

/// The original surely did not take the call: it was not reached, or it answered with an error.
/// A timeout or a lost answer after the send may mean it runs the create.
fn refused(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<reqwest::Error>()
        .is_none_or(reqwest::Error::is_connect)
}

fn taken(target: &str) -> bool {
    std::fs::symlink_metadata(target).is_ok()
}

/// git's own refusal, as the original answers it for an occupied path.
fn path_taken(target: &str, path: &str) -> Answer {
    error(
        "CONFLICT",
        &format!("fatal: '{target}' already exists"),
        path,
    )
}

/// How long the original may take to take an enqueued create back: it checks and answers at once.
const ENQUEUE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// `createEnqueued` and `createLocalEnqueued`: the cheap checks, `{ workspaceId }` at once, then
/// the create in the background, settled with `workspace:create-settled` over the bridge. A
/// create this host hands back after the answer goes to the original's own enqueued call, which
/// runs and settles it; only the prune and the base ref fetch may have run before.
pub(in crate::procedures) async fn create_enqueued(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    let path = call.path.as_str();
    let local = path == "workspaces.createLocalEnqueued";
    let (Some(Ok(input)), Some(bridge)) = (
        super::super::input::object(&call)
            .as_ref()
            .map(|i| read_input(i, local)),
        ctx.bridge.clone(),
    ) else {
        return Answer::Original;
    };
    let Some(workspace_id) = input.id.clone() else {
        return error(
            "BAD_REQUEST",
            "createEnqueued requires a client-minted `id`",
            path,
        );
    };
    let here = chat_launches_here(&ctx, caller.native.as_ref());
    let strips = match check_launches(&ctx, here, &input.agents, path).await {
        Ok(strips) => strips,
        Err(answer) => return answer,
    };
    if local_project(&ctx, &input).await.is_none() {
        if !strips.is_empty() {
            return handed_back(&strips, &input.agents, path);
        }
        return Answer::Original;
    }
    let create = if local {
        "workspaces.createLocal"
    } else {
        "workspaces.create"
    };
    let original = (format!("/trpc/{path}"), call.input.clone());
    let headers: Vec<(&str, String)> = [
        ("x-organon-user-id", caller.user_id.clone()),
        (
            "x-organon-client-machine-id",
            caller.client_machine_id.clone(),
        ),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some((name, value?)))
    .collect();
    let id = workspace_id.clone();
    tokio::spawn(async move {
        let event = match run(ctx, input, caller, create).await {
            Answer::Original => {
                let (route, body) = original;
                let mut body = body.unwrap_or_else(|| json!({}));
                if strip_live_picks(&mut body, &strips) {
                    eprintln!(
                        "[workspaces.createEnqueued] warn: the original runs create {id}, so its chat launches start with no live-only model, effort or Fast mode"
                    );
                }
                let headers: Vec<(&str, &str)> =
                    headers.iter().map(|(n, v)| (*n, v.as_str())).collect();
                match bridge
                    .call_as(&route, &body, ENQUEUE_TIMEOUT, &headers)
                    .await
                {
                    Ok(_) => return,
                    Err(e) if !refused(&e) => {
                        eprintln!(
                            "[workspaces.create] the original may run the enqueued create {id}, so it settles it: {e:#}"
                        );
                        return;
                    }
                    Err(e) => failed_settle(&id, &format!("{e:#}")),
                }
            }
            Answer::Value(Output::Value { json, .. }) => settled(&id, &json),
            Answer::Value(Output::Undefined) => failed_settle(&id, "The create gave no answer"),
            Answer::Error(shape, _) => {
                let message = shape["message"].as_str().unwrap_or("The create failed");
                eprintln!(
                    "[workspaces.createEnqueued] create failed for workspace {id}: {message}"
                );
                failed_settle(&id, message)
            }
        };
        let message = Message::CreateSettled { event };
        publish(&bridge, message, "workspace:create-settled").await;
    });
    Answer::Value(Output::Value {
        json: json!({ "workspaceId": workspace_id }),
        meta: BTreeMap::new(),
    })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// `broadcastWorkspaceCreateSettled` after `create` answered.
fn settled(id: &str, answer: &Value) -> Value {
    let workspace = &answer["workspace"];
    json!({
        "workspaceId": id,
        "ok": true,
        "canonicalWorkspaceId": workspace["id"],
        "projectId": workspace["projectId"],
        "terminals": answer["terminals"],
        "agents": answer["agents"],
        "alreadyExists": answer["alreadyExists"],
        "occurredAt": now_ms(),
    })
}

/// `broadcastWorkspaceCreateSettled` after `create` threw.
fn failed_settle(id: &str, error: &str) -> Value {
    json!({
        "workspaceId": id,
        "ok": false,
        "canonicalWorkspaceId": null,
        "projectId": null,
        "terminals": [],
        "agents": [],
        "alreadyExists": false,
        "error": error,
        "occurredAt": now_ms(),
    })
}

/// The chat launches a live pick changed: which of the launch's model, effort and Fast mode only
/// this host's chat create takes.
#[derive(Clone, Debug, Default, PartialEq)]
struct LivePicks {
    launch: usize,
    model: bool,
    effort: bool,
    fast: bool,
}

/// The chat create a create's first chat launches start on (7-13b), or `None` when every launch
/// goes to the original.
fn chat_launches_here(
    ctx: &Ctx,
    native: Option<&Arc<crate::native_chat::NativeChat>>,
) -> Option<Arc<crate::native_chat::NativeChat>> {
    let on = ctx.next_first_agents
        && ctx.next_chat_direct
        && super::super::agents::answers("agents.run", ctx);
    native.filter(|_| on).cloned()
}

/// `validateAgentLaunchOptions` for each launch. Behind the live launch flag, a chat launch
/// may also take what its agent last reported live (`live_picks`), but only one that starts on
/// `here`: the original keeps to the catalog and drops Fast mode, so a launch it would take is
/// refused here, before anything is made. Answers the launches a live pick changed.
async fn check_launches(
    ctx: &Ctx,
    here: Option<Arc<crate::native_chat::NativeChat>>,
    launches: &[Launch],
    path: &str,
) -> Result<Vec<LivePicks>, Answer> {
    let mut live = Vec::with_capacity(launches.len());
    for launch in launches {
        live.push(live_options_of(ctx, launch).await);
    }
    let options: Vec<_> = launches
        .iter()
        .zip(live)
        .map(|(l, live)| {
            (
                l.agent.clone(),
                l.model.clone(),
                l.effort.clone(),
                l.mode.clone(),
                l.chat,
                l.fast.clone(),
                live,
                !l.attachments.is_empty(),
            )
        })
        .collect();
    let checked = read_db(ctx, move |conn| {
        let mut changed = Vec::new();
        for (index, (agent, model, effort, mode, chat, fast, live, attached)) in
            options.iter().enumerate()
        {
            let (checked_model, checked_effort) = match live {
                Some(live) => {
                    let catalog = model
                        .as_deref()
                        .is_some_and(|m| catalog_model(conn, agent, m));
                    let picks = (model.as_deref(), effort.as_deref(), fast.as_ref());
                    match live_picks(live, picks, catalog) {
                        Ok(picks) => picks,
                        Err(m) => return Ok(Err(Refused::BadRequest(m))),
                    }
                }
                None => (model.as_deref(), effort.as_deref()),
            };
            let picks = LivePicks {
                launch: index,
                model: checked_model != model.as_deref(),
                effort: checked_effort != effort.as_deref(),
                fast: fast.is_some(),
            };
            // Before the catalog check, which hands a chat launch with a mode to the original.
            if live.is_some() && (picks.model || picks.effort || picks.fast) {
                let place = Place {
                    attached: *attached,
                    // Any `mode` key, even an empty one, leaves the chat create to the original.
                    mode: mode.is_some(),
                    runs_here: starts_here(conn, here.as_deref(), agent)?,
                };
                if let Some(message) = refusal(&picks, model, effort, place) {
                    return Ok(Err(Refused::BadRequest(message)));
                }
                changed.push(picks);
            }
            let opts = (checked_model, checked_effort, mode.as_deref());
            if let Err(refused) = launch::validate_launch_options(conn, agent, opts, *chat) {
                return Ok(Err(refused));
            }
        }
        Ok(Ok(changed))
    })
    .await;
    match checked {
        Some(Ok(changed)) => Ok(changed),
        Some(Err(Refused::NotFound(m))) => Err(error("NOT_FOUND", &m, path)),
        Some(Err(Refused::BadRequest(m))) => Err(error("BAD_REQUEST", &m, path)),
        Some(Err(Refused::Internal(m))) => Err(internal(m, path)),
        None | Some(Err(Refused::Original)) => Err(Answer::Original),
    }
}

/// What decides whether a chat launch starts on this host's chat create (`launch_chat`).
#[derive(Clone, Copy)]
struct Place {
    attached: bool,
    mode: bool,
    runs_here: bool,
}

/// Whether `here` runs `agent`'s chats, as `sessions::created` decides it: a seeded agent table,
/// a known agent, and a harness this host serves.
fn starts_here(
    conn: &rusqlite::Connection,
    here: Option<&crate::native_chat::NativeChat>,
    agent: &str,
) -> rusqlite::Result<bool> {
    let Some(here) = here else {
        return Ok(false);
    };
    if !super::super::agent_configs::has_agents(conn)? {
        return Ok(false);
    }
    let Some(config) = crate::terminal_agents::persistence::resolve_agent_config(conn, agent)?
    else {
        return Ok(false);
    };
    let preset = super::super::sessions::chat_preset(&config.preset_id, &config.command);
    Ok(super::super::sessions::chat_harness(&preset)
        .is_some_and(|harness| here.serves(&json!(harness), false)))
}

/// The refusal for live `picks` on a launch that would not start on this host, in words that
/// say what to change.
fn refusal(
    picks: &LivePicks,
    model: &Option<String>,
    effort: &Option<String>,
    place: Place,
) -> Option<String> {
    if place.runs_here && !place.attached && !place.mode {
        return None;
    }
    let what = match (picks.model, picks.effort, model, effort) {
        (true, _, Some(model), _) => format!("The model {model}"),
        (_, true, _, Some(effort)) => format!("The effort {effort}"),
        _ => "Fast mode".to_owned(),
    };
    let fix = "pick a model and effort from the list and turn Fast mode off";
    Some(if place.attached {
        format!(
            "{what} cannot start a chat with attachments yet. Remove the attachments, or {fix}."
        )
    } else if place.runs_here {
        format!("{what} cannot start a chat with a start mode yet. Clear the mode, or {fix}.")
    } else {
        format!("{what} cannot start this chat yet. Instead, {fix}.")
    })
}

/// Takes the live `picks` out of a create's tRPC body for the original, which keeps to the
/// catalog. Whether anything was taken.
fn strip_live_picks(body: &mut Value, picks: &[LivePicks]) -> bool {
    // `get_mut`, as indexing a missing key would add it as null.
    let agents = body.get_mut("json").and_then(|json| json.get_mut("agents"));
    let Some(agents) = agents.and_then(Value::as_array_mut) else {
        return false;
    };
    let mut taken = false;
    for picks in picks {
        let Some(launch) = agents.get_mut(picks.launch).and_then(Value::as_object_mut) else {
            continue;
        };
        for (key, live) in [
            ("model", picks.model),
            ("effort", picks.effort),
            ("fast", picks.fast),
        ] {
            taken |= live && launch.remove(key).is_some();
        }
    }
    taken
}

/// The options a chat launch's agent last reported live on its default login, behind the live
/// launch flag; `None` for a terminal launch, a launch with no pick, or the flag off. An
/// unknown agent reads none, so the catalog check names it.
async fn live_options_of(ctx: &Ctx, launch: &Launch) -> Option<Vec<Value>> {
    let picks = launch.model.is_some() || launch.effort.is_some() || launch.fast.is_some();
    if !ctx.next_live_launch_options || !launch.chat || !picks {
        return None;
    }
    let agent = launch.agent.clone();
    let config = read_db(ctx, move |conn| {
        Ok(crate::terminal_agents::persistence::resolve_agent_config(conn, &agent)?.map(|c| c.id))
    })
    .await
    .flatten()?;
    // A first launch runs on the default login, so only chats on no pinned login count.
    let found = super::super::providers::read_live_options(ctx, config, None).await;
    let options = found.and_then(|f| f["configOptions"].as_array().cloned());
    Some(options.unwrap_or_default())
}

/// Whether the catalog, or the configuration itself (9Router, a custom provider), offers `model`.
fn catalog_model(conn: &rusqlite::Connection, agent: &str, model: &str) -> bool {
    let Ok(Some(config)) = crate::terminal_agents::persistence::resolve_agent_config(conn, agent)
    else {
        return false;
    };
    let preset = launch::launch_preset_id(&config.preset_id, &config.command);
    launch::validate_config_model(&config, &preset, Some(model)).is_ok()
}

/// The model and effort left for the catalog check once `live` is known. A live model drops out
/// only when the catalog lacks it (`catalog` false); a catalog one stays, so the effort is still
/// checked next to it. An effort the agent reported next to the launched model drops out (no
/// model is the agent's `default`, as the picker reads it); next to a live-only model, any other
/// effort is refused. `fast` must be a value the agent reported for its Fast option (`fast`,
/// Codex's `fast-mode`).
fn live_picks<'a>(
    live: &[Value],
    (model, effort, fast): (Option<&'a str>, Option<&'a str>, Option<&Value>),
    catalog: bool,
) -> Result<(Option<&'a str>, Option<&'a str>), String> {
    let option = |found: &dyn Fn(&Value) -> bool| live.iter().find(|o| found(o));
    let offers = |option: Option<&Value>, value: &str| {
        option.is_some_and(|o| {
            o["options"]
                .as_array()
                .is_some_and(|c| c.iter().any(|c| c["id"] == value))
        })
    };
    let model_option = option(&|o| o["category"] == "model");
    let effort_option = option(&|o| o["category"] == "thought_level");
    if let Some(fast) = fast {
        let fast_option = option(&|o| o["id"] == "fast" || o["id"] == "fast-mode");
        match fast.as_str() {
            Some(value) if offers(fast_option, value) => {}
            _ => {
                let fast = fast
                    .as_str()
                    .map_or_else(|| fast.to_string(), str::to_owned);
                return Err(format!("Fast mode {fast} is not one the agent offers."));
            }
        }
    }
    let live_only = !catalog && model.is_some_and(|m| offers(model_option, m));
    let reported_for = model_option.and_then(|o| o["currentValue"].as_str());
    let live_effort = effort.is_some_and(|e| offers(effort_option, e))
        && reported_for == Some(model.unwrap_or("default"));
    if let (true, Some(model), Some(effort), false) = (live_only, model, effort, live_effort) {
        return Err(format!(
            "Effort \"{effort}\" is not one the agent offers next to model \"{model}\"."
        ));
    }
    Ok((
        model.filter(|_| !live_only),
        effort.filter(|_| !live_effort),
    ))
}

/// `requireProjectRepoPath(requireLocalProject(...))`. `None` for the original: a project that
/// is not set up here has an error with a `cause`.
async fn local_project(ctx: &Ctx, input: &Input) -> Option<Project> {
    let project_id = input.project_id.clone();
    let project = read_db(ctx, move |c| read_project(c, &project_id)).await??;
    is_dir(&project.repo).then_some(project)
}

async fn run(ctx: Ctx, mut input: Input, caller: Caller, path: &str) -> Answer {
    let (Some(bridge), Some(app_home), Some(_)) = (
        ctx.bridge.clone(),
        ctx.app_home(),
        ctx.organization_id.as_ref(),
    ) else {
        return Answer::Original;
    };
    let _held = match &input.id {
        Some(id) => Some(lock(format!("workspace-id:{id}")).await),
        None => None,
    };

    // `validateAgentLaunchOptions`, before anything else.
    let here = chat_launches_here(&ctx, caller.native.as_ref());
    if let Err(answer) = check_launches(&ctx, here, &input.agents, path).await {
        return answer;
    }
    let Some(project) = local_project(&ctx, &input).await else {
        return Answer::Original;
    };
    let repo = project.repo.clone();

    // A folder without git is a local workspace on the folder (D-77).
    if !input.local {
        match super::super::project_create::toplevel(&repo).await {
            Err(()) => return Answer::Original,
            Ok(None) if input.pr.is_some() => return Answer::Original,
            Ok(None) => {
                input.local = true;
                input.branch = None;
                input.base_branch = None;
            }
            Ok(Some(_)) => {}
        }
    }

    if !input.local
        && let Some(id) = input.id.clone()
    {
        let Some(existing) = read_db(&ctx, move |c| find_workspace(c, &id)).await else {
            return Answer::Original;
        };
        if let Some(row) = existing {
            let text = |key: &str| row.get(key).and_then(Value::as_str).map(str::to_owned);
            let reused = text("projectId").as_deref() != Some(input.project_id.as_str())
                || text("type").as_deref() != Some("worktree")
                || !row.get("archivedAt").is_none_or(Value::is_null)
                || input
                    .branch
                    .as_ref()
                    .is_some_and(|b| text("branch").as_ref() != Some(b));
            if reused {
                return error("CONFLICT", "Workspace ID is already in use", path);
            }
            return answer(shape_of(&ctx, &row), Vec::new(), Vec::new(), true);
        }
    }

    let composer = input
        .agents
        .first()
        .map(|l| js::trim(&l.prompt).to_owned())
        .filter(|p| !p.is_empty())
        .or_else(|| {
            input
                .naming_prompt
                .as_deref()
                .map(|p| js::trim(p).to_owned())
        })
        .unwrap_or_default();
    let want_ai = input.pr.is_none() && input.name.is_none() && !composer.is_empty();
    let naming_agent = input
        .agents
        .first()
        .map(|l| l.agent.clone())
        .or_else(|| input.naming_agent.clone());
    if want_ai
        && naming_agent
            .as_ref()
            .is_some_and(|a| a.chars().count() > BRIDGE_ID_MAX)
    {
        return Answer::Original;
    }

    // `localProject.worktreeBaseDir ?? getHostWorktreeBaseDir(ctx)`: with no settings row the
    // original inserts one first, from the v1 setting.
    let base_dir = match project.worktree_base_dir.clone() {
        Some(dir) => Some(dir),
        None => match read_db(&ctx, host_worktree_base_dir).await {
            Some(Some(dir)) => dir,
            Some(None) => {
                let Some(home) = ctx.home.clone() else {
                    return Answer::Original;
                };
                // A value that does not normalize is no legacy setting, as there.
                let legacy = super::super::settings::normalize_worktree_base_dir(
                    ctx.legacy_worktree_base_dir.as_deref(),
                    &home,
                )
                .ok()
                .flatten();
                match write_db(&ctx, move |tx| seed_host_worktree_base_dir(tx, legacy)).await {
                    Some(dir) => dir,
                    None => return Answer::Original,
                }
            }
            None => return Answer::Original,
        },
    };
    let Some(sparse) = super::super::project::sparse_checkout_paths(
        project.sparse.clone().map(Value::String).as_ref(),
    ) else {
        return Answer::Original;
    };
    let (folder_id, folder_name) = (project.id.clone(), project.name.clone());
    let Some(folder) = read_db(&ctx, move |c| {
        get_project_worktrees_folder(c, &folder_id, &folder_name)
    })
    .await
    else {
        return Answer::Original;
    };
    let Some(new_id) = input.id.clone().or_else(js::random_uuid) else {
        return Answer::Original;
    };

    // Terminals run in this host's terminal layer; a setup config it reads another way is the
    // original's. The worktree's own config is read again after the add.
    let layer = layer(&ctx);
    let run_setup = input.run_setup && !input.local;
    let setup_found = if run_setup {
        match initial_command(&repo, None, &project.id, &app_home) {
            Ok(found) => found.is_some(),
            Err(()) => return Answer::Original,
        }
    } else {
        false
    };
    let sole = (input.agents.len() == 1).then(|| &input.agents[0]);
    let chain = match sole {
        Some(sole) if run_setup && input.wait_for_setup && !sole.chat => {
            let Some(layer) = &layer else {
                return Answer::Original;
            };
            match chain_command(&ctx, layer, &new_id, sole).await {
                Ok(chain) => chain,
                Err(()) => return Answer::Original,
            }
        }
        _ => None,
    };
    if (input.command.is_some() || setup_found) && layer.is_none() {
        return Answer::Original;
    }

    let landed = if input.local {
        match create_local(&ctx, &bridge, &input, &project, &new_id, &caller, path).await {
            Ok(landed) => landed,
            Err(answer) => return answer,
        }
    } else {
        let typed = input
            .branch
            .as_deref()
            .is_some_and(|b| !js::trim(b).is_empty());
        let prefix = if input.pr.is_some() || (input.skip_branch_prefix && typed) {
            None
        } else {
            match prefix_settings(&ctx, &project).await {
                Some(prefix) => Some(prefix),
                None => return Answer::Original,
            }
        };
        let new = NewWorktree {
            ctx: &ctx,
            bridge: &bridge,
            input: &input,
            project: &project,
            new_id: &new_id,
            prefix: prefix.as_ref(),
            composer: &composer,
            base_dir: base_dir.as_deref(),
            folder: &folder,
            app_home: &app_home,
            sparse: &sparse,
            caller: &caller,
            path,
        };
        match new.run().await {
            Ok(landed) => landed,
            Err(answer) => return answer,
        }
    };
    let Landed {
        row,
        exists,
        automatic,
        worktree,
    } = landed;
    let Some(workspace_id) = row.get("id").and_then(Value::as_str).map(str::to_owned) else {
        return Answer::Original;
    };

    if !exists && want_ai {
        let branch = if automatic && worktree.is_some() {
            row.get("branch")
                .and_then(Value::as_str)
                .filter(|b| !b.is_empty() && b.chars().count() <= BRIDGE_ID_MAX)
                .map(str::to_owned)
        } else {
            None
        };
        let naming = Message::StartNaming {
            workspace_id: workspace_id.clone(),
            prompt: composer.clone(),
            branch,
            agent: naming_agent,
        };
        publish(&bridge, naming, "naming").await;
    }

    // Before any agent starts: a worktree lacks the gitignored Claude settings and local notes.
    if !exists && let Some(worktree) = &worktree {
        let env = git_env(&ctx, &repo).await;
        if let Err(e) = worktree::share_claude_context(&env, &project.repo, worktree).await {
            eprintln!("[workspaces.create] Claude context not shared into the worktree: {e}");
        }
    }

    let replayed_local = input.local && exists;
    let launches: Vec<Value> = if replayed_local {
        Vec::new()
    } else {
        input.agents.iter().map(|l| l.raw.clone()).collect()
    };
    let chain = chain.filter(|_| !exists);
    let early = if chain.is_none() && !launches.is_empty() {
        Some(
            launch_agents(
                &ctx,
                caller.native.as_ref(),
                &bridge,
                &workspace_id,
                &launches,
            )
            .await,
        )
    } else {
        None
    };

    let mut terminals = Vec::new();
    let mut chained = None;
    if !exists
        && run_setup
        && let (Some(layer), Some(worktree)) = (&layer, &worktree)
    {
        let setup = initial_command(&repo, Some(worktree), &project.id, &app_home)
            .unwrap_or_else(|()| Some((unread_setup_command(worktree), None)));
        match setup {
            None => {}
            Some((command, cwd)) => {
                let command = match &chain {
                    Some(chain) => format!("{command} && {}", chain.full_command),
                    None => command,
                };
                match start_terminal(layer, &workspace_id, command, cwd).await {
                    Ok(terminal) => {
                        if let Some(chain) = &chain {
                            chained = Some(json!({
                                "ok": true,
                                "kind": "terminal",
                                "sessionId": terminal,
                                "label": chain.label,
                            }));
                        }
                        terminals
                            .push(json!({ "terminalId": terminal, "label": "Workspace Setup" }));
                    }
                    Err(e) => eprintln!(
                        "[workspaces.create] setup warning: Failed to start setup terminal: {e}"
                    ),
                }
            }
        }
    }

    let late = async {
        match early {
            Some(agents) => agents,
            None if chained.is_some() => Vec::new(),
            None => {
                launch_agents(
                    &ctx,
                    caller.native.as_ref(),
                    &bridge,
                    &workspace_id,
                    &launches,
                )
                .await
            }
        }
    };
    let command = async {
        match (&input.command, &layer) {
            (Some(command), Some(layer)) if !replayed_local => {
                match start_terminal(layer, &workspace_id, command.clone(), None).await {
                    Ok(terminal) => Some(terminal),
                    Err(e) => {
                        eprintln!(
                            "[workspaces.create] command warning: Failed to start command terminal: {e}"
                        );
                        None
                    }
                }
            }
            _ => None,
        }
    };
    let (mut agents, command) = tokio::join!(late, command);
    if let Some(terminal) = command {
        terminals.push(json!({ "terminalId": terminal, "label": "Command" }));
    }
    if let Some(chained) = chained {
        agents.insert(0, chained);
    }

    let id = workspace_id.clone();
    let latest = read_db(&ctx, move |c| find_workspace(c, &id))
        .await
        .flatten()
        .unwrap_or(row);
    answer(shape_of(&ctx, &latest), terminals, agents, exists)
}

/// `resolveProjectBranchPrefix`'s setting: the project's when it has a mode, else the host's.
/// `None` for the original: a setting it reads another way, or `gh` without the login shell's
/// environment.
async fn prefix_settings(ctx: &Ctx, project: &Project) -> Option<PrefixSource> {
    let host =
        super::super::settings::columns(ctx, &["branch_prefix_mode", "branch_prefix_custom"], true)
            .await?;
    let host: Option<(Option<String>, Option<String>)> = host.map(|values| {
        let text = |i: usize| values.get(i).and_then(Value::as_str).map(str::to_owned);
        (text(0), text(1))
    });
    let source = prefix_source(
        PrefixSetting {
            mode: project.prefix_mode.as_deref(),
            custom: project.prefix_custom.as_deref(),
        },
        host.as_ref().map(|(mode, custom)| PrefixSetting {
            mode: mode.as_deref(),
            custom: custom.as_deref(),
        }),
    );
    let mode = source.mode.map(str::to_owned);
    let gh_env = if mode.as_deref() == Some("github") {
        Some(gh_env().await?)
    } else {
        None
    };
    Some(PrefixSource {
        mode,
        custom: source.custom.map(str::to_owned),
        gh_env,
    })
}

/// `createLocalWorkspace`, or the row an id retry finds.
async fn create_local(
    ctx: &Ctx,
    bridge: &Bridge,
    input: &Input,
    project: &Project,
    new_id: &str,
    caller: &Caller,
    path: &str,
) -> Result<Landed, Answer> {
    let _held = lock(format!("local:{}", input.project_id)).await;
    if let Some(id) = input.id.clone() {
        let existing = read_db(ctx, move |c| find_workspace(c, &id))
            .await
            .ok_or(Answer::Original)?;
        if let Some(row) = existing {
            let text = |key: &str| row.get(key).and_then(Value::as_str);
            if text("projectId") != Some(input.project_id.as_str())
                || text("type") != Some("local")
                || !row.get("archivedAt").is_none_or(Value::is_null)
            {
                return Err(error(
                    "CONFLICT",
                    "Workspace id is already in use by another or deleted workspace.",
                    path,
                ));
            }
            return Ok(Landed {
                row,
                exists: true,
                automatic: false,
                worktree: None,
            });
        }
    }
    let unchanged = || async move {
        let id = project.id.clone();
        match read_db(ctx, move |c| read_project(c, &id)).await {
            None => Err(Answer::Original),
            Some(None) => Err(error("NOT_FOUND", "Project no longer exists.", path)),
            Some(Some(now)) if now.repo != project.repo => Err(error(
                "CONFLICT",
                "Project checkout moved while creating the workspace. Try again.",
                path,
            )),
            Some(Some(_)) => Ok(()),
        }
    };
    unchanged().await?;
    let branch = match super::super::project_create::toplevel(&project.repo).await {
        Err(()) => return Err(Answer::Original),
        Ok(None) => None,
        Ok(Some(_)) => match super::super::project_create::current_branch(&project.repo).await {
            Some(branch) => Some(branch),
            None => {
                return Err(error(
                    "PRECONDITION_FAILED",
                    "Repository is in detached-HEAD state. Check out a branch (e.g. `git checkout main`) before creating a local workspace on this device.",
                    path,
                ));
            }
        },
    };
    unchanged().await?;
    let name = match &input.name {
        Some(name) => name.clone(),
        None => {
            let id = project.id.clone();
            read_db(ctx, move |c| next_local_name(c, &id))
                .await
                .ok_or(Answer::Original)?
        }
    };
    let row = insert(
        ctx,
        NewRow {
            id: new_id.to_owned(),
            project_id: Some(project.id.clone()),
            worktree: project.repo.clone(),
            branch,
            name,
            kind: "local",
            user: caller.user_id.clone(),
            tags: input.tags.clone().unwrap_or_default(),
        },
    )
    .await
    .map_err(|e| internal(e, path))?;
    let created = Message::Workspace {
        workspace_id: new_id.to_owned(),
        change: WorkspaceChange::Created,
    };
    publish(bridge, created, "workspace:changed").await;
    Ok(Landed {
        row,
        exists: false,
        automatic: false,
        worktree: None,
    })
}

/// A create on a branch in its own worktree.
struct NewWorktree<'a> {
    ctx: &'a Ctx,
    bridge: &'a Bridge,
    input: &'a Input,
    project: &'a Project,
    new_id: &'a str,
    /// `None` for a typed branch that keeps its exact name (`skipBranchPrefix`).
    prefix: Option<&'a PrefixSource>,
    composer: &'a str,
    base_dir: Option<&'a str>,
    folder: &'a str,
    app_home: &'a str,
    sparse: &'a [String],
    caller: &'a Caller,
    path: &'a str,
}

impl NewWorktree<'_> {
    async fn prefix(&self, env: &Env, existing: &[String]) -> Option<String> {
        self.prefix?.prefix(env, &self.project.repo, existing).await
    }

    async fn run(self) -> Result<Landed, Answer> {
        let (input, repo, path) = (self.input, self.project.repo.as_str(), self.path);
        let env = git_env(self.ctx, repo).await;
        worktree::prune_worktrees(&env, repo).await;
        if let Some(number) = input.pr {
            return self.run_pr(&env, number).await;
        }

        let base = input.base_branch.as_deref();
        let typed = input
            .branch
            .as_deref()
            .map(js::trim)
            .filter(|b| !b.is_empty());
        let mut automatic = false;
        let plan = if let Some(typed) = typed {
            let (plan, existing) = tokio::join!(
                worktree::plan_branch_source(&env, repo, typed, base),
                worktree::list_branch_names(&env, repo),
            );
            let mut plan = match plan {
                Ok(plan) => plan,
                Err(PlanError::BadRequest(m)) => return Err(error("BAD_REQUEST", &m, path)),
                Err(PlanError::Git(m)) => return Err(internal(m, path)),
            };
            if !plan.used_existing_branch
                && !input.skip_branch_prefix
                && let Some(prefix) = self.prefix(&env, &existing).await
            {
                plan.branch =
                    deduplicate_branch_name(&format!("{prefix}/{}", plan.branch), &existing);
            }
            plan
        } else {
            let (start, existing) = tokio::join!(
                worktree::resolve_new_branch_start_point(&env, repo, base),
                worktree::list_branch_names(&env, repo),
            );
            let prefix = self.prefix(&env, &existing).await;
            let slug = input
                .name
                .as_deref()
                .map(sanitize_branch_candidate)
                .unwrap_or_default();
            let candidate = if slug.is_empty() {
                let words =
                    prompt_branch_slug(self.composer).unwrap_or_else(generate_friendly_branch_name);
                format!("{words}-{}", js::slice_utf16(self.new_id, 8))
            } else {
                slug
            };
            automatic = input.name.is_none();
            let prefixed = match prefix {
                Some(prefix) => format!("{prefix}/{candidate}"),
                None => candidate,
            };
            Plan {
                branch: deduplicate_branch_name(&prefixed, &existing),
                start_point: start,
                used_existing_branch: false,
            }
        };
        let branch = plan.branch.clone();

        let (project_id, on_branch, repo_path) =
            (self.project.id.clone(), branch.clone(), repo.to_owned());
        let existing = read_db(self.ctx, move |c| {
            workspace_on_branch(c, &project_id, &on_branch, &repo_path)
        })
        .await
        .ok_or(Answer::Original)?;
        if let Some(row) = existing {
            return Ok(Landed {
                row,
                exists: true,
                automatic,
                worktree: None,
            });
        }
        // A branch git has in a worktree already is adopted there: the original's.
        if worktree::worktree_of_branch(&env, repo, &branch)
            .await
            .is_some()
        {
            return Err(Answer::Original);
        }
        let target =
            match safe_resolve_worktree_path(self.folder, &branch, self.base_dir, self.app_home) {
                None => return Err(Answer::Original),
                Some(Err(m)) => return Err(error("BAD_REQUEST", &m, path)),
                Some(Ok(target)) => target,
            };
        let root = ProjectRoot {
            project_id: self.project.id.clone(),
            project_name: self.project.name.clone(),
            base_dir: self.base_dir.map(str::to_owned),
            app_home: self.app_home.to_owned(),
        };
        if !is_inside_project_worktrees_root(&target, &root) {
            return Err(Answer::Original);
        }
        let created =
            match worktree::add_branch_worktree(&env, repo, &plan, &target, self.sparse).await {
                Ok(created) => created,
                Err(AddFailure::HandBack) => return Err(Answer::Original),
                // Claimed by a worktree the check missed: the original adopts it.
                Err(AddFailure::Git(e)) if worktree::is_branch_in_use_by_worktree_error(&e) => {
                    return Err(Answer::Original);
                }
                Err(AddFailure::Git(e)) => return Err(error("CONFLICT", &e, path)),
            };

        worktree::enable_push_auto_setup_remote(&env, repo, &target).await;
        if !plan.used_existing_branch
            && let Ref::Local { short_name } | Ref::RemoteTracking { short_name, .. } =
                &plan.start_point
        {
            worktree::record_base_branch(&env, repo, &branch, short_name).await;
        }

        let row = NewRow {
            id: self.new_id.to_owned(),
            project_id: Some(self.project.id.clone()),
            worktree: target.clone(),
            branch: Some(branch),
            name: input
                .name
                .clone()
                .unwrap_or_else(|| NEW_WORKSPACE_NAME.into()),
            kind: "worktree",
            user: self.caller.user_id.clone(),
            tags: input.tags.clone().unwrap_or_default(),
        };
        let row = match insert(self.ctx, row).await {
            Ok(row) => row,
            Err(e) => {
                if let Err(rollback) = created.roll_back(&env, repo).await {
                    eprintln!(
                        "[workspaces.create] failed to rollback worktree {target}: {rollback}"
                    );
                }
                return Err(internal(
                    format!("Failed to persist workspace locally: {e}"),
                    path,
                ));
            }
        };
        let message = Message::Workspace {
            workspace_id: self.new_id.to_owned(),
            change: WorkspaceChange::Created,
        };
        publish(self.bridge, message, "workspace:changed").await;
        // Kept: the row holds it now.
        drop(created);
        Ok(Landed {
            row,
            exists: false,
            automatic,
            worktree: Some(target),
        })
    }

    /// The `pr` path: the PR's head branch, checked out in a worktree of its own. A fork's PR,
    /// a branch git has in a worktree already and a path that is taken stay the original's,
    /// handed back before the first fetch.
    async fn run_pr(&self, env: &Env, number: u64) -> Result<Landed, Answer> {
        let (input, repo, path) = (self.input, self.project.repo.as_str(), self.path);
        let _held = lock(format!("pr:{}:{number}", self.project.id)).await;
        let gh_env = gh_env().await.ok_or(Answer::Original)?;
        let meta = pr::view(&gh_env, repo, number)
            .await
            .ok_or(Answer::Original)?;
        // A fork's PR is fetched into a remote of its own.
        if meta.is_cross_repository || js::trim(&meta.head_ref_name) != meta.head_ref_name {
            return Err(Answer::Original);
        }
        let branch = derive_pr_local_branch_name(Some(meta.number), &meta.head_ref_name, "", false)
            .map_err(|_| Answer::Original)?;

        let (project_id, on_branch, repo_path) =
            (self.project.id.clone(), branch.clone(), repo.to_owned());
        let existing = read_db(self.ctx, move |c| {
            workspace_on_branch(c, &project_id, &on_branch, &repo_path)
        })
        .await
        .ok_or(Answer::Original)?;
        if let Some(row) = existing {
            return Ok(Landed {
                row,
                exists: true,
                automatic: false,
                worktree: None,
            });
        }
        let local = pr::local_head(env, repo, &branch).await;
        let adopt = local
            .as_deref()
            .is_some_and(|oid| pr::same_oid(oid, &meta.head_ref_oid));
        // Adopted where it is, or refused with that worktree's path: the original's.
        if worktree::worktree_of_branch(env, repo, &branch)
            .await
            .is_some()
        {
            return Err(Answer::Original);
        }
        if let Some(oid) = local.as_deref().filter(|_| !adopt) {
            let message = format!(
                "Local branch \"{branch}\" exists outside Organon and points at a different commit than PR #{number} (local {}, PR {}). Inspect with `git log {branch}`, then `git branch -D {branch}` if safe.",
                js::slice_utf16(oid, 7),
                js::slice_utf16(&meta.head_ref_oid, 7),
            );
            return Err(error("CONFLICT", &message, path));
        }
        let target =
            match safe_resolve_worktree_path(self.folder, &branch, self.base_dir, self.app_home) {
                None => return Err(Answer::Original),
                Some(Err(m)) => return Err(error("BAD_REQUEST", &m, path)),
                Some(Ok(target)) => target,
            };
        let root = ProjectRoot {
            project_id: self.project.id.clone(),
            project_name: self.project.name.clone(),
            base_dir: self.base_dir.map(str::to_owned),
            app_home: self.app_home.to_owned(),
        };
        if !is_inside_project_worktrees_root(&target, &root) {
            return Err(Answer::Original);
        }
        // Not handed back: the original's PR rollback would remove what is there.
        if taken(&target) {
            return Err(path_taken(&target, path));
        }

        let remote = self.project.remote_name.as_deref().unwrap_or("origin");
        let head = meta.head_ref_oid.as_str();
        let prepared = if adopt {
            pr::normalize_tracking(env, repo, &branch, remote, &meta)
                .await
                .map(|()| false)
        } else {
            pr::materialize(env, repo, &branch, remote, &meta).await
        };
        let created_branch = prepared.map_err(|f| {
            let code = if f.conflict {
                "CONFLICT"
            } else {
                "INTERNAL_SERVER_ERROR"
            };
            error(code, &f.message, path)
        })?;
        let created =
            match worktree::add_existing_branch_worktree(env, repo, &branch, &target, self.sparse)
                .await
            {
                Ok(created) => created,
                Err(failure) => {
                    take_back_branch(env, repo, &branch, head, created_branch).await;
                    return Err(match failure {
                        AddFailure::HandBack if taken(&target) => path_taken(&target, path),
                        AddFailure::HandBack => Answer::Original,
                        AddFailure::Git(e) => error("CONFLICT", &e, path),
                    });
                }
            };

        let row = NewRow {
            id: self.new_id.to_owned(),
            project_id: Some(self.project.id.clone()),
            worktree: target.clone(),
            branch: Some(branch.clone()),
            name: input
                .name
                .clone()
                .or_else(|| meta.title.clone())
                .unwrap_or_else(|| NEW_WORKSPACE_NAME.into()),
            kind: "worktree",
            user: self.caller.user_id.clone(),
            tags: input.tags.clone().unwrap_or_default(),
        };
        let row = match insert(self.ctx, row).await {
            Ok(row) => row,
            Err(e) => {
                if let Err(rollback) = created.roll_back(env, repo).await {
                    eprintln!(
                        "[workspaces.create] failed to rollback PR worktree {target}: {rollback}"
                    );
                }
                take_back_branch(env, repo, &branch, head, created_branch).await;
                return Err(internal(
                    format!("Failed to persist workspace locally: {e}"),
                    path,
                ));
            }
        };
        let message = Message::Workspace {
            workspace_id: self.new_id.to_owned(),
            change: WorkspaceChange::Created,
        };
        publish(self.bridge, message, "workspace:changed").await;
        drop(created);
        if !meta.base_ref_name.is_empty() {
            let key = format!("branch.{branch}.base");
            let args = ["-C", target.as_str(), "config", &key, &meta.base_ref_name];
            if let Err(e) = super::super::git_write::run(env, repo, &args).await {
                eprintln!(
                    "[workspaces.create] failed to record base branch {}: {e}",
                    meta.base_ref_name
                );
            }
        }
        Ok(Landed {
            row,
            exists: false,
            automatic: false,
            worktree: Some(target),
        })
    }
}

/// The PR rollback's branch half: a branch this create made goes again while still at the head.
async fn take_back_branch(env: &Env, repo: &str, branch: &str, head: &str, made: bool) {
    if made && let Err(e) = pr::delete_if_safe(env, repo, branch, head).await {
        eprintln!("[workspaces.create] failed to rollback PR branch {branch}: {e}");
    }
}

mod session;

pub(in crate::procedures) use session::create_session;

#[cfg(test)]
mod tests;
