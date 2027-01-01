//! The `automation.*` procedures (phase 29, D-134), which the desktop's main process answered
//! from `local.db` (main/lib/automations/automation-procedures.ts) until this host took them
//! over. The desktop's local API forwards them here, so the renderer and the CLI call the same
//! names with the same inputs and get the same answers. Only callers on this machine are served.

pub(crate) mod dispatcher;
pub(crate) mod schedule;
pub(crate) mod scheduler;
pub(crate) mod store;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use serde_json::{Map, Value, json};

use super::{Answer, Caller, Ctx};
use crate::trpc::{Call, Output};
use dispatcher::{Cause, Outcome};
use store::{Automation, Draft, Fields, Identity, StoreError};

const QUERIES: [&str; 10] = [
    "automation.list",
    "automation.get",
    "automation.getPrompt",
    "automation.listRuns",
    "automation.listOrgRuns",
    "automation.latestRuns",
    "automation.orgRunStats",
    "automation.runPayload",
    "automation.versions.list",
    "automation.versions.getContent",
];

/// The desktop's signals for the scheduler: the resource guard's hold, and the Mac's wake.
const SCHEDULER: [&str; 2] = ["automationScheduler.setHeld", "automationScheduler.wake"];

const MUTATIONS: [&str; 12] = [
    "automation.create",
    "automation.update",
    "automation.setPrompt",
    "automation.setGroup",
    "automation.setEnabled",
    "automation.delete",
    "automation.archive",
    "automation.unarchive",
    "automation.deleteArchived",
    "automation.runNow",
    "automation.validateRrule",
    "automation.versions.restore",
];

pub(super) fn answers(path: &str) -> bool {
    QUERIES.contains(&path) || is_mutation(path)
}

pub(super) fn is_mutation(path: &str) -> bool {
    MUTATIONS.contains(&path) || SCHEDULER.contains(&path)
}

/// What the automations keep for one host run: where this host answers, for the dispatcher, and
/// the scheduler.
#[derive(Default)]
pub(crate) struct Shared {
    endpoint: OnceLock<(u16, String)>,
    scheduler: scheduler::Scheduler,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Shared")
    }
}

impl Shared {
    /// This host answers at `127.0.0.1:port` with `secret`.
    pub(crate) fn serve_at(&self, port: u16, secret: String) {
        let _ = self.endpoint.set((port, secret));
    }

    fn host(&self) -> Option<Arc<dyn dispatcher::HostCaller>> {
        let (port, secret) = self.endpoint.get()?.clone();
        Some(Arc::new(dispatcher::Loopback { port, secret }))
    }
}

/// The dispatcher's view of this host now: its endpoint, the chat setting, and a nudge to the
/// desktop's windows after each run change.
async fn dispatch_env(ctx: &Ctx, db: PathBuf) -> dispatcher::Env {
    let nudge = ctx.clone();
    dispatcher::Env {
        db,
        host: ctx.automations.host(),
        host_id: ctx.host_id().to_owned(),
        chat_enabled: super::host_info::experimental_chat(ctx).await,
        now: Arc::new(now),
        runs_changed: Arc::new(move || {
            let ctx = nudge.clone();
            tokio::spawn(async move { super::host_info::nudge_automation_runs(&ctx).await });
        }),
    }
}

/// Runs the scheduler for as long as this host runs, once its database is migrated.
pub(crate) async fn run_scheduler(ctx: Ctx) {
    let Some(db) = ctx.db_path.clone() else {
        return;
    };
    ctx.database_ready().await;
    let shared = ctx.automations.clone();
    shared
        .scheduler
        .run(&db, now, || dispatch_env(&ctx, db.clone()))
        .await;
}

pub(crate) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
}

/// Runs `f` in one transaction on `host.db` off the async threads: committed when it answers
/// `Ok`, rolled back otherwise. `write` takes the write lock at the start.
pub(crate) async fn with_db<T: Send + 'static>(
    db: PathBuf,
    write: bool,
    f: impl FnOnce(&rusqlite::Connection) -> store::Result<T> + Send + 'static,
) -> store::Result<T> {
    tokio::task::spawn_blocking(move || {
        let mut conn =
            crate::db::open_read_write(&db).map_err(|e| StoreError::Db(format!("{e:#}")))?;
        let tx = conn.transaction_with_behavior(if write {
            rusqlite::TransactionBehavior::Immediate
        } else {
            rusqlite::TransactionBehavior::Deferred
        })?;
        let value = f(&tx)?;
        tx.commit()?;
        Ok(value)
    })
    .await
    .map_err(|e| StoreError::Db(e.to_string()))?
}

/// A failed call: the tRPC code, the message, and the run's error code the renderer shows.
#[derive(Debug, PartialEq)]
pub(crate) struct Fail {
    pub code: &'static str,
    pub message: String,
    pub automation_error_code: Option<&'static str>,
}

