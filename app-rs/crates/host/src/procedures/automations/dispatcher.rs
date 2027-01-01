//! Starts automation runs on this host (main/lib/automations/dispatcher.ts, moved in phase 29):
//! it calls this host's own procedures over its loopback port, as the desktop did. Every run it
//! records is settled before it returns.

use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use futures_util::future::BoxFuture;
use regex::Regex;
use serde_json::{Value, json};

use super::store::{self, Automation, RunStart, Settlement};

/// A failed call to a host procedure, with the HTTP status and tRPC code it answered.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CallError {
    pub status: u16,
    pub code: Option<String>,
    pub message: String,
}

/// This host's procedures, as the dispatcher calls them.
pub(crate) trait HostCaller: Send + Sync {
    fn call(
        &self,
        procedure: &str,
        mutation: bool,
        input: Value,
    ) -> BoxFuture<'static, Result<Value, CallError>>;
}

/// Calls this host's front door at `127.0.0.1:port` with its secret, as `createLocalHostCaller`
/// (host-caller.ts) did, and answers `result.data.json`.
pub(crate) struct Loopback {
    pub port: u16,
    pub secret: String,
}

const CALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(90);

impl HostCaller for Loopback {
    fn call(
        &self,
        procedure: &str,
        mutation: bool,
        input: Value,
    ) -> BoxFuture<'static, Result<Value, CallError>> {
        let base = format!("http://127.0.0.1:{}/trpc/{procedure}", self.port);
        let secret = self.secret.clone();
        let procedure = procedure.to_owned();
        Box::pin(async move {
            static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
                reqwest::Client::builder()
                    .no_proxy()
                    .build()
                    .unwrap_or_default()
            });
            let body = json!({ "json": input }).to_string();
            let request = if mutation {
                CLIENT
                    .post(&base)
                    .header("content-type", "application/json")
                    .body(body)
            } else {
                let input = percent_encoding::utf8_percent_encode(
                    &body,
                    percent_encoding::NON_ALPHANUMERIC,
                );
                CLIENT.get(format!("{base}?input={input}"))
            };
            let failed = |status: u16, code: Option<String>, message: String| CallError {
                status,
                code,
                message,
            };
            let response = request
                .bearer_auth(secret)
                .timeout(CALL_TIMEOUT)
                .send()
                .await
                .map_err(|e| failed(0, None, e.to_string()))?;
            let status = response.status().as_u16();
            let payload: Value = match response.bytes().await {
                Ok(body) => serde_json::from_slice(&body).unwrap_or(Value::Null),
                Err(_) => Value::Null,
            };
            if let Some(data) = payload.pointer("/result/data").filter(|_| status < 400) {
                return Ok(data.get("json").cloned().unwrap_or(Value::Null));
            }
            let error = payload.pointer("/error/json");
            Err(failed(
                status,
                error
                    .and_then(|e| e.pointer("/data/code"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                error
                    .and_then(|e| e.get("message"))
                    .and_then(Value::as_str)
                    .map_or_else(
                        || format!("{procedure} failed with HTTP {status}"),
                        str::to_owned,
                    ),
            ))
        })
    }
}

