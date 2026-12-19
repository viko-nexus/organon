//! The `terminalAgents` procedures that start an agent (phase 13, 6-4e-2c), host-service's
//! trpc/router/terminal-agents/terminal-agents.ts: `resume`, `getOrCreate`,
//! `accountRestartCandidates` and `restartAccountSessions`, answered only with
//! `ORGANON_NEXT_AGENT_RESUME=1`. A resume launches through `agents.run`'s own path, so what it
//! leaves to the original (a session workspace, a launch only the original can build) the
//! original resumes, after the claim is given back.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};
use rusqlite::OptionalExtension;
use serde_json::{Map, Value, json};

use super::super::terminals::{agent_input_ok, internal, string, terminal_error, value};
use super::super::{Answer, Ctx};
use super::{Run, check_workspace, launch_terminal_agent};
use crate::terminal::CreateOptions;
use crate::terminal_agents::persistence;
use crate::terminal_agents::{Binding, Store, harness_sessions};
use crate::terminal_layer::TerminalLayer;
use crate::trpc::Output;

/// What a coalesced call answers: an [`Answer`] every waiting caller can take a copy of.
#[derive(Clone)]
enum Outcome {
    Value(Value),
    Error(Value, BTreeMap<String, Value>),
    Original,
}

impl Outcome {
    fn from_answer(answer: Answer) -> Self {
        match answer {
            Answer::Value(output) => Self::Value(output.json_value()),
            Answer::Error(shape, meta) => Self::Error(shape, meta),
            Answer::Original => Self::Original,
        }
    }

    fn internal(message: impl std::fmt::Display, path: &str) -> Self {
        Self::from_answer(internal(message, path))
    }

    fn answer(self) -> Answer {
        match self {
            Self::Value(json) => Answer::Value(Output::json(json)),
            Self::Error(shape, meta) => Answer::Error(shape, meta),
            Self::Original => Answer::Original,
        }
    }

    fn resumed(&self) -> bool {
        matches!(self, Self::Value(v) if v["resumed"] == true)
    }
}

