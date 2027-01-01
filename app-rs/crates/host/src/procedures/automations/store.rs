//! Automations, their schedules, runs and prompt history in `host.db`: the store the desktop
//! kept in `local.db` (main/lib/automations/automation-store.ts), moved here in phase 29.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::Value;
use sha2::Digest;

use super::schedule;

const PROMPT_VERSION_BUCKET_MS: i64 = 600_000;
pub(crate) const STATS_BUCKET_MS: i64 = 6 * 60 * 60 * 1000;
pub(crate) const STATS_BUCKET_COUNT: i64 = 28;
const FAILED: &str = "dispatch_failed";
const MISSED: &str = "skipped_offline";

#[derive(Debug)]
pub(crate) enum StoreError {
    NotFound(&'static str),
    BadRequest(String),
    Precondition(String),
    Db(String),
}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Db(error.to_string())
    }
}

pub(crate) type Result<T> = std::result::Result<T, StoreError>;

/// Who writes: the local user of this organization.
#[derive(Debug, Clone)]
pub(crate) struct Identity {
    pub organization_id: String,
    pub user_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Trigger {
    pub id: String,
    /// The schedule config as stored: `{kind, rrule, dtstart, timezone}`.
    pub config: Value,
    pub next_run_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Automation {
    pub id: String,
    pub organization_id: String,
    pub owner_user_id: String,
    pub name: String,
    pub prompt: String,
    pub agent: String,
    pub target_host_id: Option<String>,
    pub v2_project_id: Option<String>,
    pub v2_workspace_id: Option<String>,
    pub tags: Vec<String>,
    pub group: Option<String>,
    pub continue_agent_session: bool,
    pub reuse_workspace: bool,
    pub enabled: bool,
    pub archived_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub triggers: Vec<Trigger>,
}

/// `summarizeSchedules`: the schedule that fires next; one with no next run sorts last.
pub(crate) struct Summary<'a> {
    pub rrule: Option<&'a str>,
    pub dtstart: Option<i64>,
    pub timezone: Option<&'a str>,
    pub next_run_at: Option<i64>,
}

fn text<'a>(config: &'a Value, key: &str) -> Option<&'a str> {
    config.get(key).and_then(Value::as_str)
}

impl Automation {
    pub(crate) fn schedule(&self) -> Summary<'_> {
        let soonest = self.triggers.iter().reduce(|best, candidate| {
            match (best.next_run_at, candidate.next_run_at) {
                (None, _) => candidate,
                (_, None) => best,
                (Some(b), Some(c)) => {
                    if c < b {
                        candidate
                    } else {
                        best
                    }
                }
            }
        });
        match soonest {
            None => Summary {
                rrule: None,
                dtstart: None,
                timezone: None,
                next_run_at: None,
            },
            Some(t) => Summary {
                rrule: text(&t.config, "rrule"),
                dtstart: text(&t.config, "dtstart").and_then(crate::js::parse_iso),
                timezone: text(&t.config, "timezone"),
                next_run_at: t.next_run_at,
            },
        }
    }
}

/// A schedule the editor saves: an id keeps the row and its next run.
#[derive(Debug, Clone)]
pub(crate) struct Draft {
    pub id: Option<String>,
    pub config: Value,
}