/// What the dispatcher reads about this host.
#[derive(Clone)]
pub(crate) struct Env {
    pub db: PathBuf,
    /// `None` while this host is not answering yet.
    pub host: Option<Arc<dyn HostCaller>>,
    pub host_id: String,
    pub chat_enabled: bool,
    pub now: Arc<dyn Fn() -> i64 + Send + Sync>,
    /// Told after a run is recorded or settled, so open windows refetch.
    pub runs_changed: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Outcome {
    Dispatched {
        run_id: String,
    },
    Failed {
        /// `dispatch_failed` or `skipped_offline`.
        status: &'static str,
        run_id: Option<String>,
        error: String,
        error_code: Option<&'static str>,
    },
    Conflict,
}

/// What fired a run: the schedule (none for "Run now") and the time it was due.
#[derive(Debug, Clone)]
pub(crate) struct Cause {
    pub trigger_id: Option<String>,
    pub scheduled_for: i64,
}

/// `promptWithScheduleContext`: the prompt opens with what fired the run.
pub(crate) fn prompt_with_context(
    prompt: &str,
    cause: &Cause,
    automation_id: &str,
    now: i64,
) -> String {
    let info = json!({
        "automationId": automation_id,
        "triggerId": cause.trigger_id,
        "triggerContext": { "schedule": { "scheduledFor": crate::js::iso_string(cause.scheduled_for) } },
    });
    let stamp = chrono::DateTime::from_timestamp_millis(now)
        .map(|at| at.format("%a, %d %b %Y %H:%M:%S GMT").to_string())
        .unwrap_or_default();
    [
        "<automation_trigger_info>",
        &crate::js::stringify_pretty(&info),
        "</automation_trigger_info>",
        &format!("<timestamp>{stamp}</timestamp>"),
        "",
        prompt,
    ]
    .join("\n")
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap_or_else(|_| Regex::new("$^").expect("empty regex"))
}

/// `slugifyForBranch(text, max)`.
fn slugify(text: &str, max: usize) -> String {
    static SPACE: LazyLock<Regex> = LazyLock::new(|| regex(r"\s+"));
    static NOT_SLUG: LazyLock<Regex> = LazyLock::new(|| regex(r"[^a-z0-9._/-]"));
    static DOTS: LazyLock<Regex> = LazyLock::new(|| regex(r"\.{2,}"));
    static DASHES: LazyLock<Regex> = LazyLock::new(|| regex(r"-+"));
    static ENDS: LazyLock<Regex> = LazyLock::new(|| regex(r"^[-.]|[-.]+$"));
    static LOCK: LazyLock<Regex> = LazyLock::new(|| regex(r"\.lock$"));
    let lower = text.to_lowercase();
    let s = SPACE.replace_all(crate::js::trim(&lower), "-");
    let s = NOT_SLUG.replace_all(&s, "");
    let s = DOTS.replace_all(&s, ".");
    let s = DASHES.replace_all(&s, "-");
    let s = ENDS.replace_all(&s, "");
    let s = LOCK.replace_all(&s, "");
    // ASCII by now: bytes are UTF-16 units.
    s[..s.len().min(max)]
        .trim_end_matches(['-', '.'])
        .to_owned()
}

/// `sanitizeSegment(text, 50)`, lower-cased.
fn sanitize_segment(text: &str) -> String {
    static SPACE: LazyLock<Regex> = LazyLock::new(|| regex(r"\s+"));
    static NOT_ALLOWED: LazyLock<Regex> = LazyLock::new(|| regex(r"[^a-z0-9._+@-]"));
    static DOTS: LazyLock<Regex> = LazyLock::new(|| regex(r"\.{2,}"));
    static DASHES: LazyLock<Regex> = LazyLock::new(|| regex(r"-+"));
    static LEAD: LazyLock<Regex> = LazyLock::new(|| regex(r"^[-.]+"));
    static TRAIL: LazyLock<Regex> = LazyLock::new(|| regex(r"(?:[-.]|\.lock)+$"));
    let lower = text.to_lowercase();
    let s = SPACE.replace_all(crate::js::trim(&lower), "-");
    let s = NOT_ALLOWED.replace_all(&s, "");
    let s = DOTS.replace_all(&s, ".");
    let s = DASHES.replace_all(&s, "-");
    let s = LEAD.replace_all(&s, "");
    TRAIL.replace_all(&s[..s.len().min(50)], "").into_owned()
}

/// `automationBranchName`: `<slug>-YYYY-MM-DD-HH-mm-ss`, as a git branch of at most 60.
pub(crate) fn branch_name(name: &str, now: i64) -> String {
    static TRUNCATED_END: LazyLock<Regex> = LazyLock::new(|| regex(r"(?:[./]|\.lock)+$"));
    let stamp: String = crate::js::iso_string(now)[..19]
        .chars()
        .map(|c| if c == 'T' || c == ':' { '-' } else { c })
        .collect();
    let slug = slugify(name, 30);
    let candidate = if slug.is_empty() {
        format!("automation-{stamp}")
    } else {
        format!("{slug}-{stamp}")
    };
    let sanitized = candidate
        .split('/')
        .map(sanitize_segment)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("/");
    let truncated = &sanitized[..sanitized.len().min(60)];
    TRUNCATED_END.replace_all(truncated, "").trim().to_owned()
}

fn classify(error: &CallError) -> Option<&'static str> {
    if error.message.contains("No host agent config matching") {
        Some("agent_not_found")
    } else if error.status == 404 && error.message.contains("not found") {
        Some("workspace_not_found")
    } else {
        None
    }
}

/// Runs a store step; a database failure reads as a failed call.
async fn step<T: Send + 'static>(
    env: &Env,
    write: impl FnOnce(&rusqlite::Connection) -> store::Result<T> + Send + 'static,
) -> Result<T, CallError> {
    super::with_db(env.db.clone(), true, write)
        .await
        .map_err(|e| CallError {
            status: 0,
            code: None,
            message: format!("{e:?}"),
        })
}

struct Session {
    kind: &'static str,
    session_id: String,
    terminal_id: Option<String>,
}

fn id_at(value: &Value, pointer: &str) -> Result<String, CallError> {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| CallError {
            status: 0,
            code: None,
            message: format!("the host answered no {pointer}"),
        })
}

