//! `settings.agentConfigs` (trpc/router/settings/agent-configs.ts): the agents this host launches.
//! The bundled presets come from `host_agent_presets.json`, which
//! app-rs/scripts/host-agent-presets.ts writes from the TypeScript.
//!
//! Every write runs in one transaction. Input zod would refuse goes back to the original, and
//! so does a stored value Rust cannot hold (an escaped lone surrogate in stored JSON).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::provider_keys::KEY_ENV;
use super::{Answer, Ctx, read_db, write_db};
use crate::js;
use crate::trpc::{Call, Output, procedure_error};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Preset {
    preset_id: String,
    label: String,
    command: String,
    args: Vec<String>,
    prompt_transport: String,
    prompt_args: Vec<String>,
    resume_args: Vec<String>,
    fork_args: Vec<String>,
    env: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Presets {
    presets: Vec<Preset>,
    default_seed_ids: Vec<String>,
}

static PRESETS: LazyLock<Option<Presets>> =
    LazyLock::new(|| serde_json::from_str(include_str!("host_agent_presets.json")).ok());

/// `getPresetById`.
fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.as_ref()?.presets.iter().find(|p| p.preset_id == id)
}

/// One of `BUILTIN_AGENT_IDS`: the bundled presets are the builtin agents.
pub(crate) fn is_builtin_agent(id: &str) -> bool {
    preset(id).is_some()
}

/// `getDefaultSeedPresets()`, in order.
fn default_seeds() -> Option<Vec<&'static Preset>> {
    let presets = PRESETS.as_ref()?;
    presets
        .default_seed_ids
        .iter()
        .map(|id| preset(id))
        .collect()
}

// ── Rows ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(super) struct Row {
    pub(super) id: String,
    pub(super) preset_id: String,
    icon_id: Option<String>,
    label: String,
    pub(super) command: String,
    args_json: String,
    pub(super) prompt_transport: String,
    prompt_args_json: String,
    resume_args_json: String,
    fork_args_json: String,
    env_json: String,
    display_order: i64,
}

const COLUMNS: &str = "\"id\", \"preset_id\", \"icon_id\", \"label\", \"command\", \"args_json\", \"prompt_transport\", \"prompt_args_json\", \"resume_args_json\", \"fork_args_json\", \"env_json\", \"display_order\"";
/// A role row of an earlier version, until `role_agents` has moved it: never an agent config.
const NOT_A_ROLE: &str = "coalesce(\"host_agent_configs\".\"parent_id\", '') = ''";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(0)?,
        preset_id: r.get(1)?,
        icon_id: r.get(2)?,
        label: r.get(3)?,
        command: r.get(4)?,
        args_json: r.get(5)?,
        prompt_transport: r.get(6)?,
        prompt_args_json: r.get(7)?,
        resume_args_json: r.get(8)?,
        fork_args_json: r.get(9)?,
        env_json: r.get(10)?,
        // JavaScript rounds an order past 2^53; this would not.
        display_order: r
            .get::<_, i64>(11)
            .ok()
            .filter(|o| o.unsigned_abs() <= 1 << 53)
            .ok_or_else(unheld)?,
    })
}

/// `listOrdered`.
/// `seedDefaultsLocked` leaves the table as it is: it has an agent.
pub(super) fn has_agents(conn: &Connection) -> rusqlite::Result<bool> {
    Ok(!list_ordered(conn)?.is_empty())
}

/// `seedDefaultsLocked`: the default agents into an empty table, the check and the insert under
/// the write lock. `None` when the database could not be written.
pub(super) async fn seed_defaults_locked(ctx: &Ctx) -> Option<()> {
    if read_db(ctx, has_agents).await? {
        return Some(());
    }
    write_db(ctx, |tx| seed_if_empty(tx).map(drop)).await
}

fn list_ordered(conn: &Connection) -> rusqlite::Result<Vec<Row>> {
    conn.prepare(&format!(
        "select {COLUMNS} from \"host_agent_configs\" where {NOT_A_ROLE} order by \"host_agent_configs\".\"display_order\" asc"
    ))?
    .query_map([], row)?
    .collect()
}

/// `getRow`.
fn get_row(conn: &Connection, id: &str) -> rusqlite::Result<Option<Row>> {
    conn.query_row(
        &format!(
            "select {COLUMNS} from \"host_agent_configs\" where \"host_agent_configs\".\"id\" = ?1 and {NOT_A_ROLE} limit 1"
        ),
        [id],
        row,
    )
    .optional()
}

/// `isNineRouterConfig`: the configuration that runs Claude Code against a 9Router server. A
/// custom provider (with a Keychain key) is never 9Router, whatever its name.
fn is_nine_router(row: &Row) -> bool {
    row.preset_id == "claude"
        && nine_router_label(&row.label)
        && parse_env(&row.env_json).is_ok_and(|env| {
            env.get(KEY_ENV)
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
        })
}

/// Whether a configuration's name says 9Router (`isNineRouterConfig`).
pub(crate) fn nine_router_label(label: &str) -> bool {
    static NINE_ROUTER: LazyLock<Option<regex::Regex>> =
        LazyLock::new(|| regex::Regex::new(r"(?i)9\s*router").ok());
    NINE_ROUTER.as_ref().is_some_and(|r| r.is_match(label))
}