/// A run and its number, so only the run itself takes its entry out.
type Inflight = LazyLock<Mutex<HashMap<String, (u64, Shared<BoxFuture<'static, Outcome>>)>>>;

/// `resumeInflight` and `inflight`: callers for one key share one run, which goes on when
/// they all leave, as the original's promise does, and leaves the map when it ends.
static RESUMING: Inflight = LazyLock::new(Mutex::default);
static CREATING: Inflight = LazyLock::new(Mutex::default);

async fn coalesced(
    map: &'static Inflight,
    key: String,
    path: &str,
    run: impl Future<Output = Outcome> + Send + 'static,
) -> Outcome {
    static RUNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let shared = {
        let mut entries = map.lock().unwrap_or_else(|e| e.into_inner());
        match entries.get(&key) {
            Some((_, shared)) => shared.clone(),
            None => {
                let number = RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let owned = key.clone();
                // The entry goes in before this lock is let go, so the run finds it to take out.
                let task = tokio::spawn(async move {
                    let outcome = run.await;
                    let mut entries = map.lock().unwrap_or_else(|e| e.into_inner());
                    if entries.get(&owned).is_some_and(|(n, _)| *n == number) {
                        entries.remove(&owned);
                    }
                    outcome
                });
                let path = path.to_owned();
                let shared =
                    async move { task.await.unwrap_or_else(|e| Outcome::internal(e, &path)) }
                        .boxed()
                        .shared();
                entries.insert(key, (number, shared.clone()));
                shared
            }
        }
    };
    shared.await
}

/// The store's database work, off the async threads.
async fn blocking<T: Send + 'static>(
    store: &Arc<Store>,
    path: &str,
    work: impl FnOnce(&Store) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, Outcome> {
    let store = store.clone();
    match tokio::task::spawn_blocking(move || work(&store)).await {
        Ok(Ok(found)) => Ok(found),
        Ok(Err(e)) => Err(Outcome::internal(format!("{e:#}"), path)),
        Err(e) => Err(Outcome::internal(e, path)),
    }
}

pub(super) async fn run(
    ctx: Ctx,
    layer: Arc<TerminalLayer>,
    action: &str,
    input: Map<String, Value>,
    path: &str,
) -> Answer {
    if !agent_input_ok(action, &input) {
        return Answer::Original;
    }
    let text = |key: &str| string(&input, key).unwrap_or_default();
    match action {
        "resume" => resume(ctx, layer, text("workspaceId"), text("terminalId"), path)
            .await
            .answer(),
        "accountRestartCandidates" => {
            let provider = text("provider");
            match blocking(&layer.store, path, move |s| candidates(s, &provider)).await {
                Ok(found) => value(
                    found
                        .into_iter()
                        .map(|(b, label)| {
                            json!({
                                "terminalId": b.terminal_id,
                                "workspaceId": b.workspace_id,
                                "agentLabel": label,
                            })
                        })
                        .collect::<Vec<_>>(),
                ),
                Err(outcome) => outcome.answer(),
            }
        }
        "restartAccountSessions" => restart(ctx, layer, text("provider"), path).await.answer(),
        "getOrCreate" => get_or_create(layer, &input, path).await.answer(),
        _ => Answer::Original,
    }
}

/// `resumeTerminalAgentSession`: the agent session behind a dead terminal, claimed once and
/// relaunched into a new terminal; any number of callers get one resumed session.
async fn resume(
    ctx: Ctx,
    layer: Arc<TerminalLayer>,
    workspace: String,
    terminal: String,
    path: &str,
) -> Outcome {
    let key = format!("{workspace}::{terminal}");
    let owned = path.to_owned();
    coalesced(&RESUMING, key, path, async move {
        match resume_once(&ctx, &layer, &workspace, &terminal, &owned).await {
            Ok(outcome) | Err(outcome) => outcome,
        }
    })
    .await
}

async fn resume_once(
    ctx: &Ctx,
    layer: &Arc<TerminalLayer>,
    workspace: &str,
    terminal: &str,
    path: &str,
) -> Result<Outcome, Outcome> {
    let not_resumed = || Outcome::Value(json!({ "resumed": false }));
    let store = &layer.store;
    let (w, t) = (workspace.to_owned(), terminal.to_owned());
    let claimed = blocking(store, path, move |s| {
        s.db(|c| persistence::claim_resume_candidate(c, &w, &t))
    })
    .await?;
    let Some((claimed, session)) =
        claimed.and_then(|b| b.agent_session_id.clone().map(|session| (b, session)))
    else {
        return Ok(not_resumed());
    };
    let unclaim = || {
        let t = terminal.to_owned();
        blocking(store, path, move |s| {
            s.db(|c| persistence::unclaim_resume_candidate(c, &t))
        })
    };

    let key = claimed
        .definition_id
        .clone()
        .unwrap_or_else(|| claimed.agent_id.clone());
    let config = blocking(store, path, move |s| {
        s.db(|c| persistence::resolve_agent_config(c, &key))
    })
    .await;
    let config = match config {
        Ok(Some(config)) if !config.resume_args.is_empty() => config,
        // Config gone or resume unsupported: the candidate stays, not its session id lost.
        Ok(_) => {
            unclaim().await?;
            return Ok(not_resumed());
        }
        Err(outcome) => {
            unclaim().await?;
            return Err(outcome);
        }
    };

    // Only a definite "no transcript" launches fresh: an unreadable store keeps the history.
    let resumable = claimed.last_event_type != "Attached" || {
        let (t, home) = (terminal.to_owned(), layer.app_home.clone());
        blocking(store, path, move |s| {
            Ok(match s.harness_session(&t, home.as_deref())? {
                Some((r, _)) => harness_sessions::has_session(&r, s.home()),
                None => None,
            })
        })
        .await
        .ok()
        .flatten()
            != Some(false)
    };

    let run = Run {
        workspace: workspace.to_owned(),
        agent: config.id.clone(),
        resume: resumable.then_some(session),
        ..Run::default()
    };
    let launched = match check_workspace(ctx, workspace, path).await {
        Ok(()) => launch_terminal_agent(ctx, layer, run, path).await,
        Err(answer) => Err(answer),
    };
    let launched = match launched {
        Ok(launched) => launched,
        // The original then claims it again and resumes it, or answers the same error.
        Err(answer) => {
            unclaim().await?;
            return Err(Outcome::from_answer(answer));
        }
    };

    let (t, into) = (terminal.to_owned(), launched.terminal.clone());
    blocking(store, path, move |s| {
        s.db(|c| persistence::mark_resumed_into(c, &t, &into))
    })
    .await?;
    // The replaced terminal is dead, or a respawned shell nobody asked for.
    let disposed = layer.terminals.dispose_and_wait(terminal).await;
    if !disposed.daemon_close_succeeded {
        eprintln!("[terminal-agents] failed to dispose resumed-from terminal {terminal}");
    }
    let t = terminal.to_owned();
    blocking(store, path, move |s| s.mark_terminal_disposed(&t)).await?;

    // Every pane on the dead terminal follows the session, in any window.
    layer.notifier.terminal_lifecycle(json!({
        "workspaceId": workspace,
        "terminalId": terminal,
        "eventType": "resumed",
        "resumedTerminalId": launched.terminal,
        "label": launched.label,
        "occurredAt": crate::terminal::now(),
    }));
    Ok(Outcome::Value(json!({
        "resumed": true,
        "terminalId": launched.terminal,
        "label": launched.label,
    })))
}

/// `listAccountRestartCandidates`: live sessions of `provider`'s agents that can resume, with
/// their agent's label. Blocking.
fn candidates(store: &Store, provider: &str) -> anyhow::Result<Vec<(Binding, String)>> {
    let mut out = Vec::new();
    for binding in store.list()? {
        if binding.agent_session_id.is_none() || binding.chat_session_id.is_some() {
            continue;
        }
        let key = binding
            .definition_id
            .clone()
            .unwrap_or_else(|| binding.agent_id.clone());
        let Some(config) = store.db(|c| persistence::resolve_agent_config(c, &key))? else {
            continue;
        };
        if config.preset_id != provider || config.resume_args.is_empty() {
            continue;
        }
        out.push((binding, config.label));
    }
    Ok(out)
}

/// `restartAccountSessions`: every live `provider` agent killed and resumed onto the current
/// default account, here on the host.
async fn restart(ctx: Ctx, layer: Arc<TerminalLayer>, provider: String, path: &str) -> Outcome {
    let found = blocking(&layer.store, path, move |s| {
        let found = candidates(s, &provider)?;
        // A session workspace's agent only the original can relaunch: the whole call is its,
        // before anything is killed, or that agent stays dead with no pane to ask for it.
        let mut session_workspace = false;
        for (binding, _) in &found {
            session_workspace |= s
                .db(|c| {
                    c.query_row(
                        "select project_id is null from workspaces
                      where id = ?1 and archived_at is null",
                        [&binding.workspace_id],
                        |r| r.get::<_, bool>(0),
                    )
                    .optional()
                })?
                .unwrap_or(false);
        }
        Ok((!session_workspace).then_some(found))
    })
    .await;
    let found = match found {
        Ok(Some(found)) => found,
        Ok(None) => return Outcome::Original,
        Err(outcome) => return outcome,
    };
    let mut restarted = Vec::new();
    for (binding, _) in found {
        let terminal = binding.terminal_id;
        // Ended crash-style, so the binding is a resume candidate for the relaunch below, and
        // for any pane that asks later should a step fail.
        let t = terminal.clone();
        if let Err(outcome) =
            blocking(&layer.store, path, move |s| s.mark_terminal_exited(&t)).await
        {
            return outcome;
        }
        if !layer
            .terminals
            .dispose_and_wait(&terminal)
            .await
            .daemon_close_succeeded
        {
            continue;
        }
        // shortcut: a launch only the original can build (an unreadable account pointer or
        // instructions) is left to the next pane that asks for it, as the original leaves a
        // failed one; restarting it here needs a call to the original.
        let outcome = resume(
            ctx.clone(),
            layer.clone(),
            binding.workspace_id,
            terminal.clone(),
            path,
        )
        .await;
        if let Outcome::Error(shape, _) = &outcome {
            eprintln!(
                "[terminal-agents] account-switch restart failed for {terminal}: {}",
                shape["message"]
            );
        }
        if outcome.resumed() {
            restarted.push(terminal);
        }
    }
    Outcome::Value(json!({ "restartedTerminalIds": restarted }))
}

const GET_OR_CREATE_TIMEOUT: Duration = Duration::from_millis(10_000);

/// `getOrCreate`: the workspace's live binding for the agent, or a new terminal that runs
/// `initialCommand` and the binding its agent's first hook makes, within ten seconds.
async fn get_or_create(
    layer: Arc<TerminalLayer>,
    input: &Map<String, Value>,
    path: &str,
) -> Outcome {
    let text = |key: &str| string(input, key);
    let (workspace, agent) = (
        text("workspaceId").unwrap_or_default(),
        text("agentId").unwrap_or_default(),
    );
    let definition = text("definitionId");
    let command = text("initialCommand").map(|c| crate::js::trim(&c).to_owned());
    let cwd = text("cwd");

    let (w, a, d) = (workspace.clone(), agent.clone(), definition.clone());
    match blocking(&layer.store, path, move |s| {
        s.find_active(&w, &a, d.as_deref())
    })
    .await
    {
        Ok(Some(binding)) => {
            return Outcome::Value(json!({ "binding": binding, "created": false }));
        }
        Ok(None) => {}
        Err(outcome) => return outcome,
    }

    let key = format!(
        "{workspace}::{agent}::{}",
        definition.as_deref().unwrap_or("")
    );
    let owned = path.to_owned();
    coalesced(&CREATING, key, path, async move {
        let path = owned.as_str();
        let Some(terminal) = crate::js::random_uuid() else {
            return Outcome::internal("no random id", path);
        };
        let mut opts = CreateOptions::new(&terminal, &workspace);
        opts.theme_type = crate::terminal::routes::theme(None);
        opts.initial_command = command;
        opts.cwd = cwd;
        let terminal = match layer.terminals.create(opts).await {
            Ok(session) => session.terminal_id.clone(),
            Err(failure) => return Outcome::from_answer(terminal_error(&failure, path)),
        };
        match wait_for_binding(
            &layer.store,
            &workspace,
            &agent,
            definition.as_deref(),
            &terminal,
        )
        .await
        {
            Ok(Some(binding)) => Outcome::Value(json!({ "binding": binding, "created": true })),
            found => {
                // The hook never came: no orphaned pty for retries to pile up.
                let disposed = layer.terminals.dispose_and_wait(&terminal).await;
                if !disposed.daemon_close_succeeded {
                    eprintln!("[terminal-agents] failed to dispose timed-out terminal {terminal}");
                }
                match found {
                    Err(e) => Outcome::internal(format!("{e:#}"), path),
                    _ => Outcome::from_answer(super::super::terminals::error(
                        "TIMEOUT",
                        &format!(
                            "Timed out after {}ms waiting for {agent} to attach to {terminal}",
                            GET_OR_CREATE_TIMEOUT.as_millis()
                        ),
                        path,
                    )),
                }
            }
        }
    })
    .await
}

/// `waitForBinding`: the terminal's binding once it is `agent`'s in `workspace`, or none after
/// the time limit.
async fn wait_for_binding(
    store: &Arc<Store>,
    workspace: &str,
    agent: &str,
    definition: Option<&str>,
    terminal: &str,
) -> anyhow::Result<Option<Binding>> {
    let deadline = tokio::time::Instant::now() + GET_OR_CREATE_TIMEOUT;
    let mut changes = store.subscribe();
    loop {
        let (s, t) = (store.clone(), terminal.to_owned());
        let binding = tokio::task::spawn_blocking(move || s.get(&t)).await??;
        let matched = binding.filter(|b| {
            b.workspace_id == workspace
                && b.agent_id == agent
                && definition.is_none_or(|d| b.definition_id.as_deref() == Some(d))
        });
        if matched.is_some() {
            return Ok(matched);
        }
        match tokio::time::timeout_at(deadline, changes.recv()).await {
            Err(_) => return Ok(None),
            Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => {
                tokio::time::sleep_until(deadline).await;
                return Ok(None);
            }
            Ok(_) => {}
        }
    }
}