fn bad(message: impl Into<String>) -> Fail {
    Fail {
        code: "BAD_REQUEST",
        message: message.into(),
        automation_error_code: None,
    }
}

fn precondition(message: &str, automation_error_code: Option<&'static str>) -> Fail {
    Fail {
        code: "PRECONDITION_FAILED",
        message: message.into(),
        automation_error_code,
    }
}

impl From<StoreError> for Fail {
    fn from(error: StoreError) -> Self {
        let (code, message) = match error {
            StoreError::NotFound(m) => ("NOT_FOUND", m.to_owned()),
            StoreError::BadRequest(m) => ("BAD_REQUEST", m),
            StoreError::Precondition(m) => ("PRECONDITION_FAILED", m),
            StoreError::Db(m) => {
                eprintln!("[automations] database error: {m}");
                ("INTERNAL_SERVER_ERROR", "Internal server error".to_owned())
            }
        };
        Self {
            code,
            message,
            automation_error_code: None,
        }
    }
}

/// What a procedure reads: the database, the clock, the local user (only the procedures that
/// write as them or name them) and the dispatcher's view of this host (only `runNow`).
pub(crate) struct Env {
    pub db: PathBuf,
    pub now: i64,
    pub identity: Option<Identity>,
    pub user_name: String,
    pub dispatch: Option<dispatcher::Env>,
}

/// The procedures that need the local user.
fn needs_user(path: &str) -> bool {
    matches!(
        path,
        "automation.create"
            | "automation.update"
            | "automation.setPrompt"
            | "automation.versions.restore"
            | "automation.versions.list"
            | "automation.listOrgRuns"
    )
}

/// `automationScheduler.*`: only the desktop on this machine sends them.
fn signal(ctx: &Ctx, path: &str, input: &Value) -> Result<Output, Fail> {
    let scheduler = &ctx.automations.scheduler;
    if path == "automationScheduler.wake" {
        scheduler.wake();
    } else {
        match input.get("held").and_then(Value::as_bool) {
            Some(true) => scheduler.hold(now()),
            Some(false) => scheduler.release(now()),
            None => return Err(bad("Invalid input: expected boolean at held")),
        }
    }
    Ok(ok())
}

pub(super) async fn run(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    let path = call.path.clone();
    // The desktop's hold and wake do not wait for the database.
    let answer = if SCHEDULER.contains(&path.as_str()) {
        local_only(&caller).and_then(|()| signal(&ctx, &path, &input(&call)))
    } else {
        match env(&ctx, &caller, &path).await {
            Ok(env) => handle(&env, &path, input(&call)).await,
            Err(fail) => Err(fail),
        }
    };
    match answer {
        Ok(output) => Answer::Value(output),
        Err(fail) => {
            let (mut shape, meta) = crate::trpc::procedure_error(fail.code, &fail.message, &path);
            if let Some(code) = fail.automation_error_code {
                shape["data"]["automationErrorCode"] = json!(code);
            }
            Answer::Error(shape, meta)
        }
    }
}

fn local_only(caller: &Caller) -> Result<(), Fail> {
    if caller.relayed {
        return Err(Fail {
            code: "FORBIDDEN",
            message: "Automations are only served to callers on this machine.".into(),
            automation_error_code: None,
        });
    }
    Ok(())
}

async fn env(ctx: &Ctx, caller: &Caller, path: &str) -> Result<Env, Fail> {
    local_only(caller)?;
    // The move from local.db runs before the database is marked ready.
    ctx.database_ready().await;
    let db = ctx.db_path.clone().ok_or_else(|| bad("No host database"))?;
    let organization_id = ctx.organization_id.clone().unwrap_or_default();
    let mut env = Env {
        db: db.clone(),
        now: now(),
        identity: None,
        user_name: String::new(),
        dispatch: None,
    };
    if needs_user(path) {
        let (user_id, name) = super::host_info::local_user(ctx)
            .await
            .ok_or_else(|| Fail {
                code: "UNAUTHORIZED",
                message: "The local user could not be read from the local API.".into(),
                automation_error_code: None,
            })?;
        env.identity = Some(Identity {
            organization_id,
            user_id,
        });
        env.user_name = name;
    }
    if path == "automation.runNow" {
        env.dispatch = Some(dispatch_env(ctx, db).await);
    }
    Ok(env)
}