/// The agents set up here, as a backup order names them, with their config: each preset, and
/// `9router`.
pub(crate) fn chat_providers(conn: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    Ok(list_ordered(conn)?
        .into_iter()
        .map(|row| {
            let provider = if is_nine_router(&row) {
                NINE_ROUTER.into()
            } else {
                row.preset_id
            };
            (provider, row.id)
        })
        .collect())
}

/// 9Router's key in a backup order.
pub(crate) const NINE_ROUTER: &str = "9router";

/// What a saved configuration adds to a chat.
#[derive(Default)]
pub(crate) struct ChatEnv {
    pub(crate) env: Map<String, Value>,
    /// For a Claude chat on a gateway, the provider it is on: `9router`, or the configuration's
    /// id for a custom one.
    pub(crate) gateway: Option<String>,
}

/// `chatLaunchPresetId`: whether a chat on this configuration runs the agent of `preset`. A custom
/// provider is the CLI its command runs.
fn runs(row: &Row, preset: &str) -> bool {
    let program = row
        .command
        .split_whitespace()
        .next()
        .and_then(|command| command.rsplit(['/', '\\']).next())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let program = program.strip_suffix(".exe").unwrap_or(&program);
    let runs = if program == "omp" {
        "omp"
    } else if row.preset_id.starts_with("custom") && matches!(program, "claude" | "codex") {
        program
    } else {
        &row.preset_id
    };
    runs == preset
}

/// How a stopped chat opens again.
pub(super) struct Reopened {
    /// The configuration it ran under; without one, the default account.
    pub(super) config: Option<String>,
    pub(super) label: String,
    /// Why it left its configuration, for the person who opens it.
    pub(super) notice: Option<String>,
}

/// `storedChatConfig` and the target `sessions.resume` picks with it. `None` when no
/// configuration runs the agent.
pub(super) fn reopened(
    conn: &Connection,
    stored: Option<&str>,
    preset: &str,
) -> rusqlite::Result<Option<Reopened>> {
    let row = stored.map(|id| get_row(conn, id)).transpose()?.flatten();
    if let Some(row) = row.as_ref().filter(|row| runs(row, preset)) {
        return Ok(Some(Reopened {
            config: Some(row.id.clone()),
            label: row.label.clone(),
            notice: None,
        }));
    }
    let notice = stored.map(|_| {
        let gone = row.map_or_else(
            || "The agent this chat ran under was deleted".to_owned(),
            |row| format!("Agent \"{}\" no longer runs this chat's CLI", row.label),
        );
        format!("{gone}, so the chat resumed on the default {preset} account.")
    });
    for row in list_ordered(conn)? {
        // A custom provider shares Claude's preset, and only its own id may send work to it.
        let env = parse_env(&row.env_json).map_err(|_| unheld())?;
        if row.preset_id == preset && env.get(KEY_ENV).is_none_or(|key| key == "") {
            return Ok(runs(&row, preset).then_some(Reopened {
                config: None,
                label: row.label,
                notice,
            }));
        }
    }
    Ok(None)
}

/// The configuration a chat with `preset` runs under when it names none (agent_config_id NULL):
/// the first in order of that preset without a provider key, as [`reopened`] picks it.
pub(crate) fn default_chat_config(
    conn: &Connection,
    preset: &str,
) -> rusqlite::Result<Option<String>> {
    for row in list_ordered(conn)? {
        let env = parse_env(&row.env_json).map_err(|_| unheld())?;
        if row.preset_id == preset && env.get(KEY_ENV).is_none_or(|key| key == "") {
            return Ok(runs(&row, preset).then_some(row.id));
        }
    }
    Ok(None)
}

/// The preset of a saved configuration, if there is one with `id`.
pub(crate) fn preset_of(conn: &Connection, id: &str) -> rusqlite::Result<Option<String>> {
    Ok(get_row(conn, id)?.map(|row| row.preset_id))
}

/// `configEnv`: the env a saved configuration adds to a chat with the agent of `preset`.
pub(crate) fn chat_env(conn: &Connection, id: &str, preset: &str) -> anyhow::Result<ChatEnv> {
    let config = get_row(conn, id)?.filter(|row| runs(row, preset));
    let config = config.ok_or_else(|| anyhow::anyhow!("Not a saved {preset} configuration"))?;
    let env = parse_env(&config.env_json)?;
    let on_gateway =
        preset == "claude" && (env.contains_key("ANTHROPIC_BASE_URL") || env.contains_key(KEY_ENV));
    let gateway = on_gateway.then(|| {
        if is_nine_router(&config) {
            NINE_ROUTER.to_owned()
        } else {
            config.id.clone()
        }
    });
    Ok(ChatEnv { env, gateway })
}

// ── Stored JSON ──────────────────────────────────────────────────────

/// A stored value JavaScript reads and Rust cannot hold: an escaped lone surrogate.
#[derive(Debug)]
pub(super) struct Unheld;

impl std::fmt::Display for Unheld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("stored JSON holds a lone surrogate")
    }
}

impl std::error::Error for Unheld {}

pub(super) fn unheld() -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(Unheld))
}

static LONE_SURROGATE: LazyLock<Option<regex::Regex>> =
    LazyLock::new(|| regex::Regex::new(r"\\u[dD][89a-fA-F][0-9a-fA-F]{2}").ok());

/// `JSON.parse`, or `Err` where JavaScript would read something Rust cannot hold.
fn parse(text: &str) -> Result<Option<Value>, Unheld> {
    match serde_json::from_str(text) {
        Ok(value) => Ok(Some(value)),
        Err(_) if LONE_SURROGATE.as_ref().is_none_or(|re| re.is_match(text)) => Err(Unheld),
        Err(_) => Ok(None),
    }
}