async fn create_workspace(
    env: &Env,
    host: &dyn HostCaller,
    automation: &Automation,
) -> Result<String, CallError> {
    let name = crate::js::slice_utf16(&automation.name, 100);
    let mut input = json!({ "name": name });
    let created = match &automation.v2_project_id {
        None => {
            if !automation.tags.is_empty() {
                input["tags"] = json!(automation.tags);
            }
            host.call("workspaces.createSession", true, input).await?
        }
        Some(project) => {
            input = json!({
                "projectId": project,
                "name": name,
                "branch": branch_name(&automation.name, (env.now)()),
            });
            if !automation.tags.is_empty() {
                input["tags"] = json!(automation.tags);
            }
            host.call("workspaces.create", true, input).await?
        }
    };
    id_at(&created, "/workspace/id")
}

async fn start_agent(
    env: &Env,
    host: &dyn HostCaller,
    workspace_id: &str,
    agent: &str,
    prompt: &str,
    previous: Option<&(Option<String>, Option<String>)>,
) -> Result<Session, CallError> {
    let continue_terminal = previous.and_then(|p| p.1.clone());
    let agents_run = |surface: Option<&str>| {
        let mut input = json!({ "workspaceId": workspace_id, "agent": agent, "prompt": prompt });
        if let Some(id) = &continue_terminal {
            input["continueTerminalId"] = json!(id);
        }
        if let Some(surface) = surface {
            input["surface"] = json!(surface);
        }
        async move {
            let output = host.call("agents.run", true, input).await?;
            let terminal = id_at(&output, "/sessionId")?;
            Ok(match output.get("chatSessionId").and_then(Value::as_str) {
                Some(chat) if !chat.is_empty() => Session {
                    kind: "chat",
                    session_id: chat.to_owned(),
                    terminal_id: Some(terminal),
                },
                _ => Session {
                    kind: "terminal",
                    session_id: terminal,
                    terminal_id: None,
                },
            })
        }
    };
    if !env.chat_enabled {
        return agents_run(None).await;
    }
    let capabilities = host
        .call("sessions.capabilities", false, json!({ "agent": agent }))
        .await?;
    if capabilities.get("supported").and_then(Value::as_bool) != Some(true) {
        return agents_run(None).await;
    }
    let continue_session = previous.and_then(|p| p.0.clone());
    if continue_session.is_none() && continue_terminal.is_some() {
        return agents_run(Some("chat")).await;
    }
    let mut input = json!({ "workspaceId": workspace_id, "agent": agent, "prompt": prompt });
    if let Some(id) = &continue_session {
        input["continueSessionId"] = json!(id);
    }
    let created = host.call("sessions.create", true, input).await?;
    let session_id = id_at(&created, "/sessionId")?;
    if let Err(error) = host
        .call(
            "panes.newTab",
            true,
            json!({ "workspaceId": workspace_id, "sessionId": session_id }),
        )
        .await
    {
        eprintln!(
            "[automations] could not open the chat tab: {}",
            error.message
        );
    }
    Ok(Session {
        kind: "chat",
        session_id,
        terminal_id: created
            .get("terminalId")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

async fn record(
    env: &Env,
    automation: &Automation,
    cause: &Cause,
    status: &'static str,
    error: Option<&str>,
    error_code: Option<&'static str>,
) -> Result<Option<String>, CallError> {
    let (id, title, trigger, host_id) = (
        automation.id.clone(),
        automation.name.clone(),
        cause.trigger_id.clone(),
        env.host_id.clone(),
    );
    let (scheduled_for, error, now) = (cause.scheduled_for, error.map(str::to_owned), (env.now)());
    let started = step(env, move |conn| {
        store::start_run(
            conn,
            &RunStart {
                automation_id: &id,
                title: &title,
                trigger_id: trigger.as_deref(),
                scheduled_for: Some(scheduled_for),
                host_id: Some(&host_id),
                status,
                error: error.as_deref(),
                error_code,
            },
            now,
        )
    })
    .await?;
    if started.is_some() {
        (env.runs_changed)();
    }
    Ok(started)
}

async fn fail(
    env: &Env,
    automation: &Automation,
    cause: &Cause,
    status: &'static str,
    error: &str,
    error_code: &'static str,
) -> Outcome {
    let run_id = record(
        env,
        automation,
        cause,
        status,
        Some(error),
        Some(error_code),
    )
    .await
    .ok()
    .flatten();
    Outcome::Failed {
        status,
        run_id,
        error: error.to_owned(),
        error_code: Some(error_code),
    }
}

/// `recordMissed`: a run that was due while Organon was not running.
pub(crate) async fn record_missed(env: &Env, automation: &Automation, cause: &Cause) -> Outcome {
    fail(
        env,
        automation,
        cause,
        "skipped_offline",
        "Organon was not running when this run was due",
        "host_offline",
    )
    .await
}

async fn settle(env: &Env, run_id: &str, settlement: Settlement) {
    let run_id = run_id.to_owned();
    if let Err(error) = step(env, move |conn| {
        store::finish_run(conn, &run_id, &settlement)
    })
    .await
    {
        eprintln!("[automations] could not settle a run: {}", error.message);
    }
    (env.runs_changed)();
}

/// `dispatch`: records the run, opens or reuses its workspace, starts the agent, settles the run.
pub(crate) async fn dispatch(env: &Env, automation: &Automation, cause: &Cause) -> Outcome {
    if crate::js::trim(&automation.prompt).is_empty() {
        return fail(
            env,
            automation,
            cause,
            "dispatch_failed",
            "automation has no instructions",
            "no_instructions",
        )
        .await;
    }
    let Some(host) = env.host.clone() else {
        return fail(
            env,
            automation,
            cause,
            "skipped_offline",
            "the host service is not running",
            "host_offline",
        )
        .await;
    };
    let run_id = match record(env, automation, cause, "dispatching", None, None).await {
        Ok(Some(id)) => id,
        Ok(None) => return Outcome::Conflict,
        Err(error) => {
            return Outcome::Failed {
                status: "dispatch_failed",
                run_id: None,
                error: format!("dispatch: {}", error.message),
                error_code: None,
            };
        }
    };
    let mut workspace_id: Option<String> = None;
    let started = run(env, host.as_ref(), automation, cause, &mut workspace_id).await;
    match started {
        Ok(session) => {
            let chat = session.kind == "chat";
            settle(
                env,
                &run_id,
                Settlement {
                    status: "dispatched".into(),
                    v2_workspace_id: workspace_id,
                    session_kind: Some(session.kind.into()),
                    chat_session_id: chat.then(|| session.session_id.clone()),
                    terminal_session_id: if chat {
                        session.terminal_id
                    } else {
                        Some(session.session_id)
                    },
                    dispatched_at: Some((env.now)()),
                    ..Settlement::default()
                },
            )
            .await;
            Outcome::Dispatched { run_id }
        }
        Err(error) => {
            let message = format!("dispatch: {}", error.message);
            let error_code = classify(&error);
            settle(
                env,
                &run_id,
                Settlement {
                    status: "dispatch_failed".into(),
                    v2_workspace_id: workspace_id,
                    error: Some(message.clone()),
                    error_code: error_code.map(str::to_owned),
                    ..Settlement::default()
                },
            )
            .await;
            Outcome::Failed {
                status: "dispatch_failed",
                run_id: Some(run_id),
                error: message,
                error_code,
            }
        }
    }
}

async fn fresh_workspace(
    env: &Env,
    host: &dyn HostCaller,
    automation: &Automation,
    workspace_id: &mut Option<String>,
) -> Result<String, CallError> {
    let created = create_workspace(env, host, automation).await?;
    *workspace_id = Some(created.clone());
    if automation.reuse_workspace {
        let (id, pinned, now) = (automation.id.clone(), created.clone(), (env.now)());
        step(env, move |conn| {
            store::set_pinned_workspace(conn, &id, Some(&pinned), now)
        })
        .await?;
    }
    Ok(created)
}

async fn run(
    env: &Env,
    host: &dyn HostCaller,
    automation: &Automation,
    cause: &Cause,
    workspace_id: &mut Option<String>,
) -> Result<Session, CallError> {
    let prompt = prompt_with_context(&automation.prompt, cause, &automation.id, (env.now)());
    let pinned = automation.v2_workspace_id.clone();
    let previous = match (&pinned, automation.continue_agent_session) {
        (Some(pinned), true) => {
            let (id, pinned) = (automation.id.clone(), pinned.clone());
            step(env, move |conn| store::previous_session(conn, &id, &pinned)).await?
        }
        _ => None,
    };
    let workspace = match &pinned {
        Some(pinned) => {
            *workspace_id = Some(pinned.clone());
            pinned.clone()
        }
        None => fresh_workspace(env, host, automation, workspace_id).await?,
    };
    let previous = previous
        .as_ref()
        .filter(|_| pinned.as_deref() == Some(&workspace));
    match start_agent(env, host, &workspace, &automation.agent, &prompt, previous).await {
        Ok(session) => Ok(session),
        Err(error) => {
            let gone = pinned
                .as_deref()
                .is_some_and(|p| error.status == 404 && error.message.contains(p));
            if !gone {
                return Err(error);
            }
            // The pinned workspace is gone: a fresh one, pinned again when the automation reuses.
            let (id, now) = (automation.id.clone(), (env.now)());
            step(env, move |conn| {
                store::set_pinned_workspace(conn, &id, None, now)
            })
            .await?;
            let fresh = fresh_workspace(env, host, automation, workspace_id).await?;
            start_agent(env, host, &fresh, &automation.agent, &prompt, None).await
        }
    }
}