/// The input as zod sees it: superjson's `undefined` annotations drop their key. A `Date` stays
/// its ISO string, which `z.coerce.date()` reads as the same date.
fn input(call: &Call) -> Value {
    let mut value = call.input_json().cloned().unwrap_or(Value::Null);
    let annotations = call
        .input
        .as_ref()
        .and_then(|i| i.pointer("/meta/values"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (path, kind) in annotations {
        if kind != json!(["undefined"]) {
            continue;
        }
        if path.is_empty() {
            value = Value::Null;
            continue;
        }
        let parts: Vec<&str> = path.split('.').collect();
        let Some((last, parents)) = parts.split_last() else {
            continue;
        };
        let mut at = Some(&mut value);
        for part in parents {
            at = at.and_then(|v| match v {
                Value::Object(map) => map.get_mut(*part),
                Value::Array(items) => part.parse::<usize>().ok().and_then(|i| items.get_mut(i)),
                _ => None,
            });
        }
        if let Some(Value::Object(map)) = at {
            map.remove(*last);
        }
    }
    value
}

/// zod's `.length` counts UTF-16 units.
fn units(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

fn object(input: &Value) -> Result<&Map<String, Value>, Fail> {
    input
        .as_object()
        .ok_or_else(|| bad("Invalid input: expected object"))
}

fn string<'a>(
    map: &'a Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
) -> Result<&'a str, Fail> {
    let text = map
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| bad(format!("Invalid input: expected string at {key}")))?;
    let n = units(text);
    if n < min {
        return Err(bad(format!(
            "Too small: expected {key} to have >={min} characters"
        )));
    }
    if n > max {
        return Err(bad(format!(
            "Too big: expected {key} to have <={max} characters"
        )));
    }
    Ok(text)
}

fn id<'a>(map: &'a Map<String, Value>, key: &str) -> Result<&'a str, Fail> {
    string(map, key, 1, usize::MAX)
}

/// An optional key: absent or `undefined` is `None`.
fn optional<'a>(map: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    map.get(key)
}

/// `.nullish()` of a string field: `None` absent, `Some(None)` null.
fn nullish_string(
    map: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
) -> Result<Option<Option<String>>, Fail> {
    match optional(map, key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(_) => Ok(Some(Some(string(map, key, min, max)?.to_owned()))),
    }
}

fn optional_bool(map: &Map<String, Value>, key: &str) -> Result<Option<bool>, Fail> {
    match optional(map, key) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(bad(format!("Invalid input: expected boolean at {key}"))),
    }
}

/// `z.number().int().min(lo).max(hi).default(default)`.
fn int(map: &Map<String, Value>, key: &str, lo: i64, hi: i64, default: i64) -> Result<i64, Fail> {
    let Some(value) = optional(map, key) else {
        return Ok(default);
    };
    let n = value
        .as_f64()
        .filter(|n| n.fract() == 0.0)
        .ok_or_else(|| bad(format!("Invalid input: expected int at {key}")))?;
    if n < lo as f64 || n > hi as f64 {
        return Err(bad(format!("{key} must be between {lo} and {hi}")));
    }
    Ok(n as i64)
}

/// `z.coerce.date()`: a date string or a number of milliseconds.
fn date(value: &Value) -> Result<i64, Fail> {
    match value {
        Value::String(text) => crate::js::parse_iso(text),
        Value::Number(n) => n.as_f64().filter(|n| n.is_finite()).map(|n| n as i64),
        _ => None,
    }
    .ok_or_else(|| bad("Invalid input: expected date, received Date"))
}

fn iana(map: &Map<String, Value>, key: &str) -> Result<String, Fail> {
    let zone = string(map, key, 1, usize::MAX)?;
    schedule::zone(zone)
        .map(|_| zone.to_owned())
        .ok_or_else(|| bad("Invalid IANA timezone name"))
}

/// `automationGroupInputSchema`: trimmed, inner spaces collapsed, empty as null, at most 64.
fn group(value: &Value) -> Result<Option<String>, Fail> {
    let Some(text) = value.as_str() else {
        return match value {
            Value::Null => Ok(None),
            _ => Err(bad("Invalid input: expected string at group")),
        };
    };
    let normalized = crate::js::trim(text)
        .split(crate::js::is_space)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if normalized.is_empty() {
        return Ok(None);
    }
    if units(&normalized) > 64 {
        return Err(bad("Too big: expected group to have <=64 characters"));
    }
    Ok(Some(normalized))
}

/// `draftTriggerSchema`: the config's four schedule fields are kept; any other kind reaches the
/// store, which refuses it as the original did.
fn drafts(value: &Value) -> Result<Vec<Draft>, Fail> {
    let items = value
        .as_array()
        .ok_or_else(|| bad("Invalid input: expected array at triggers"))?;
    if items.len() > 25 {
        return Err(bad("Too big: expected triggers to have <=25 items"));
    }
    items
        .iter()
        .map(|item| {
            let map = object(item)?;
            let draft_id = match optional(map, "id") {
                None => None,
                Some(Value::String(id)) if super::config::is_uuid(id) => Some(id.clone()),
                Some(_) => return Err(bad("Invalid UUID")),
            };
            let config = map.get("config").and_then(Value::as_object).ok_or_else(|| bad("Invalid input"))?;
            let config = if config.get("kind") == Some(&json!("schedule")) {
                let rrule = string(config, "rrule", 1, 500)?;
                let dtstart = string(config, "dtstart", 1, usize::MAX)?;
                if !dtstart.ends_with('Z') || crate::js::parse_iso(dtstart).is_none() {
                    return Err(bad("Invalid ISO datetime"));
                }
                let timezone = string(config, "timezone", 1, usize::MAX)?;
                json!({ "kind": "schedule", "rrule": rrule, "dtstart": dtstart, "timezone": timezone })
            } else {
                Value::Object(config.clone())
            };
            Ok(Draft { id: draft_id, config })
        })
        .collect()
}