/// `parseArgv`: a stored list of strings, `[]` for anything else.
fn parse_argv(text: &str) -> Result<Vec<String>, Unheld> {
    let Some(Value::Array(items)) = parse(text)? else {
        return Ok(Vec::new());
    };
    Ok(items
        .into_iter()
        .map(|item| match item {
            Value::String(s) => Some(s),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default())
}

/// Keys superjson refuses to send ("Detected property constructor. This is a prototype
/// pollution risk").
const PROTOTYPE_KEYS: [&str; 3] = ["__proto__", "constructor", "prototype"];

/// `parseEnv`: a stored object of strings in JavaScript's key order, `{}` for anything else.
/// A prototype key is `Unheld`: the original's answer with it is superjson's error.
fn parse_env(text: &str) -> Result<Map<String, Value>, Unheld> {
    match parse(text)? {
        Some(Value::Object(map)) if PROTOTYPE_KEYS.iter().any(|k| map.contains_key(*k)) => {
            Err(Unheld)
        }
        Some(Value::Object(map)) if map.values().all(Value::is_string) => {
            Ok(js::property_order(map))
        }
        _ => Ok(Map::new()),
    }
}

/// `JSON.stringify` of strings, lists and objects of strings: serde_json writes them the same
/// way (checked against the original's output in the tests).
fn stringify(value: &Value) -> String {
    value.to_string()
}

fn strings(list: &[String]) -> String {
    stringify(&json!(list))
}

// ── Output ───────────────────────────────────────────────────────────

/// `toOutput`.
fn output(row: &Row) -> Result<Value, Unheld> {
    Ok(json!({
        "id": row.id,
        "presetId": row.preset_id,
        "iconId": row.icon_id,
        "label": row.label,
        "command": row.command,
        "args": parse_argv(&row.args_json)?,
        "promptTransport": row.prompt_transport,
        "promptArgs": parse_argv(&row.prompt_args_json)?,
        "resumeArgs": parse_argv(&row.resume_args_json)?,
        "forkArgs": parse_argv(&row.fork_args_json)?,
        "env": parse_env(&row.env_json)?,
        "order": row.display_order,
    }))
}

fn outputs(rows: &[Row]) -> Result<Value, Unheld> {
    rows.iter()
        .map(output)
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Array)
}

// ── list: defaults seeded ────────────────────────────────────────────

pub(super) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// `rowFromPreset`, inserted.
fn insert_preset(conn: &Connection, preset: &Preset, order: i64, now: i64) -> rusqlite::Result<()> {
    let id = js::random_uuid().ok_or(rusqlite::Error::InvalidQuery)?;
    conn.execute(
        "insert into \"host_agent_configs\" (\"id\", \"preset_id\", \"icon_id\", \"label\", \"command\", \"args_json\", \"prompt_transport\", \"prompt_args_json\", \"resume_args_json\", \"fork_args_json\", \"env_json\", \"display_order\", \"created_at\", \"updated_at\") values (?1, ?2, null, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
        params![
            id,
            preset.preset_id,
            preset.label,
            preset.command,
            strings(&preset.args),
            preset.prompt_transport,
            strings(&preset.prompt_args),
            strings(&preset.resume_args),
            strings(&preset.fork_args),
            stringify(&Value::Object(preset.env.clone())),
            order,
            now
        ],
    )?;
    Ok(())
}

/// `rowMatchesPresetLaunch`.
fn matches_preset(row: &Row, preset: &Preset) -> Result<bool, Unheld> {
    Ok(row.command == preset.command
        && row.prompt_transport == preset.prompt_transport
        && parse_argv(&row.args_json)? == preset.args
        && parse_argv(&row.prompt_args_json)? == preset.prompt_args
        && parse_argv(&row.resume_args_json)? == preset.resume_args)
}

/// `backfillPresetForkArgs`: the rows to give their preset's fork args.
fn backfill_plan(rows: &[Row]) -> Result<Vec<(String, String)>, Unheld> {
    let mut plans = Vec::new();
    for row in rows {
        if !parse_argv(&row.fork_args_json)?.is_empty() {
            continue;
        }
        let Some(preset) = preset(&row.preset_id) else {
            continue;
        };
        if preset.fork_args.is_empty() || !matches_preset(row, preset)? {
            continue;
        }
        plans.push((row.id.clone(), strings(&preset.fork_args)));
    }
    Ok(plans)
}

/// `prepareAgentRows`: seeds the defaults into an empty table, gives untouched presets their
/// fork args. Without `seed` an empty table is left to the original (`refuse_empty`). With it
/// (`ORGANON_NEXT_HOST_REST_2=1`) the check and the seeds hold the write lock together, as the
/// original's every seed does.
fn prepare(conn: &Connection, seed: bool) -> rusqlite::Result<Vec<Row>> {
    let mut rows = list_ordered(conn)?;
    if seed && rows.is_empty() {
        rows = seed_if_empty(conn)?;
    }
    refuse_empty(&rows)?;
    let backfill = backfill_plan(&rows).map_err(|_| unheld())?;
    for (id, fork_args) in &backfill {
        conn.execute(
            "update \"host_agent_configs\" set \"fork_args_json\" = ?1 where \"host_agent_configs\".\"id\" = ?2",
            params![fork_args, id],
        )?;
    }
    if !backfill.is_empty() {
        rows = list_ordered(conn)?;
    }
    Ok(rows)
}

/// `seedDefaultsIfEmpty`, in the caller's write transaction: the rows, with the defaults in an
/// empty table. The rows' times are not in any answer.
pub(super) fn seed_if_empty(conn: &Connection) -> rusqlite::Result<Vec<Row>> {
    let rows = list_ordered(conn)?;
    if !rows.is_empty() {
        return Ok(rows);
    }
    let now = now_ms();
    let seeds = default_seeds().ok_or(rusqlite::Error::InvalidQuery)?;
    for (index, preset) in seeds.iter().enumerate() {
        insert_preset(conn, preset, index as i64, now)?;
    }
    list_ordered(conn)
}

fn value(v: Value) -> Answer {
    Answer::Value(Output::json(v))
}

fn error(code: &str, message: &str, path: &str) -> Answer {
    let (shape, meta) = procedure_error(code, message, path);
    Answer::Error(shape, meta)
}

/// The original seeds an empty table from several procedures, each reading then inserting.
/// Seeding here too could interleave with one of those and seed twice, so an empty table is
/// left to the original, whose single thread cannot race itself.
fn refuse_empty(rows: &[Row]) -> rusqlite::Result<()> {
    if rows.is_empty() {
        return Err(unheld());
    }
    Ok(())
}

pub async fn list(ctx: Ctx) -> Answer {
    if PRESETS.is_none() {
        return Answer::Original;
    }
    // Most lists write nothing: read first, in one snapshot, and take the write lock only when
    // there is work.
    let seed = ctx.next_host_rest_2;
    let read = read_db(&ctx, move |conn| {
        let snapshot = conn.unchecked_transaction()?;
        let rows = list_ordered(&snapshot)?;
        if seed && rows.is_empty() {
            return Ok(None);
        }
        refuse_empty(&rows)?;
        match backfill_plan(&rows) {
            Err(Unheld) => Err(unheld()),
            Ok(plan) if plan.is_empty() => outputs(&rows).map(Some).map_err(|_| unheld()),
            Ok(_) => Ok(None),
        }
    })
    .await;
    match read {
        None => Answer::Original,
        Some(Some(out)) => value(out),
        Some(None) => {
            let written = write_db(&ctx, move |tx| {
                outputs(&prepare(tx, seed)?).map_err(|_| unheld())
            })
            .await;
            written.map_or(Answer::Original, value)
        }
    }
}

// ── Input ────────────────────────────────────────────────────────────

/// `z.string().trim()` then `.min(min)` and `.max(max)`, both in code points.
fn trimmed(value: Option<&Value>, min: usize, max: usize) -> Option<String> {
    let text = js::trim(value?.as_str()?);
    let length = text.chars().count();
    (length >= min && length <= max).then(|| text.to_owned())
}

/// `z.array(z.string())`.
fn string_list(value: Option<&Value>) -> Option<Vec<String>> {
    value?
        .as_array()?
        .iter()
        .map(|v| v.as_str().map(str::to_owned))
        .collect()
}

/// An optional field: absent is `Some(None)`, a bad value `None`.
fn optional<T>(
    value: Option<&Value>,
    parse: impl Fn(Option<&Value>) -> Option<T>,
) -> Option<Option<T>> {
    match value {
        None => Some(None),
        some => parse(some).map(Some),
    }
}

/// `z.record(z.string(), z.string())`: values strings. A prototype key is left to the
/// original: zod drops `__proto__`, and superjson refuses to send back an answer that holds
/// any of them, after the original has written it.
fn env(value: Option<&Value>) -> Option<Map<String, Value>> {
    let map = value?.as_object()?;
    if PROTOTYPE_KEYS.iter().any(|k| map.contains_key(*k)) || !map.values().all(Value::is_string) {
        return None;
    }
    Some(js::property_order(map.clone()))
}

fn transport(value: Option<&Value>) -> Option<String> {
    value?
        .as_str()
        .filter(|t| *t == "argv" || *t == "stdin")
        .map(str::to_owned)
}

const NO_LIMIT: usize = usize::MAX;
/// `MAX_ICON_ID_LENGTH`.
const MAX_ICON_ID: usize = 256 * 1024;

/// `z.string().min(1)`.
fn id(value: Option<&Value>) -> Option<String> {
    value?.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}

// ── add ──────────────────────────────────────────────────────────────

struct Add {
    label: String,
    command: String,
    args: Vec<String>,
    transport: String,
    prompt_args: Vec<String>,
    resume_args: Vec<String>,
    fork_args: Vec<String>,
    env: Map<String, Value>,
    preset_id: Option<String>,
    icon_id: Option<String>,
}

fn add_input(call: &Call) -> Option<Add> {
    let input = super::input::object_with_records(call, &["env"])?;
    Some(Add {
        label: trimmed(input.get("label"), 1, NO_LIMIT)?,
        command: trimmed(input.get("command"), 1, NO_LIMIT)?,
        args: string_list(input.get("args"))?,
        transport: transport(input.get("promptTransport"))?,
        prompt_args: string_list(input.get("promptArgs"))?,
        resume_args: optional(input.get("resumeArgs"), string_list)?.unwrap_or_default(),
        fork_args: optional(input.get("forkArgs"), string_list)?.unwrap_or_default(),
        env: env(input.get("env"))?,
        preset_id: optional(input.get("presetId"), |v| trimmed(v, 1, NO_LIMIT))?,
        icon_id: optional(input.get("iconId"), |v| trimmed(v, 1, MAX_ICON_ID))?,
    })
}

enum Done {
    Value(Value),
    Error(&'static str, String),
}

impl Done {
    fn answer(self, path: &str) -> Answer {
        match self {
            Self::Value(v) => value(v),
            Self::Error(code, message) => error(code, &message, path),
        }
    }
}

pub async fn add(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = add_input(&call) else {
        return Answer::Original;
    };
    let written = write_db(&ctx, move |tx| {
        let existing = list_ordered(tx)?;
        refuse_empty(&existing)?;
        let next = existing
            .iter()
            .map(|r| r.display_order)
            .max()
            .map_or(0, |m| m + 1);
        let id = js::random_uuid().ok_or(rusqlite::Error::InvalidQuery)?;
        let now = now_ms();
        tx.execute(
            "insert into \"host_agent_configs\" (\"id\", \"preset_id\", \"icon_id\", \"label\", \"command\", \"args_json\", \"prompt_transport\", \"prompt_args_json\", \"resume_args_json\", \"fork_args_json\", \"env_json\", \"display_order\", \"created_at\", \"updated_at\") values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)",
            params![
                id,
                input.preset_id.as_deref().unwrap_or("custom"),
                input.icon_id,
                input.label,
                input.command,
                strings(&input.args),
                input.transport,
                strings(&input.prompt_args),
                strings(&input.resume_args),
                strings(&input.fork_args),
                stringify(&Value::Object(input.env.clone())),
                next,
                now,
            ],
        )?;
        let created = get_row(tx, &id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        output(&created).map(Done::Value).map_err(|_| unheld())
    })
    .await;
    written.map_or(Answer::Original, |done| done.answer(&call.path))
}

// ── update ───────────────────────────────────────────────────────────

#[derive(Default)]
struct Patch {
    label: Option<String>,
    command: Option<String>,
    args: Option<Vec<String>>,
    transport: Option<String>,
    prompt_args: Option<Vec<String>>,
    resume_args: Option<Vec<String>>,
    fork_args: Option<Vec<String>>,
    env: Option<Map<String, Value>>,
    /// `Some(None)` clears the icon.
    icon_id: Option<Option<String>>,
}

fn update_input(call: &Call) -> Option<(String, Patch)> {
    let input = super::input::object_with_records(call, &["patch.env"])?;
    let id = id(input.get("id"))?;
    let p = input.get("patch")?.as_object()?;
    let patch = Patch {
        label: optional(p.get("label"), |v| trimmed(v, 1, NO_LIMIT))?,
        command: optional(p.get("command"), |v| trimmed(v, 1, NO_LIMIT))?,
        args: optional(p.get("args"), string_list)?,
        transport: optional(p.get("promptTransport"), transport)?,
        prompt_args: optional(p.get("promptArgs"), string_list)?,
        resume_args: optional(p.get("resumeArgs"), string_list)?,
        fork_args: optional(p.get("forkArgs"), string_list)?,
        env: optional(p.get("env"), env)?,
        icon_id: optional(p.get("iconId"), |v| match v {
            Some(Value::Null) => Some(None),
            v => trimmed(v, 1, MAX_ICON_ID).map(Some),
        })?,
    };
    // The refine: at least one field.
    let any = patch.label.is_some()
        || patch.command.is_some()
        || patch.args.is_some()
        || patch.transport.is_some()
        || patch.prompt_args.is_some()
        || patch.resume_args.is_some()
        || patch.fork_args.is_some()
        || patch.env.is_some()
        || patch.icon_id.is_some();
    any.then_some((id, patch))
}

fn not_found(id: &str) -> Done {
    Done::Error("NOT_FOUND", format!("Host agent config not found: {id}"))
}

pub async fn update(ctx: Ctx, call: Call) -> Answer {
    let Some((id, patch)) = update_input(&call) else {
        return Answer::Original;
    };
    let written = write_db(&ctx, move |tx| {
        if get_row(tx, &id)?.is_none() {
            return Ok(not_found(&id));
        }
        let mut sets: Vec<(&str, rusqlite::types::Value)> = Vec::new();
        use rusqlite::types::Value as Sql;
        let text = |s: &str| Sql::Text(s.to_owned());
        if let Some(v) = &patch.label {
            sets.push(("label", text(v)));
        }
        if let Some(v) = &patch.command {
            sets.push(("command", text(v)));
        }
        if let Some(v) = &patch.args {
            sets.push(("args_json", Sql::Text(strings(v))));
        }
        if let Some(v) = &patch.transport {
            sets.push(("prompt_transport", text(v)));
        }
        if let Some(v) = &patch.prompt_args {
            sets.push(("prompt_args_json", Sql::Text(strings(v))));
        }
        if let Some(v) = &patch.resume_args {
            sets.push(("resume_args_json", Sql::Text(strings(v))));
        }
        if let Some(v) = &patch.fork_args {
            sets.push(("fork_args_json", Sql::Text(strings(v))));
        }
        if let Some(v) = &patch.env {
            sets.push(("env_json", Sql::Text(stringify(&Value::Object(v.clone())))));
        }
        if let Some(v) = &patch.icon_id {
            sets.push(("icon_id", v.as_deref().map_or(Sql::Null, text)));
        }
        sets.push(("updated_at", Sql::Integer(now_ms())));
        let assignments = sets
            .iter()
            .enumerate()
            .map(|(i, (c, _))| format!("\"{c}\" = ?{}", i + 1))
            .collect::<Vec<_>>()
            .join(", ");
        let mut values: Vec<Sql> = sets.into_iter().map(|(_, v)| v).collect();
        values.push(Sql::Text(id.clone()));
        tx.execute(
            &format!(
                "update \"host_agent_configs\" set {assignments} where \"host_agent_configs\".\"id\" = ?{}",
                values.len()
            ),
            rusqlite::params_from_iter(values),
        )?;
        let updated = get_row(tx, &id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        output(&updated).map(Done::Value).map_err(|_| unheld())
    })
    .await;
    written.map_or(Answer::Original, |done| done.answer(&call.path))
}

// ── restoreDefault, remove ───────────────────────────────────────────

fn id_input(call: &Call) -> Option<String> {
    id(super::input::object(call)?.get("id"))
}

pub async fn restore_default(ctx: Ctx, call: Call) -> Answer {
    // Without the presets every id would read as having no bundled default.
    let (Some(id), Some(_)) = (id_input(&call), PRESETS.as_ref()) else {
        return Answer::Original;
    };
    let written = write_db(&ctx, move |tx| {
        let Some(existing) = get_row(tx, &id)? else {
            return Ok(not_found(&id));
        };
        let Some(preset) = preset(&existing.preset_id) else {
            return Ok(Done::Error(
                "BAD_REQUEST",
                format!("Agent config '{id}' has no bundled default"),
            ));
        };
        tx.execute(
            "update \"host_agent_configs\" set \"icon_id\" = null, \"label\" = ?1, \"command\" = ?2, \"args_json\" = ?3, \"prompt_transport\" = ?4, \"prompt_args_json\" = ?5, \"resume_args_json\" = ?6, \"fork_args_json\" = ?7, \"env_json\" = ?8, \"updated_at\" = ?9 where \"host_agent_configs\".\"id\" = ?10",
            params![
                preset.label,
                preset.command,
                strings(&preset.args),
                preset.prompt_transport,
                strings(&preset.prompt_args),
                strings(&preset.resume_args),
                strings(&preset.fork_args),
                stringify(&Value::Object(preset.env.clone())),
                now_ms(),
                id
            ],
        )?;
        let restored = get_row(tx, &id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        output(&restored).map(Done::Value).map_err(|_| unheld())
    })
    .await;
    written.map_or(Answer::Original, |done| done.answer(&call.path))
}

pub async fn remove(ctx: Ctx, call: Call) -> Answer {
    let Some(id) = id_input(&call) else {
        return Answer::Original;
    };
    let written = write_db(&ctx, move |tx| {
        if get_row(tx, &id)?.is_none() {
            return Ok(not_found(&id));
        }
        tx.execute(
            "delete from \"host_agent_configs\" where \"host_agent_configs\".\"id\" = ?1",
            [&id],
        )?;
        Ok(Done::Value(json!({ "success": true })))
    })
    .await;
    written.map_or(Answer::Original, |done| done.answer(&call.path))
}

// ── reorder, resetToDefaults ─────────────────────────────────────────

pub async fn reorder(ctx: Ctx, call: Call) -> Answer {
    let ids = super::input::object(&call).and_then(|input| {
        input
            .get("ids")?
            .as_array()?
            .iter()
            .map(|v| id(Some(v)))
            .collect::<Option<Vec<String>>>()
    });
    let Some(ids) = ids.filter(|ids| !ids.is_empty()) else {
        return Answer::Original;
    };
    let written = write_db(&ctx, move |tx| {
        let existing: BTreeSet<String> = list_ordered(tx)?.into_iter().map(|r| r.id).collect();
        let given: BTreeSet<&String> = ids.iter().collect();
        if given.len() != ids.len() {
            return Ok(Done::Error("BAD_REQUEST", "Reorder ids must be unique".into()));
        }
        if existing.len() != given.len() || ids.iter().any(|id| !existing.contains(id)) {
            return Ok(Done::Error(
                "BAD_REQUEST",
                "Reorder ids must match existing configs exactly".into(),
            ));
        }
        let now = now_ms();
        for (index, id) in ids.iter().enumerate() {
            tx.execute(
                "update \"host_agent_configs\" set \"display_order\" = ?1, \"updated_at\" = ?2 where \"host_agent_configs\".\"id\" = ?3",
                params![index as i64, now, id],
            )?;
        }
        outputs(&list_ordered(tx)?)
            .map(Done::Value)
            .map_err(|_| unheld())
    })
    .await;
    written.map_or(Answer::Original, |done| done.answer(&call.path))
}

pub async fn reset_to_defaults(ctx: Ctx) -> Answer {
    if PRESETS.is_none() {
        return Answer::Original;
    }
    let written = write_db(&ctx, |tx| {
        refuse_empty(&list_ordered(tx)?)?;
        tx.execute("delete from \"host_agent_configs\"", [])?;
        let now = now_ms();
        let seeds = default_seeds().ok_or(rusqlite::Error::InvalidQuery)?;
        for (index, preset) in seeds.iter().enumerate() {
            insert_preset(tx, preset, index as i64, now)?;
        }
        outputs(&list_ordered(tx)?).map_err(|_| unheld())
    })
    .await;
    written.map_or(Answer::Original, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch host database with the agent table as the migrations leave it.
    fn agents_db(extra: &[(&str, &str)]) -> (tempfile::TempDir, Ctx) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let db = dir.path().join("host.db");
        let conn = Connection::open(&db).unwrap_or_else(|e| panic!("{e}"));
        conn.execute_batch(
            "pragma journal_mode = wal;
             create table host_agent_configs (id text primary key not null, preset_id text not null,
               label text not null, command text not null, args_json text default '[]' not null,
               prompt_transport text not null, prompt_args_json text default '[]' not null,
               env_json text default '{}' not null, display_order integer not null,
               created_at integer not null, updated_at integer not null, icon_id text,
               resume_args_json text default '[]' not null, fork_args_json text default '[]' not null,
               parent_id text, role_key text);",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let db = db.to_string_lossy().into_owned();
        let mut pairs = vec![("HOST_DB_PATH", db.as_str())];
        pairs.extend_from_slice(extra);
        (dir, super::super::tests::ctx(&pairs))
    }

    #[tokio::test]
    async fn capabilities_seed_an_empty_table_and_name_the_agents_that_chat() {
        use super::super::installed_agents::{capabilities, launches_chat};
        let (_dir, ctx) = agents_db(&[]);
        let Some(db) = ctx.db_path.clone() else {
            panic!("no database");
        };
        let conn = Connection::open(db).unwrap_or_else(|e| panic!("{e}"));
        assert!(launches_chat(&conn, "claude").unwrap_or_else(|e| panic!("{e}")));
        let seeded = list_ordered(&conn).unwrap_or_else(|e| panic!("{e}")).len();
        assert_eq!(seeded, default_seeds().unwrap_or_default().len());
        for agent in ["pi", "no-such-agent"] {
            assert!(
                !launches_chat(&conn, agent).unwrap_or_else(|e| panic!("{e}")),
                "{agent}"
            );
        }
        // Without the chat runtime nothing runs as a chat.
        let call = crate::trpc::Call {
            path: "sessions.capabilities".into(),
            input: Some(json!({"json": {"agent": "claude"}})),
        };
        let Answer::Value(Output::Value { json, .. }) =
            capabilities(ctx, call, super::super::Caller::default()).await
        else {
            panic!("not answered");
        };
        assert_eq!(json, json!({"supported": false}));
    }

    #[test]
    fn a_table_seeded_after_the_snapshot_is_not_seeded_again() {
        let (_dir, ctx) = agents_db(&[]);
        let Some(db) = ctx.db_path.clone() else {
            panic!("no database");
        };
        let conn = Connection::open(db).unwrap_or_else(|e| panic!("{e}"));
        // The original seeds between this host's empty snapshot and its write.
        let seeds = default_seeds().unwrap_or_default();
        for (index, preset) in seeds.iter().enumerate() {
            insert_preset(&conn, preset, index as i64, 1).unwrap_or_else(|e| panic!("{e}"));
        }
        let rows = prepare(&conn, true).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(rows.len(), seeds.len());
    }

    #[tokio::test]
    async fn an_empty_table_is_seeded_here_only_with_the_flag() {
        let (_dir, off) = agents_db(&[]);
        assert!(matches!(list(off).await, Answer::Original));

        let (_dir, on) = agents_db(&[("ORGANON_NEXT_HOST_REST_2", "1")]);
        let Answer::Value(Output::Value { json: first, .. }) = list(on.clone()).await else {
            panic!("not answered");
        };
        let seeded: Vec<&str> = first
            .as_array()
            .map(|rows| rows.iter().filter_map(|r| r["presetId"].as_str()).collect())
            .unwrap_or_default();
        let expected: Vec<&str> = default_seeds()
            .unwrap_or_default()
            .iter()
            .map(|p| p.preset_id.as_str())
            .collect();
        assert!(!expected.is_empty());
        assert_eq!(seeded, expected);
        assert_eq!(first[0]["order"], json!(0));
        // Seeded once: the next list reads the same rows.
        let Answer::Value(Output::Value { json: again, .. }) = list(on).await else {
            panic!("not answered");
        };
        assert_eq!(again, first);
    }

    #[test]
    fn the_default_chat_configuration_is_the_first_without_a_provider_key() {
        let (_dir, ctx) = agents_db(&[]);
        let conn = Connection::open(ctx.db_path.clone().unwrap()).unwrap();
        for (id, preset, env, order) in [
            ("keyed", "claude", format!(r#"{{"{KEY_ENV}":"acct-1"}}"#), 0),
            ("main", "claude", "{}".to_owned(), 1),
            ("second", "claude", "{}".to_owned(), 2),
            ("codex", "codex", "{}".to_owned(), 3),
        ] {
            conn.execute(
                "insert into host_agent_configs (id, preset_id, label, command, prompt_transport, env_json, display_order, created_at, updated_at) values (?1, ?2, ?1, ?2, 'argv', ?3, ?4, 1, 1)",
                rusqlite::params![id, preset, env, order],
            )
            .unwrap();
        }
        assert_eq!(
            default_chat_config(&conn, "claude").unwrap().as_deref(),
            Some("main")
        );
        assert_eq!(
            default_chat_config(&conn, "codex").unwrap().as_deref(),
            Some("codex")
        );
        assert_eq!(default_chat_config(&conn, "agy").unwrap(), None);
        assert_eq!(
            preset_of(&conn, "second").unwrap().as_deref(),
            Some("claude")
        );
        assert_eq!(preset_of(&conn, "gone").unwrap(), None);
    }

    #[test]
    fn a_custom_provider_named_9router_is_not_9router() {
        let config = |label: &str, env_json: &str| Row {
            id: "c".into(),
            preset_id: "claude".into(),
            icon_id: None,
            label: label.into(),
            command: "claude".into(),
            args_json: "[]".into(),
            prompt_transport: "argv".into(),
            prompt_args_json: "[]".into(),
            resume_args_json: "[]".into(),
            fork_args_json: "[]".into(),
            env_json: env_json.into(),
            display_order: 0,
        };
        assert!(is_nine_router(&config(
            "9Router",
            r#"{"ANTHROPIC_BASE_URL":"http://localhost:20128"}"#
        )));
        assert!(!is_nine_router(&config(
            "9Router local",
            &format!(r#"{{"{KEY_ENV}":"acct-1"}}"#)
        )));
        assert!(!is_nine_router(&config("Qwen", "{}")));
    }

    #[derive(Deserialize)]
    struct Vector {
        value: Option<String>,
        entries: Option<Vec<(String, String)>>,
        json: String,
    }

    #[derive(Deserialize)]
    struct Vectors {
        stringify: Vec<Vector>,
    }

    #[test]
    fn the_presets_load_and_every_seed_is_a_preset() {
        let seeds = default_seeds().unwrap_or_default();
        assert_eq!(seeds.len(), 22);
        assert_eq!(seeds[0].preset_id, "claude");
        assert!(preset("pdev").is_none());
    }

    #[test]
    fn stored_json_is_written_as_javascript_writes_it() {
        let vectors: Vectors = serde_json::from_str(include_str!("host_agent_presets.json"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(vectors.stringify.len() >= 7);
        for v in vectors.stringify {
            let written = match (v.value, v.entries) {
                (Some(value), _) => strings(&[value]),
                (None, Some(entries)) => {
                    let map: Map<String, Value> =
                        entries.into_iter().map(|(k, v)| (k, json!(v))).collect();
                    stringify(&Value::Object(js::property_order(map)))
                }
                (None, None) => panic!("empty vector"),
            };
            assert_eq!(written, v.json);
        }
    }

    #[test]
    fn stored_lists_read_as_parse_argv_reads_them() {
        assert_eq!(
            parse_argv(r#"["a","b"]"#).ok(),
            Some(vec!["a".into(), "b".into()])
        );
        assert_eq!(parse_argv(r#"["a",1]"#).ok(), Some(vec![]));
        assert_eq!(parse_argv("not json").ok(), Some(vec![]));
        assert_eq!(parse_argv(r#"{"a":"b"}"#).ok(), Some(vec![]));
        assert_eq!(parse_argv(r#"["😀"]"#).ok(), Some(vec!["😀".into()]));
        assert!(parse_argv(r#"["\ud800"]"#).is_err());
        assert_eq!(
            parse_env(r#"{"b":"x","1":"y"}"#)
                .ok()
                .map(|m| m.keys().cloned().collect::<Vec<_>>()),
            Some(vec!["1".to_owned(), "b".to_owned()])
        );
        assert_eq!(parse_env(r#"{"a":1}"#).ok(), Some(Map::new()));
    }

    #[test]
    fn a_prototype_key_in_env_goes_to_the_original() {
        for key in PROTOTYPE_KEYS {
            assert!(parse_env(&format!(r#"{{"{key}":"x"}}"#)).is_err(), "{key}");
            assert!(env(Some(&json!({ key: "x" }))).is_none(), "{key}");
        }
        assert!(env(Some(&json!({ "PATH": "x" }))).is_some());
    }

    #[test]
    fn input_follows_the_zod_schema() {
        let call = |json: Value| Call {
            path: "settings.agentConfigs.add".into(),
            input: Some(json!({ "json": json })),
        };
        let base = json!({
            "label": " Dev ", "command": " claude ", "args": [], "promptTransport": "argv",
            "promptArgs": [], "env": { "B": "1", "2": "x" },
        });
        let add = add_input(&call(base.clone())).unwrap_or_else(|| panic!("valid input"));
        assert_eq!(
            (add.label.as_str(), add.command.as_str()),
            ("Dev", "claude")
        );
        assert_eq!(add.env.keys().collect::<Vec<_>>(), ["2", "B"]);
        for (key, bad) in [
            ("label", json!("  ")),
            ("args", json!(["a", 1])),
            ("promptTransport", json!("pipe")),
            ("resumeArgs", json!(null)),
            ("presetId", json!(null)),
            ("iconId", json!(" ")),
            ("env", json!({ "__proto__": "x" })),
            ("env", json!({ "A": 1 })),
        ] {
            let mut input = base.clone();
            input[key] = bad;
            assert!(add_input(&call(input)).is_none(), "{key}");
        }
        let update = |patch: Value| Call {
            path: "settings.agentConfigs.update".into(),
            input: Some(json!({ "json": { "id": "x", "patch": patch } })),
        };
        assert!(update_input(&update(json!({}))).is_none());
        assert!(update_input(&update(json!({ "other": 1 }))).is_none());
        let clear = update_input(&update(json!({ "iconId": null })));
        assert!(clear.is_some_and(|(_, p)| p.icon_id == Some(None)));
    }

    #[test]
    fn a_random_uuid_is_version_4() {
        let id = js::random_uuid().unwrap_or_default();
        let re = regex::Regex::new(
            "^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(re.is_match(&id), "{id}");
        assert_ne!(js::random_uuid(), js::random_uuid());
    }
}