/// What a create or an update writes; `None` leaves a field as it is (a create's defaults).
#[derive(Debug, Clone, Default)]
pub(crate) struct Fields {
    pub name: Option<String>,
    pub prompt: Option<String>,
    pub agent: Option<String>,
    pub target_host_id: Option<Option<String>>,
    pub v2_project_id: Option<Option<String>>,
    pub v2_workspace_id: Option<Option<String>>,
    pub tags: Option<Vec<String>>,
    pub group: Option<Option<String>>,
    pub continue_agent_session: Option<bool>,
    pub reuse_workspace: Option<bool>,
    /// The whole schedule set.
    pub triggers: Option<Vec<Draft>>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PromptVersion {
    pub id: String,
    pub automation_id: String,
    pub author_user_id: String,
    pub source: String,
    pub content_hash: String,
    pub restored_from_version_id: Option<String>,
    pub started_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Run {
    pub id: String,
    pub automation_id: String,
    pub automation_name: String,
    pub owner_user_id: String,
    pub title: String,
    pub status: String,
    pub error: Option<String>,
    pub error_code: Option<String>,
    pub created_at: i64,
    pub scheduled_for: Option<i64>,
    pub dispatched_at: Option<i64>,
    pub host_id: Option<String>,
    pub trigger_kind: Option<String>,
    pub v2_workspace_id: Option<String>,
    pub session_kind: Option<String>,
    pub chat_session_id: Option<String>,
    pub terminal_session_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LatestRun {
    pub automation_id: String,
    pub status: String,
    pub created_at: i64,
    pub v2_workspace_id: Option<String>,
    pub session_kind: Option<String>,
    pub chat_session_id: Option<String>,
    pub terminal_session_id: Option<String>,
    pub owner_user_id: String,
}

#[derive(Debug, Default)]
pub(crate) struct RunQuery<'a> {
    pub automation_id: Option<&'a str>,
    /// `all`, `failed` or `missed`.
    pub status: &'a str,
    /// The user whose automations `scope: "mine"` keeps; `None` for all.
    pub mine: Option<&'a str>,
    pub cursor: Option<(&'a str, &'a str)>,
    pub limit: i64,
}

#[derive(Debug, PartialEq)]
pub(crate) struct RunStats {
    pub succeeded: i64,
    pub failed: i64,
    pub missed: i64,
    pub buckets: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Due {
    pub trigger_id: String,
    pub automation_id: String,
    pub config: Value,
    pub next_run_at: i64,
}

/// A run to record: `startRun`'s input.
#[derive(Debug, Clone)]
pub(crate) struct RunStart<'a> {
    pub automation_id: &'a str,
    pub title: &'a str,
    pub trigger_id: Option<&'a str>,
    pub scheduled_for: Option<i64>,
    pub host_id: Option<&'a str>,
    pub status: &'a str,
    pub error: Option<&'a str>,
    pub error_code: Option<&'a str>,
}

/// How a run ended: `finishRun`'s settlement.
#[derive(Debug, Clone, Default)]
pub(crate) struct Settlement {
    pub status: String,
    pub v2_workspace_id: Option<String>,
    pub session_kind: Option<String>,
    pub chat_session_id: Option<String>,
    pub terminal_session_id: Option<String>,
    pub error: Option<String>,
    pub error_code: Option<String>,
    pub dispatched_at: Option<i64>,
}

pub(crate) fn prompt_hash(prompt: &str) -> String {
    sha2::Sha256::digest(prompt.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn new_id() -> Result<String> {
    crate::js::random_uuid().ok_or_else(|| StoreError::Db("no random source".into()))
}

/// `nextRunAtFor`: a rule that cannot advance is kept but never fires.
pub(crate) fn next_run(config: &Value, after: i64) -> Option<i64> {
    next_run_checked(config, after).ok().flatten()
}

/// `next_run`, with why a schedule cannot be read; `Ok(None)` when its rule has run out.
pub(crate) fn next_run_checked(
    config: &Value,
    after: i64,
) -> std::result::Result<Option<i64>, String> {
    let dtstart = text(config, "dtstart")
        .and_then(crate::js::parse_iso)
        .ok_or("no schedule start")?;
    schedule::next_after(
        text(config, "rrule").ok_or("no rule")?,
        dtstart,
        text(config, "timezone").ok_or("no time zone")?,
        after,
    )
}

/// The schedules that never fire because this host cannot read them: rrule.js, which saved
/// them, accepts some rules the Rust crate refuses. Each is logged once per host start.
pub(crate) fn report_unreadable(conn: &Connection, now: i64) -> Result<Vec<String>> {
    static LOGGED: std::sync::Mutex<std::collections::BTreeSet<String>> =
        std::sync::Mutex::new(std::collections::BTreeSet::new());
    let mut select = conn.prepare(
        "SELECT t.id, t.automation_id, t.config FROM automation_triggers t \
         INNER JOIN automations a ON a.id = t.automation_id \
         WHERE t.kind = 'schedule' AND a.archived_at IS NULL",
    )?;
    let rows = select
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut logged = LOGGED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut unreadable = Vec::new();
    for (trigger, automation, config) in rows {
        let config = serde_json::from_str(&config).unwrap_or(Value::Null);
        if let Err(error) = next_run_checked(&config, now) {
            if logged.insert(trigger.clone()) {
                eprintln!(
                    "[automations] schedule {trigger} of automation {automation} never runs: {error}"
                );
            }
            unreadable.push(trigger);
        }
    }
    Ok(unreadable)
}

/// `assertUsableSchedule`.
fn check_schedule(config: &Value, now: i64) -> Result<()> {
    let kind = config.get("kind").map_or_else(
        || "undefined".to_owned(),
        |k| k.as_str().map_or_else(|| k.to_string(), str::to_owned),
    );
    if kind != "schedule" {
        return Err(StoreError::BadRequest(format!(
            "{kind} triggers are not available in Organon"
        )));
    }
    let rrule = text(config, "rrule").unwrap_or_default();
    if schedule::problem(rrule, now) == Some("unparseable") {
        return Err(StoreError::BadRequest(format!("Invalid schedule: {rrule}")));
    }
    let dtstart = text(config, "dtstart").unwrap_or_default();
    if crate::js::parse_iso(dtstart).is_none() {
        return Err(StoreError::BadRequest(format!(
            "Invalid schedule start: {dtstart}"
        )));
    }
    let timezone = text(config, "timezone").unwrap_or_default();
    if schedule::zone(timezone).is_none() {
        return Err(StoreError::BadRequest(format!(
            "Invalid time zone: {timezone}"
        )));
    }
    Ok(())
}

const AUTOMATION_COLUMNS: &str = "id, organization_id, owner_user_id, name, prompt, agent, \
    target_host_id, v2_project_id, v2_workspace_id, tags, group_name, continue_agent_session, \
    reuse_workspace, enabled, archived_at, created_at, updated_at";

fn automation_row(row: &Row<'_>) -> rusqlite::Result<Automation> {
    let tags: String = row.get(9)?;
    Ok(Automation {
        id: row.get(0)?,
        organization_id: row.get(1)?,
        owner_user_id: row.get(2)?,
        name: row.get(3)?,
        prompt: row.get(4)?,
        agent: row.get(5)?,
        target_host_id: row.get(6)?,
        v2_project_id: row.get(7)?,
        v2_workspace_id: row.get(8)?,
        tags: serde_json::from_str(&tags).unwrap_or_default(),
        group: row.get(10)?,
        continue_agent_session: row.get(11)?,
        reuse_workspace: row.get(12)?,
        enabled: row.get(13)?,
        archived_at: row.get(14)?,
        created_at: row.get(15)?,
        updated_at: row.get(16)?,
        triggers: Vec::new(),
    })
}

fn triggers_of(conn: &Connection, automation_id: &str) -> Result<Vec<Trigger>> {
    let mut select = conn.prepare_cached(
        "SELECT id, config, next_run_at FROM automation_triggers WHERE automation_id = ?1 \
         ORDER BY created_at, id",
    )?;
    let rows = select.query_map([automation_id], |row| {
        let config: String = row.get(1)?;
        Ok(Trigger {
            id: row.get(0)?,
            config: serde_json::from_str(&config).unwrap_or(Value::Null),
            next_run_at: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn find_row(conn: &Connection, id: &str) -> Result<Automation> {
    conn.query_row(
        &format!("SELECT {AUTOMATION_COLUMNS} FROM automations WHERE id = ?1"),
        [id],
        automation_row,
    )
    .optional()?
    .ok_or(StoreError::NotFound("Automation not found"))
}

/// `get`: the automation with its schedules.
pub(crate) fn get(conn: &Connection, id: &str) -> Result<Automation> {
    let mut automation = find_row(conn, id)?;
    automation.triggers = triggers_of(conn, id)?;
    Ok(automation)
}

/// `list`: newest first, archived or not, the name filtered without regard to case.
pub(crate) fn list(
    conn: &Connection,
    name: Option<&str>,
    archived: bool,
) -> Result<Vec<Automation>> {
    let needle = name.map(str::to_lowercase);
    let mut select = conn.prepare(&format!(
        "SELECT {AUTOMATION_COLUMNS} FROM automations WHERE archived_at IS {} NULL \
         ORDER BY created_at DESC",
        if archived { "NOT" } else { "" }
    ))?;
    let rows = select
        .query_map([], automation_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .filter(|row| {
            needle
                .as_deref()
                .is_none_or(|n| row.name.to_lowercase().contains(n))
        })
        .map(|mut row| {
            row.triggers = triggers_of(conn, &row.id)?;
            Ok(row)
        })
        .collect()
}

/// `resolveGroup`: an existing group spelled another way is reused.
fn resolve_group(conn: &Connection, group: Option<String>) -> Result<Option<String>> {
    let Some(group) = group else {
        return Ok(None);
    };
    let existing: Option<String> = conn
        .query_row(
            "SELECT group_name FROM automations WHERE lower(group_name) = lower(?1) LIMIT 1",
            [&group],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    Ok(Some(existing.unwrap_or(group)))
}

fn version_row(row: &Row<'_>) -> rusqlite::Result<PromptVersion> {
    Ok(PromptVersion {
        id: row.get("id")?,
        automation_id: row.get("automation_id")?,
        author_user_id: row.get("author_user_id")?,
        source: row.get("source")?,
        content_hash: row.get("content_hash")?,
        restored_from_version_id: row.get("restored_from_version_id")?,
        started_at: row.get("started_at")?,
        updated_at: row.get("updated_at")?,
    })
}

/// `recordPromptVersion`: edits by one author in one ten-minute window fold into one version;
/// a restore is always its own.
fn record_version(
    conn: &Connection,
    author: &str,
    automation_id: &str,
    content: &str,
    source: &str,
    restored_from: Option<&str>,
    at: i64,
) -> Result<PromptVersion> {
    let upsert = if source == "restore" {
        ""
    } else {
        "ON CONFLICT (automation_id, author_user_id, window_bucket) WHERE source <> 'restore' \
         DO UPDATE SET content = excluded.content, content_hash = excluded.content_hash, \
         source = excluded.source, updated_at = excluded.updated_at"
    };
    Ok(conn.query_row(
        &format!(
            "INSERT INTO automation_prompt_versions (id, automation_id, author_user_id, \
             window_bucket, content, content_hash, source, restored_from_version_id, started_at, \
             updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9) {upsert} RETURNING *"
        ),
        params![
            new_id()?,
            automation_id,
            author,
            at.div_euclid(PROMPT_VERSION_BUCKET_MS),
            content,
            prompt_hash(content),
            source,
            restored_from,
            at
        ],
        version_row,
    )?)
}

fn recurrence_changed(next: &Value, previous: &Value) -> bool {
    ["rrule", "dtstart", "timezone"]
        .iter()
        .any(|key| next.get(*key) != previous.get(*key))
}

/// `saveTriggers`: replaces the schedule set in place; a kept row keeps its next run unless its
/// recurrence moved.
fn save_triggers(conn: &Connection, automation_id: &str, drafts: &[Draft], now: i64) -> Result<()> {
    for draft in drafts {
        check_schedule(&draft.config, now)?;
    }
    let existing = triggers_of(conn, automation_id)?;
    let kept = |id: &str| drafts.iter().any(|d| d.id.as_deref() == Some(id));
    for dropped in existing.iter().filter(|t| !kept(&t.id)) {
        conn.execute(
            "DELETE FROM automation_triggers WHERE id = ?1",
            [&dropped.id],
        )?;
    }
    for draft in drafts {
        let config = draft.config.to_string();
        let previous = draft
            .id
            .as_deref()
            .and_then(|id| existing.iter().find(|t| t.id == id));
        if let Some(previous) = previous {
            let next = if recurrence_changed(&draft.config, &previous.config) {
                next_run(&draft.config, now)
            } else {
                previous.next_run_at
            };
            conn.execute(
                "UPDATE automation_triggers SET config = ?1, next_run_at = ?2, updated_at = ?3 \
                 WHERE id = ?4",
                params![config, next, now, previous.id],
            )?;
            continue;
        }
        conn.execute(
            "INSERT INTO automation_triggers (id, automation_id, kind, config, next_run_at, \
             created_at, updated_at) VALUES (?1, ?2, 'schedule', ?3, ?4, ?5, ?5)",
            params![
                new_id()?,
                automation_id,
                config,
                next_run(&draft.config, now),
                now
            ],
        )?;
    }
    Ok(())
}

fn write_row(conn: &Connection, row: &Automation) -> Result<()> {
    conn.execute(
        "UPDATE automations SET name = ?2, prompt = ?3, agent = ?4, target_host_id = ?5, \
         v2_project_id = ?6, v2_workspace_id = ?7, tags = ?8, group_name = ?9, \
         continue_agent_session = ?10, reuse_workspace = ?11, updated_at = ?12 WHERE id = ?1",
        params![
            row.id,
            row.name,
            row.prompt,
            row.agent,
            row.target_host_id,
            row.v2_project_id,
            row.v2_workspace_id,
            serde_json::to_string(&row.tags).unwrap_or_else(|_| "[]".into()),
            row.group,
            row.continue_agent_session,
            row.reuse_workspace,
            row.updated_at
        ],
    )?;
    Ok(())
}

/// `create`: an untitled automation with no prompt records no version.
pub(crate) fn create(
    conn: &Connection,
    who: &Identity,
    fields: Fields,
    now: i64,
) -> Result<Automation> {
    let id = new_id()?;
    let prompt = fields.prompt.unwrap_or_default();
    conn.execute(
        &format!(
            "INSERT INTO automations ({AUTOMATION_COLUMNS}) VALUES \
             (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 1, NULL, ?14, ?14)"
        ),
        params![
            id,
            who.organization_id,
            who.user_id,
            fields.name.unwrap_or_default(),
            prompt,
            fields.agent.unwrap_or_default(),
            fields.target_host_id.flatten(),
            fields.v2_project_id.flatten(),
            fields.v2_workspace_id.flatten(),
            serde_json::to_string(&fields.tags.unwrap_or_else(|| vec!["automation".into()]))
                .unwrap_or_else(|_| "[]".into()),
            resolve_group(conn, fields.group.flatten())?,
            fields.continue_agent_session.unwrap_or(false),
            fields.reuse_workspace.unwrap_or(false),
            now
        ],
    )?;
    save_triggers(conn, &id, &fields.triggers.unwrap_or_default(), now)?;
    if !prompt.trim().is_empty() {
        record_version(conn, &who.user_id, &id, &prompt, "human", None, now)?;
    }
    get(conn, &id)
}

/// `update`: writes the fields given; a changed prompt records a version.
pub(crate) fn update(
    conn: &Connection,
    who: &Identity,
    id: &str,
    fields: Fields,
    now: i64,
) -> Result<Automation> {
    let existing = find_row(conn, id)?;
    let mut row = existing.clone();
    if let Some(name) = fields.name {
        row.name = name;
    }
    if let Some(prompt) = fields.prompt {
        row.prompt = prompt;
    }
    if let Some(agent) = fields.agent {
        row.agent = agent;
    }
    if let Some(value) = fields.target_host_id {
        row.target_host_id = value;
    }
    if let Some(value) = fields.v2_project_id {
        row.v2_project_id = value;
    }
    if let Some(value) = fields.v2_workspace_id {
        row.v2_workspace_id = value;
    }
    if let Some(tags) = fields.tags {
        row.tags = tags;
    }
    if let Some(group) = fields.group {
        row.group = resolve_group(conn, group)?;
    }
    if let Some(value) = fields.continue_agent_session {
        row.continue_agent_session = value;
    }
    if let Some(value) = fields.reuse_workspace {
        row.reuse_workspace = value;
    }
    row.updated_at = now;
    write_row(conn, &row)?;
    if row.prompt != existing.prompt {
        record_version(conn, &who.user_id, id, &row.prompt, "human", None, now)?;
    }
    if let Some(triggers) = fields.triggers {
        save_triggers(conn, id, &triggers, now)?;
    }
    get(conn, id)
}

pub(crate) fn set_prompt(
    conn: &Connection,
    who: &Identity,
    id: &str,
    prompt: &str,
    now: i64,
) -> Result<Automation> {
    let existing = find_row(conn, id)?;
    if existing.prompt != prompt {
        conn.execute(
            "UPDATE automations SET prompt = ?1, updated_at = ?2 WHERE id = ?3",
            params![prompt, now, id],
        )?;
        record_version(conn, &who.user_id, id, prompt, "human", None, now)?;
    }
    get(conn, id)
}

pub(crate) fn set_group(
    conn: &Connection,
    id: &str,
    group: Option<String>,
    now: i64,
) -> Result<Option<String>> {
    find_row(conn, id)?;
    let resolved = resolve_group(conn, group)?;
    conn.execute(
        "UPDATE automations SET group_name = ?1, updated_at = ?2 WHERE id = ?3",
        params![resolved, now, id],
    )?;
    Ok(resolved)
}

/// `setEnabled`: resuming recomputes every next run from now, so a paused backlog does not fire.
pub(crate) fn set_enabled(
    conn: &Connection,
    id: &str,
    enabled: bool,
    now: i64,
) -> Result<Automation> {
    let existing = find_row(conn, id)?;
    if enabled && existing.archived_at.is_some() {
        return Err(StoreError::Precondition(
            "This automation is archived. Restore it first.".into(),
        ));
    }
    conn.execute(
        "UPDATE automations SET enabled = ?1, updated_at = ?2 WHERE id = ?3",
        params![enabled, now, id],
    )?;
    if enabled && !existing.enabled {
        for trigger in triggers_of(conn, id)? {
            conn.execute(
                "UPDATE automation_triggers SET next_run_at = ?1, updated_at = ?2 WHERE id = ?3",
                params![next_run(&trigger.config, now), now, trigger.id],
            )?;
        }
    }
    get(conn, id)
}

/// `archive`: it stops firing and leaves the list.
pub(crate) fn archive(conn: &Connection, id: &str, now: i64) -> Result<()> {
    find_row(conn, id)?;
    conn.execute(
        "UPDATE automations SET archived_at = ?1, enabled = 0, updated_at = ?1 \
         WHERE id = ?2 AND archived_at IS NULL",
        params![now, id],
    )?;
    Ok(())
}

/// `unarchive`: back in the list, still paused.
pub(crate) fn unarchive(conn: &Connection, id: &str, now: i64) -> Result<()> {
    find_row(conn, id)?;
    conn.execute(
        "UPDATE automations SET archived_at = NULL, updated_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    Ok(())
}

/// `deleteArchived`: an archived automation with its schedules, runs and prompt history.
pub(crate) fn delete_archived(conn: &Connection, id: &str) -> Result<()> {
    if find_row(conn, id)?.archived_at.is_none() {
        return Err(StoreError::Precondition(
            "Archive this automation before you delete it.".into(),
        ));
    }
    for table in [
        "automation_triggers",
        "automation_runs",
        "automation_prompt_versions",
    ] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE automation_id = ?1"),
            [id],
        )?;
    }
    conn.execute("DELETE FROM automations WHERE id = ?1", [id])?;
    Ok(())
}

pub(crate) fn list_versions(
    conn: &Connection,
    automation_id: &str,
    limit: i64,
) -> Result<Vec<PromptVersion>> {
    find_row(conn, automation_id)?;
    let mut select = conn.prepare(
        "SELECT * FROM automation_prompt_versions WHERE automation_id = ?1 \
         ORDER BY updated_at DESC, started_at DESC LIMIT ?2",
    )?;
    let rows = select.query_map(params![automation_id, limit], version_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// `getVersionContent`: `(id, automationId, content)`.
pub(crate) fn version_content(conn: &Connection, id: &str) -> Result<(String, String, String)> {
    conn.query_row(
        "SELECT id, automation_id, content FROM automation_prompt_versions WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .optional()?
    .ok_or(StoreError::NotFound("Version not found"))
}

/// `restoreVersion`: the old prompt back, recorded as its own version.
pub(crate) fn restore_version(
    conn: &Connection,
    who: &Identity,
    id: &str,
    now: i64,
) -> Result<PromptVersion> {
    let (id, automation_id, content) = version_content(conn, id)?;
    conn.execute(
        "UPDATE automations SET prompt = ?1, updated_at = ?2 WHERE id = ?3",
        params![content, now, automation_id],
    )?;
    record_version(
        conn,
        &who.user_id,
        &automation_id,
        &content,
        "restore",
        Some(&id),
        now,
    )
}

/// `dueSchedules`: schedules due by `at` of automations that are on and not archived.
pub(crate) fn due(conn: &Connection, at: i64) -> Result<Vec<Due>> {
    let mut select = conn.prepare(
        "SELECT t.id, t.automation_id, t.config, t.next_run_at FROM automation_triggers t \
         INNER JOIN automations a ON a.id = t.automation_id \
         WHERE t.next_run_at IS NOT NULL AND t.next_run_at <= ?1 AND a.enabled = 1 \
         AND a.archived_at IS NULL ORDER BY t.next_run_at",
    )?;
    let rows = select.query_map([at], |row| {
        let config: String = row.get(2)?;
        Ok(Due {
            trigger_id: row.get(0)?,
            automation_id: row.get(1)?,
            config: serde_json::from_str(&config).unwrap_or(Value::Null),
            next_run_at: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn advance(
    conn: &Connection,
    trigger_id: &str,
    next: Option<i64>,
    now: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE automation_triggers SET next_run_at = ?1, updated_at = ?2 WHERE id = ?3",
        params![next, now, trigger_id],
    )?;
    Ok(())
}

/// `startRun`: `None` when a run for that automation and time is already there (the unique
/// index on `(automation_id, scheduled_for)`).
pub(crate) fn start_run(conn: &Connection, run: &RunStart<'_>, now: i64) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "INSERT INTO automation_runs (id, automation_id, title, trigger_id, scheduled_for, \
             host_id, status, error, error_code, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) ON CONFLICT DO NOTHING RETURNING id",
            params![
                new_id()?,
                run.automation_id,
                run.title,
                run.trigger_id,
                run.scheduled_for,
                run.host_id,
                run.status,
                run.error,
                run.error_code,
                now
            ],
            |r| r.get(0),
        )
        .optional()?)
}

/// `finishRun`: the settlement's fields. One left `None` is written as null, where the original
/// left it out: a run starts with every one of them null, so both end the same.
pub(crate) fn finish_run(conn: &Connection, run_id: &str, s: &Settlement) -> Result<()> {
    conn.execute(
        "UPDATE automation_runs SET status = ?1, v2_workspace_id = ?2, session_kind = ?3, \
         chat_session_id = ?4, terminal_session_id = ?5, error = ?6, error_code = ?7, \
         dispatched_at = ?8 WHERE id = ?9",
        params![
            s.status,
            s.v2_workspace_id,
            s.session_kind,
            s.chat_session_id,
            s.terminal_session_id,
            s.error,
            s.error_code,
            s.dispatched_at,
            run_id
        ],
    )?;
    Ok(())
}

/// `previousSession`: the agent session the last dispatched run left in `workspace_id`.
pub(crate) fn previous_session(
    conn: &Connection,
    automation_id: &str,
    workspace_id: &str,
) -> Result<Option<(Option<String>, Option<String>)>> {
    Ok(conn
        .query_row(
            "SELECT chat_session_id, terminal_session_id FROM automation_runs \
             WHERE automation_id = ?1 AND v2_workspace_id = ?2 AND status = 'dispatched' \
             ORDER BY created_at DESC LIMIT 1",
            [automation_id, workspace_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

pub(crate) fn set_pinned_workspace(
    conn: &Connection,
    automation_id: &str,
    workspace_id: Option<&str>,
    now: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE automations SET v2_workspace_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![workspace_id, now, automation_id],
    )?;
    Ok(())
}

/// `listRuns`: newest first; without an automation id, archived automations are left out.
pub(crate) fn list_runs(conn: &Connection, query: &RunQuery<'_>) -> Result<Vec<Run>> {
    let mut clauses = vec![if query.automation_id.is_some() {
        "r.automation_id = :automation"
    } else {
        "a.archived_at IS NULL"
    }];
    match query.status {
        "failed" => clauses.push("r.status = 'dispatch_failed'"),
        "missed" => clauses.push("r.status = 'skipped_offline'"),
        _ => {}
    }
    if query.mine.is_some() {
        clauses.push("a.owner_user_id = :owner");
    }
    // `Number(cursor.createdAt)`: a cursor whose time is not a number is ignored.
    let cursor = query
        .cursor
        .and_then(|(at, id)| at.trim().parse::<f64>().ok().map(|at| (at, id)))
        .filter(|(at, _)| at.is_finite());
    if cursor.is_some() {
        clauses.push("(r.created_at, r.id) < (:cursor_at, :cursor_id)");
    }
    let sql = format!(
        "SELECT r.id, r.automation_id, a.name, a.owner_user_id, r.title, r.status, r.error, \
         r.error_code, r.created_at, r.scheduled_for, r.dispatched_at, r.host_id, t.kind, \
         r.v2_workspace_id, r.session_kind, r.chat_session_id, r.terminal_session_id \
         FROM automation_runs r INNER JOIN automations a ON a.id = r.automation_id \
         LEFT JOIN automation_triggers t ON t.id = r.trigger_id WHERE {} \
         ORDER BY r.created_at DESC, r.id DESC LIMIT :limit",
        clauses.join(" AND ")
    );
    let mut select = conn.prepare(&sql)?;
    let mut named: Vec<(&str, &dyn rusqlite::ToSql)> = vec![(":limit", &query.limit)];
    if let Some(id) = &query.automation_id {
        named.push((":automation", id));
    }
    if let Some(owner) = &query.mine {
        named.push((":owner", owner));
    }
    if let Some((at, id)) = &cursor {
        named.push((":cursor_at", at));
        named.push((":cursor_id", id));
    }
    let rows = select.query_map(named.as_slice(), |r| {
        Ok(Run {
            id: r.get(0)?,
            automation_id: r.get(1)?,
            automation_name: r.get(2)?,
            owner_user_id: r.get(3)?,
            title: r.get(4)?,
            status: r.get(5)?,
            error: r.get(6)?,
            error_code: r.get(7)?,
            created_at: r.get(8)?,
            scheduled_for: r.get(9)?,
            dispatched_at: r.get(10)?,
            host_id: r.get(11)?,
            trigger_kind: r.get(12)?,
            v2_workspace_id: r.get(13)?,
            session_kind: r.get(14)?,
            chat_session_id: r.get(15)?,
            terminal_session_id: r.get(16)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// `latestRuns`: the newest run of each automation.
pub(crate) fn latest_runs(conn: &Connection) -> Result<Vec<LatestRun>> {
    let mut select = conn.prepare(
        "SELECT r.automation_id, r.status, r.created_at, r.v2_workspace_id, r.session_kind, \
         r.chat_session_id, r.terminal_session_id, a.owner_user_id \
         FROM automation_runs r INNER JOIN automations a ON a.id = r.automation_id \
         WHERE r.created_at = (SELECT max(latest.created_at) FROM automation_runs latest \
         WHERE latest.automation_id = r.automation_id) ORDER BY r.id DESC",
    )?;
    let rows = select.query_map([], |r| {
        Ok(LatestRun {
            automation_id: r.get(0)?,
            status: r.get(1)?,
            created_at: r.get(2)?,
            v2_workspace_id: r.get(3)?,
            session_kind: r.get(4)?,
            chat_session_id: r.get(5)?,
            terminal_session_id: r.get(6)?,
            owner_user_id: r.get(7)?,
        })
    })?;
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for row in rows {
        let row = row?;
        if seen.insert(row.automation_id.clone()) {
            out.push(row);
        }
    }
    Ok(out)
}

/// `runStats`: totals for the last 7 days and 28 six-hour buckets, archived left out.
pub(crate) fn run_stats(conn: &Connection, now: i64) -> Result<RunStats> {
    let base = now.div_euclid(STATS_BUCKET_MS) - (STATS_BUCKET_COUNT - 1);
    let mut select = conn.prepare(
        "SELECT cast(r.created_at / ?1 as integer), r.status, count(*) FROM automation_runs r \
         INNER JOIN automations a ON a.id = r.automation_id \
         WHERE r.created_at >= ?2 AND a.archived_at IS NULL GROUP BY 1, r.status",
    )?;
    let mut stats = RunStats {
        succeeded: 0,
        failed: 0,
        missed: 0,
        buckets: vec![0; STATS_BUCKET_COUNT as usize],
    };
    let rows = select.query_map(params![STATS_BUCKET_MS, base * STATS_BUCKET_MS], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (bucket, status, count) = row?;
        match status.as_str() {
            "dispatched" => stats.succeeded += count,
            FAILED => stats.failed += count,
            MISSED => stats.missed += count,
            _ => {}
        }
        if let Some(slot) = usize::try_from(bucket - base)
            .ok()
            .and_then(|i| stats.buckets.get_mut(i))
        {
            *slot += count;
        }
    }
    Ok(stats)
}