/// The fields of `automationFields` the store writes, plus the schedule shorthand.
struct Parsed {
    fields: Fields,
    rrule: Option<String>,
    dtstart: Option<i64>,
    timezone: Option<String>,
}

fn parse_fields(map: &Map<String, Value>, partial: bool) -> Result<Parsed, Fail> {
    let required = |key: &str, min: usize, max: usize| -> Result<Option<String>, Fail> {
        if partial && !map.contains_key(key) {
            return Ok(None);
        }
        Ok(Some(string(map, key, min, max)?.to_owned()))
    };
    let mut fields = Fields {
        name: required("name", 1, 200)?,
        prompt: required("prompt", 0, 100_000)?,
        agent: required("agent", 1, 200)?,
        target_host_id: nullish_string(map, "targetHostId", 1, usize::MAX)?,
        v2_project_id: nullish_string(map, "v2ProjectId", 1, usize::MAX)?,
        v2_workspace_id: nullish_string(map, "v2WorkspaceId", 1, usize::MAX)?,
        continue_agent_session: optional_bool(map, "continueAgentSession")?,
        reuse_workspace: optional_bool(map, "reuseWorkspace")?,
        ..Fields::default()
    };
    // Accepted so older forms still save, and ignored.
    for key in ["cloudWorkspaceId", "environmentId"] {
        nullish_string(map, key, 1, usize::MAX)?;
    }
    nullish_string(map, "machineSize", 0, usize::MAX)?;
    if let Some(tags) = optional(map, "tags") {
        fields.tags = Some(
            super::workspace_update::tags_input(tags)
                .ok_or_else(|| bad("Tags must be 1-64 characters, at most 32"))?,
        );
    }
    if let Some(value) = optional(map, "group") {
        fields.group = Some(group(value)?);
    }
    let rrule = match optional(map, "rrule") {
        None => None,
        Some(_) => Some(string(map, "rrule", 1, 500)?.to_owned()),
    };
    let dtstart = optional(map, "dtstart").map(date).transpose()?;
    let timezone = match optional(map, "timezone") {
        None => None,
        Some(_) => Some(iana(map, "timezone")?),
    };
    if let Some(triggers) = optional(map, "triggers") {
        fields.triggers = Some(drafts(triggers)?);
    }
    Ok(Parsed {
        fields,
        rrule,
        dtstart,
        timezone,
    })
}

fn floor_to_minute(ms: i64) -> i64 {
    ms.div_euclid(60_000) * 60_000
}

/// `scheduleDrafts`: the trigger set, or the one schedule `rrule` names.
fn schedule_drafts(parsed: &mut Parsed, keep_id: Option<String>, now: i64) -> Option<Vec<Draft>> {
    if let Some(triggers) = parsed.fields.triggers.take() {
        return Some(triggers);
    }
    let rrule = parsed.rrule.clone()?;
    Some(vec![Draft {
        id: keep_id,
        config: json!({
            "kind": "schedule",
            "rrule": rrule,
            // Without a start, runs would inherit the seconds of the moment it was saved.
            "dtstart": crate::js::iso_string(parsed.dtstart.unwrap_or_else(|| floor_to_minute(now))),
            "timezone": parsed.timezone.clone().unwrap_or_else(|| "UTC".into()),
        }),
    }])
}

/// superjson's `Date` annotations for the answer, by path from its root.
#[derive(Default)]
struct Dates(BTreeMap<String, Value>);

impl Dates {
    fn at(&mut self, path: &str, ms: Option<i64>) -> Value {
        match ms {
            Some(ms) => {
                self.0.insert(path.to_owned(), json!(["Date"]));
                json!(crate::js::iso_string(ms))
            }
            None => Value::Null,
        }
    }

    fn output(self, json: Value) -> Output {
        Output::Value { json, meta: self.0 }
    }
}

fn join(prefix: &str, key: &str) -> String {
    if prefix.is_empty() {
        key.to_owned()
    } else {
        format!("{prefix}.{key}")
    }
}

/// `withSchedule`: the automation as the cloud API returned it, prompt left out.
fn with_schedule(record: &Automation, dates: &mut Dates, prefix: &str) -> Map<String, Value> {
    let schedule = record.schedule();
    let mut out = Map::new();
    let mut put = |key: &str, value: Value| {
        out.insert(key.to_owned(), value);
    };
    put("id", json!(record.id));
    put("organizationId", json!(record.organization_id));
    put("ownerUserId", json!(record.owner_user_id));
    put("name", json!(record.name));
    put("agent", json!(record.agent));
    put("targetHostId", json!(record.target_host_id));
    put("v2ProjectId", json!(record.v2_project_id));
    put("v2WorkspaceId", json!(record.v2_workspace_id));
    put("cloudWorkspaceId", Value::Null);
    put("environmentId", Value::Null);
    put("tags", json!(record.tags));
    put("group", json!(record.group));
    put("continueAgentSession", json!(record.continue_agent_session));
    put("reuseWorkspace", json!(record.reuse_workspace));
    put("machineSize", Value::Null);
    put("enabled", json!(record.enabled));
    put(
        "archivedAt",
        dates.at(&join(prefix, "archivedAt"), record.archived_at),
    );
    put(
        "createdAt",
        dates.at(&join(prefix, "createdAt"), Some(record.created_at)),
    );
    put(
        "updatedAt",
        dates.at(&join(prefix, "updatedAt"), Some(record.updated_at)),
    );
    put("rrule", json!(schedule.rrule));
    put(
        "dtstart",
        dates.at(&join(prefix, "dtstart"), schedule.dtstart),
    );
    put("timezone", json!(schedule.timezone));
    put(
        "nextRunAt",
        dates.at(&join(prefix, "nextRunAt"), schedule.next_run_at),
    );
    put("triggerCount", json!(record.triggers.len()));
    put(
        "scheduleText",
        json!(schedule.rrule.map(schedule::describe).unwrap_or_default()),
    );
    out
}

fn with_prompt(record: &Automation) -> Output {
    let mut dates = Dates::default();
    let mut out = with_schedule(record, &mut dates, "");
    out.insert("prompt".into(), json!(record.prompt));
    dates.output(Value::Object(out))
}

fn version_json(
    version: &store::PromptVersion,
    dates: &mut Dates,
    prefix: &str,
) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("id".into(), json!(version.id));
    out.insert("automationId".into(), json!(version.automation_id));
    out.insert("authorUserId".into(), json!(version.author_user_id));
    out.insert("source".into(), json!(version.source));
    out.insert("contentHash".into(), json!(version.content_hash));
    out.insert(
        "restoredFromVersionId".into(),
        json!(version.restored_from_version_id),
    );
    out.insert(
        "startedAt".into(),
        dates.at(&join(prefix, "startedAt"), Some(version.started_at)),
    );
    out.insert(
        "updatedAt".into(),
        dates.at(&join(prefix, "updatedAt"), Some(version.updated_at)),
    );
    out
}

fn run_json(run: &store::Run, dates: &mut Dates, prefix: &str) -> Map<String, Value> {
    let mut out = Map::new();
    let mut put = |key: &str, value: Value| {
        out.insert(key.to_owned(), value);
    };
    put("id", json!(run.id));
    put("automationId", json!(run.automation_id));
    put("automationName", json!(run.automation_name));
    put("ownerUserId", json!(run.owner_user_id));
    put("title", json!(run.title));
    put("status", json!(run.status));
    put("error", json!(run.error));
    put("errorCode", json!(run.error_code));
    put(
        "createdAt",
        dates.at(&join(prefix, "createdAt"), Some(run.created_at)),
    );
    put(
        "scheduledFor",
        dates.at(&join(prefix, "scheduledFor"), run.scheduled_for),
    );
    put(
        "dispatchedAt",
        dates.at(&join(prefix, "dispatchedAt"), run.dispatched_at),
    );
    put("hostId", json!(run.host_id));
    put("triggerKind", json!(run.trigger_kind));
    put("v2WorkspaceId", json!(run.v2_workspace_id));
    put("sessionKind", json!(run.session_kind));
    put("chatSessionId", json!(run.chat_session_id));
    put("terminalSessionId", json!(run.terminal_session_id));
    out
}

fn ok() -> Output {
    Output::json(json!({ "ok": true }))
}

fn identity(env: &Env) -> Result<Identity, Fail> {
    env.identity.clone().ok_or_else(|| Fail {
        code: "UNAUTHORIZED",
        message: "No local user".into(),
        automation_error_code: None,
    })
}

async fn db<T: Send + 'static>(
    env: &Env,
    write: bool,
    f: impl FnOnce(&rusqlite::Connection) -> store::Result<T> + Send + 'static,
) -> Result<T, Fail> {
    Ok(with_db(env.db.clone(), write, f).await?)
}

fn by_id(input: &Value) -> Result<String, Fail> {
    Ok(id(object(input)?, "id")?.to_owned())
}

/// One procedure, from its input to its answer.
pub(crate) async fn handle(env: &Env, path: &str, input: Value) -> Result<Output, Fail> {
    let now = env.now;
    match path {
        "automation.list" => {
            let (name, archived) = match &input {
                Value::Null => (None, false),
                other => {
                    let map = object(other)?;
                    let name = match optional(map, "name") {
                        None => None,
                        Some(Value::String(n)) if !crate::js::trim(n).is_empty() => {
                            Some(crate::js::trim(n).to_owned())
                        }
                        Some(_) => {
                            return Err(bad("Too small: expected name to have >=1 characters"));
                        }
                    };
                    (name, optional_bool(map, "archived")?.unwrap_or(false))
                }
            };
            let rows = db(env, false, move |c| {
                if let Some(error) = crate::automations_import::failure(c)? {
                    return Err(StoreError::Precondition(format!(
                        "Automations could not be moved from local.db: {error}. They are still \
                         there; Organon tries again at the next start."
                    )));
                }
                store::list(c, name.as_deref(), archived)
            })
            .await?;
            let mut dates = Dates::default();
            let list: Vec<Value> = rows
                .iter()
                .enumerate()
                .map(|(i, row)| Value::Object(with_schedule(row, &mut dates, &i.to_string())))
                .collect();
            Ok(dates.output(Value::Array(list)))
        }
        "automation.get" => {
            let id = by_id(&input)?;
            let record = db(env, false, move |c| store::get(c, &id)).await?;
            let mut dates = Dates::default();
            let mut out = with_schedule(&record, &mut dates, "");
            let triggers: Vec<Value> = record
                .triggers
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    json!({
                        "id": t.id,
                        "kind": "schedule",
                        "config": t.config,
                        "nextRunAt": dates.at(&format!("triggers.{i}.nextRunAt"), t.next_run_at),
                        "connectionId": null,
                        "secretPrefix": null,
                        "secretRotatedAt": null,
                    })
                })
                .collect();
            out.insert("triggers".into(), Value::Array(triggers));
            Ok(dates.output(Value::Object(out)))
        }
        "automation.getPrompt" => {
            let id = by_id(&input)?;
            let key = id.clone();
            let record = db(env, false, move |c| store::get(c, &key)).await?;
            Ok(Output::json(json!({ "id": id, "prompt": record.prompt })))
        }
        "automation.create" => {
            let mut parsed = parse_fields(object(&input)?, false)?;
            if parsed.fields.triggers.is_none() && parsed.rrule.is_none() {
                return Err(bad("Provide either a trigger set or a schedule"));
            }
            if parsed.rrule.is_some() && parsed.timezone.is_none() {
                return Err(bad("A schedule needs a timezone"));
            }
            let who = identity(env)?;
            let triggers = schedule_drafts(&mut parsed, None, now).unwrap_or_default();
            let fields = Fields {
                triggers: Some(triggers),
                ..parsed.fields
            };
            let record = db(env, true, move |c| store::create(c, &who, fields, now)).await?;
            Ok(with_prompt(&record))
        }
        "automation.update" => {
            let map = object(&input)?;
            let id = id(map, "id")?.to_owned();
            let mut parsed = parse_fields(map, true)?;
            let who = identity(env)?;
            let wants_keep = parsed.rrule.is_some() && parsed.fields.triggers.is_none();
            let record = db(env, true, move |c| {
                let keep_id = if wants_keep {
                    store::get(c, &id)?.triggers.first().map(|t| t.id.clone())
                } else {
                    None
                };
                let triggers = schedule_drafts(&mut parsed, keep_id, now);
                let fields = Fields {
                    triggers,
                    ..parsed.fields
                };
                store::update(c, &who, &id, fields, now)
            })
            .await?;
            Ok(with_prompt(&record))
        }
        "automation.setPrompt" => {
            let map = object(&input)?;
            let (id, prompt) = (
                id(map, "id")?.to_owned(),
                string(map, "prompt", 0, 100_000)?.to_owned(),
            );
            let who = identity(env)?;
            let record = db(env, true, move |c| {
                store::set_prompt(c, &who, &id, &prompt, now)
            })
            .await?;
            Ok(with_prompt(&record))
        }
        "automation.setGroup" => {
            let map = object(&input)?;
            let id = id(map, "id")?.to_owned();
            let value = map
                .get("group")
                .ok_or_else(|| bad("Invalid input: expected string at group"))?;
            let group = group(value)?;
            let key = id.clone();
            let resolved = db(env, true, move |c| store::set_group(c, &key, group, now)).await?;
            Ok(Output::json(json!({ "id": id, "group": resolved })))
        }
        "automation.setEnabled" => {
            let map = object(&input)?;
            let id = id(map, "id")?.to_owned();
            let enabled = optional_bool(map, "enabled")?
                .ok_or_else(|| bad("Invalid input: expected boolean at enabled"))?;
            let record = db(env, true, move |c| store::set_enabled(c, &id, enabled, now)).await?;
            Ok(with_prompt(&record))
        }
        // Released clients call `delete` to archive, as in the cloud.
        "automation.delete" | "automation.archive" => {
            let id = by_id(&input)?;
            db(env, true, move |c| store::archive(c, &id, now)).await?;
            Ok(ok())
        }
        "automation.unarchive" => {
            let id = by_id(&input)?;
            db(env, true, move |c| store::unarchive(c, &id, now)).await?;
            Ok(ok())
        }
        "automation.deleteArchived" => {
            let id = by_id(&input)?;
            db(env, true, move |c| store::delete_archived(c, &id)).await?;
            Ok(ok())
        }
        "automation.runNow" => run_now(env, by_id(&input)?).await,
        "automation.listRuns" => {
            let map = object(&input)?;
            let automation = id(map, "automationId")?.to_owned();
            let limit = int(map, "limit", 1, 100, 20)?;
            let runs = db(env, false, move |c| {
                store::get(c, &automation)?;
                store::list_runs(
                    c,
                    &store::RunQuery {
                        automation_id: Some(&automation),
                        status: "all",
                        limit,
                        ..store::RunQuery::default()
                    },
                )
            })
            .await?;
            let mut dates = Dates::default();
            let list: Vec<Value> = runs
                .iter()
                .enumerate()
                .map(|(i, run)| {
                    let mut out = run_json(run, &mut dates, &i.to_string());
                    out.insert("cloudWorkspaceId".into(), Value::Null);
                    out.insert("eventId".into(), Value::Null);
                    Value::Object(out)
                })
                .collect();
            Ok(dates.output(Value::Array(list)))
        }
        "automation.listOrgRuns" => list_org_runs(env, &input).await,
        "automation.latestRuns" => {
            let runs = db(env, false, store::latest_runs).await?;
            let mut dates = Dates::default();
            let list: Vec<Value> = runs
                .iter()
                .enumerate()
                .map(|(i, run)| {
                    json!({
                        "automationId": run.automation_id,
                        "status": run.status,
                        "createdAt": dates.at(&format!("{i}.createdAt"), Some(run.created_at)),
                        "v2WorkspaceId": run.v2_workspace_id,
                        "sessionKind": run.session_kind,
                        "chatSessionId": run.chat_session_id,
                        "terminalSessionId": run.terminal_session_id,
                        "ownerUserId": run.owner_user_id,
                        "cloudWorkspaceId": null,
                    })
                })
                .collect();
            Ok(dates.output(Value::Array(list)))
        }
        "automation.orgRunStats" => {
            let stats = db(env, false, move |c| store::run_stats(c, now)).await?;
            Ok(Output::json(json!({
                "succeeded": stats.succeeded,
                "failed": stats.failed,
                "missed": stats.missed,
                "buckets": stats.buckets,
            })))
        }
        // Only event triggers stored a payload; a schedule run has none.
        "automation.runPayload" => {
            let map = object(&input)?;
            match map.get("runId").and_then(Value::as_str) {
                Some(run) if super::config::is_uuid(run) => {}
                _ => return Err(bad("Invalid UUID")),
            }
            Ok(Output::json(
                json!({ "payload": null, "provider": null, "receivedAt": null }),
            ))
        }
        "automation.validateRrule" => {
            let map = object(&input)?;
            let rrule = string(map, "rrule", 1, 500)?.to_owned();
            let timezone = iana(map, "timezone")?;
            let dtstart = match optional(map, "dtstart") {
                None => floor_to_minute(now),
                Some(value) => date(value)?,
            };
            let next = schedule::next_after(&rrule, dtstart, &timezone, now)
                .map_err(bad)?
                .ok_or_else(|| bad("Recurrence has no future occurrences"))?;
            let runs = schedule::next_n(&rrule, dtstart, &timezone, now, 5).map_err(bad)?;
            let mut dates = Dates::default();
            let runs: Vec<Value> = runs
                .into_iter()
                .enumerate()
                .map(|(i, at)| dates.at(&format!("nextRuns.{i}"), Some(at)))
                .collect();
            let json = json!({
                "rrule": rrule,
                "dtstart": dates.at("dtstart", Some(dtstart)),
                "timezone": timezone,
                "scheduleText": schedule::describe(&rrule),
                "nextRunAt": dates.at("nextRunAt", Some(next)),
                "nextRuns": runs,
            });
            Ok(dates.output(json))
        }
        "automation.versions.list" => {
            let map = object(&input)?;
            let automation = id(map, "automationId")?.to_owned();
            let limit = int(map, "limit", 1, 200, 100)?;
            let versions = db(env, false, move |c| {
                store::list_versions(c, &automation, limit)
            })
            .await?;
            let mut dates = Dates::default();
            let list: Vec<Value> = versions
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let mut out = version_json(v, &mut dates, &i.to_string());
                    out.insert("authorName".into(), json!(env.user_name));
                    out.insert("authorImage".into(), Value::Null);
                    Value::Object(out)
                })
                .collect();
            Ok(dates.output(Value::Array(list)))
        }
        "automation.versions.getContent" => {
            let version = id(object(&input)?, "versionId")?.to_owned();
            let (id, automation_id, content) =
                db(env, false, move |c| store::version_content(c, &version)).await?;
            Ok(Output::json(
                json!({ "id": id, "automationId": automation_id, "content": content }),
            ))
        }
        "automation.versions.restore" => {
            let version = id(object(&input)?, "versionId")?.to_owned();
            let who = identity(env)?;
            let restored = db(env, true, move |c| {
                store::restore_version(c, &who, &version, now)
            })
            .await?;
            let mut dates = Dates::default();
            let out = version_json(&restored, &mut dates, "");
            Ok(dates.output(Value::Object(out)))
        }
        _ => Err(bad(format!(
            "This host does not answer {path} with this input"
        ))),
    }
}

async fn list_org_runs(env: &Env, input: &Value) -> Result<Output, Fail> {
    let empty = Map::new();
    let map = match input {
        Value::Null => &empty,
        other => object(other)?,
    };
    let limit = int(map, "limit", 1, 100, 50)?;
    let automation = match optional(map, "automationId") {
        None => None,
        Some(_) => Some(id(map, "automationId")?.to_owned()),
    };
    let cursor = match optional(map, "cursor") {
        None => None,
        Some(value) => {
            let cursor = object(value)?;
            Some((
                string(cursor, "createdAt", 1, usize::MAX)?.to_owned(),
                id(cursor, "id")?.to_owned(),
            ))
        }
    };
    let pick = |key: &str, allowed: [&'static str; 3]| -> Result<&'static str, Fail> {
        match optional(map, key) {
            None => Ok(allowed[0]),
            Some(Value::String(s)) => allowed
                .iter()
                .find(|a| **a == s)
                .copied()
                .ok_or_else(|| bad(format!("Invalid option at {key}"))),
            Some(_) => Err(bad(format!("Invalid option at {key}"))),
        }
    };
    let status = pick("status", ["all", "failed", "missed"])?;
    let scope = pick("scope", ["all", "mine", "mine"])?;
    let mine = (scope == "mine")
        .then(|| identity(env))
        .transpose()?
        .map(|who| who.user_id);
    let rows = db(env, false, move |c| {
        store::list_runs(
            c,
            &store::RunQuery {
                automation_id: automation.as_deref(),
                status,
                mine: mine.as_deref(),
                cursor: cursor.as_ref().map(|(a, b)| (a.as_str(), b.as_str())),
                limit: limit + 1,
            },
        )
    })
    .await?;
    let has_more = rows.len() as i64 > limit;
    let page = &rows[..rows.len().min(limit as usize)];
    let mut dates = Dates::default();
    let runs: Vec<Value> = page
        .iter()
        .enumerate()
        .map(|(i, run)| {
            let mut out = run_json(run, &mut dates, &format!("runs.{i}"));
            out.insert("cloudWorkspaceId".into(), Value::Null);
            out.insert("hasPayload".into(), json!(false));
            out.insert(
                "canRetry".into(),
                json!(
                    (run.status == "dispatch_failed" || run.status == "skipped_offline")
                        && run.scheduled_for.is_some()
                ),
            );
            Value::Object(out)
        })
        .collect();
    let next = match page.last() {
        Some(last) if has_more => {
            json!({ "createdAt": last.created_at.to_string(), "id": last.id })
        }
        _ => Value::Null,
    };
    Ok(dates.output(json!({ "runs": runs, "nextCursor": next })))
}

async fn run_now(env: &Env, id: String) -> Result<Output, Fail> {
    let automation = db(env, false, move |c| store::get(c, &id)).await?;
    if automation.archived_at.is_some() {
        return Err(precondition(
            "This automation is archived. Restore it first.",
            None,
        ));
    }
    if crate::js::trim(&automation.prompt).is_empty() {
        return Err(precondition(
            "Automation has no instructions",
            Some("no_instructions"),
        ));
    }
    let dispatch = env.dispatch.as_ref().ok_or_else(|| bad("No dispatcher"))?;
    let cause = Cause {
        trigger_id: None,
        scheduled_for: env.now,
    };
    match dispatcher::dispatch(dispatch, &automation, &cause).await {
        Outcome::Dispatched { run_id } => Ok(Output::json(
            json!({ "automationId": automation.id, "runId": run_id }),
        )),
        Outcome::Conflict => Err(Fail {
            code: "CONFLICT",
            message: "A run for this automation is already in progress.".into(),
            automation_error_code: None,
        }),
        Outcome::Failed {
            status,
            error,
            error_code,
            ..
        } => Err(Fail {
            code: if status == "skipped_offline" {
                "PRECONDITION_FAILED"
            } else {
                "INTERNAL_SERVER_ERROR"
            },
            message: error,
            automation_error_code: error_code,
        }),
    }
}

#[cfg(test)]
mod tests;
