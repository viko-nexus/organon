//! `settings.agentConfigs` (trpc/router/settings/agent-configs.ts, with
//! terminal-agents/agent-roles.ts and role-providers.ts): the agents this host launches, and
//! their roles. The bundled presets come from `host_agent_presets.json`, which
//! app-rs/scripts/host-agent-presets.ts writes from the TypeScript.
//!
//! Every write runs in one transaction. Input zod would refuse goes back to the original, and
//! so does a stored value Rust cannot hold (an escaped lone surrogate in stored JSON).

use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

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

/// Whether the bundled presets loaded.
pub(super) fn ready() -> bool {
    PRESETS.is_some()
}

/// `getPresetById`.
fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.as_ref()?.presets.iter().find(|p| p.preset_id == id)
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
    pub(super) display_order: i64,
    pub(super) parent_id: Option<String>,
    pub(super) role_key: Option<String>,
}

impl Row {
    /// JavaScript truthiness: an empty string is no parent.
    pub(super) fn parent(&self) -> Option<&str> {
        self.parent_id.as_deref().filter(|p| !p.is_empty())
    }
}

const COLUMNS: &str = "\"id\", \"preset_id\", \"icon_id\", \"label\", \"command\", \"args_json\", \"prompt_transport\", \"prompt_args_json\", \"resume_args_json\", \"fork_args_json\", \"env_json\", \"display_order\", \"parent_id\", \"role_key\"";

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
        parent_id: r.get(12)?,
        role_key: r.get(13)?,
    })
}

/// `listOrdered`.
pub(super) fn list_ordered(conn: &Connection) -> rusqlite::Result<Vec<Row>> {
    conn.prepare(&format!(
        "select {COLUMNS} from \"host_agent_configs\" order by \"host_agent_configs\".\"display_order\" asc"
    ))?
    .query_map([], row)?
    .collect()
}

/// `getRow`.
pub(super) fn get_row(conn: &Connection, id: &str) -> rusqlite::Result<Option<Row>> {
    conn.query_row(
        &format!(
            "select {COLUMNS} from \"host_agent_configs\" where \"host_agent_configs\".\"id\" = ?1 limit 1"
        ),
        [id],
        row,
    )
    .optional()
}

/// The agents set up here, as a backup order names them, with their config: each preset, and
/// `9router` for the one that runs Claude Code against a 9Router server (`isNineRouterConfig`).
pub(crate) fn chat_providers(conn: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    static NINE_ROUTER: LazyLock<Option<regex::Regex>> =
        LazyLock::new(|| regex::Regex::new(r"(?i)9\s*router").ok());
    Ok(list_ordered(conn)?
        .into_iter()
        .filter(|row| row.parent().is_none())
        .map(|row| {
            let router = row.preset_id == "claude"
                && NINE_ROUTER.as_ref().is_some_and(|r| r.is_match(&row.label));
            let provider = if router {
                "9router".into()
            } else {
                row.preset_id
            };
            (provider, row.id)
        })
        .collect())
}

/// `configEnv`: the env a saved configuration adds to a chat with the agent of `preset`.
// shortcut: a role, or a Claude gateway (its model list and Keychain key), is refused, so its
// chat stays with Node; step 6a brings roles.
pub(crate) fn chat_env(
    conn: &Connection,
    id: &str,
    preset: &str,
) -> anyhow::Result<Map<String, Value>> {
    let config = get_row(conn, id)?.filter(|row| {
        // `chatLaunchPresetId`: a custom provider is the CLI its command runs.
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
        runs == preset && row.parent().is_none()
    });
    let config = config.ok_or_else(|| anyhow::anyhow!("Not a saved {preset} configuration"))?;
    let env = parse_env(&config.env_json)?;
    anyhow::ensure!(
        !env.contains_key("ANTHROPIC_BASE_URL") && !env.contains_key("ORGANON_PROVIDER_KEY"),
        "A gateway configuration is not supported in this host"
    );
    Ok(env)
}

/// `disabledRoleKeys`.
fn disabled_role_keys(conn: &Connection) -> rusqlite::Result<BTreeSet<String>> {
    conn.prepare("select \"key\" from \"host_roles\" where \"host_roles\".\"enabled\" = 0")?
        .query_map([], |r| r.get(0))?
        .collect()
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

/// `toOutput`, with `effectiveAgentRow` for a role whose provider is there.
fn output(row: &Row, parent: Option<&Row>, disabled: &BTreeSet<String>) -> Result<Value, Unheld> {
    let provider = parent.filter(|_| row.parent().is_some());
    let (preset_id, icon_id, command, args, transport, prompt, resume, fork, env) = match provider {
        None => (
            &row.preset_id,
            row.icon_id.clone(),
            &row.command,
            parse_argv(&row.args_json)?,
            &row.prompt_transport,
            &row.prompt_args_json,
            &row.resume_args_json,
            &row.fork_args_json,
            parse_env(&row.env_json)?,
        ),
        Some(p) => {
            let mut args = parse_argv(&p.args_json)?;
            args.extend(parse_argv(&row.args_json)?);
            let mut env = parse_env(&p.env_json)?;
            env.extend(parse_env(&row.env_json)?);
            (
                &p.preset_id,
                row.icon_id.clone().or_else(|| p.icon_id.clone()),
                &p.command,
                args,
                &p.prompt_transport,
                &p.prompt_args_json,
                &p.resume_args_json,
                &p.fork_args_json,
                js::property_order(env),
            )
        }
    };
    let role_key = row.role_key.as_deref().filter(|k| !k.is_empty());
    Ok(json!({
        "id": row.id,
        "presetId": preset_id,
        "iconId": icon_id,
        "label": row.label,
        "command": command,
        "args": args,
        "promptTransport": transport,
        "promptArgs": parse_argv(prompt)?,
        "resumeArgs": parse_argv(resume)?,
        "forkArgs": parse_argv(fork)?,
        "env": env,
        "order": row.display_order,
        "parentId": row.parent_id,
        "roleArgs": if row.parent().is_some() { parse_argv(&row.args_json)? } else { Vec::new() },
        "roleKey": row.role_key,
        "roleEnabled": !role_key.is_some_and(|k| disabled.contains(k)),
    }))
}

/// `toOutputs`: each role with its provider from the same list.
fn outputs(rows: &[Row], disabled: &BTreeSet<String>) -> Result<Value, Unheld> {
    let by_id: HashMap<&str, &Row> = rows.iter().map(|r| (r.id.as_str(), r)).collect();
    rows.iter()
        .map(|r| output(r, r.parent().and_then(|p| by_id.get(p).copied()), disabled))
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Array)
}

/// `outputFor`: one row, its provider read from the database.
fn output_for(conn: &Connection, row: &Row) -> rusqlite::Result<Value> {
    let parent = match row.parent() {
        Some(id) => get_row(conn, id)?,
        None => None,
    };
    output(row, parent.as_ref(), &disabled_role_keys(conn)?).map_err(|_| unheld())
}

// ── list: defaults seeded, older roles adopted ───────────────────────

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
        if row.parent().is_some() || !parse_argv(&row.fork_args_json)?.is_empty() {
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

/// `roleOwnArgs`.
fn role_own_args(row_args: &[String], parent_args: &[String]) -> Vec<String> {
    if !parent_args.is_empty() && row_args.starts_with(parent_args) {
        row_args[parent_args.len()..].to_vec()
    } else {
        row_args.to_vec()
    }
}

struct LegacyPlan {
    id: String,
    parent_id: String,
    preset_id: String,
    args: Vec<String>,
}

/// `planLegacyRoleAdoption`.
fn legacy_plan(rows: &[Row]) -> Result<Vec<LegacyPlan>, Unheld> {
    let mut providers: Vec<&Row> = rows
        .iter()
        .filter(|r| r.parent().is_none() && r.preset_id != "custom")
        .collect();
    providers.sort_by_key(|r| r.display_order);
    let mut plans = Vec::new();
    for row in rows {
        if row.parent().is_some() || row.preset_id != "custom" {
            continue;
        }
        let args = parse_argv(&row.args_json)?;
        if !args
            .iter()
            .any(|a| a == "--agent" || a.starts_with("--agent="))
        {
            continue;
        }
        let Some(provider) = providers.iter().find(|p| p.command == row.command) else {
            continue;
        };
        plans.push(LegacyPlan {
            id: row.id.clone(),
            parent_id: provider.id.clone(),
            preset_id: provider.preset_id.clone(),
            args: role_own_args(&args, &parse_argv(&provider.args_json)?),
        });
    }
    Ok(plans)
}

/// `slugifyRoleKey`.
pub(super) fn slugify_role_key(label: &str) -> String {
    let lower = label.to_lowercase();
    let mut slug = String::new();
    let mut gap = false;
    for c in lower.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if gap {
                slug.push('-');
            }
            gap = false;
            slug.push(c);
        } else {
            gap = true;
        }
    }
    // A leading gap is dropped above; a trailing one was never written.
    let slug = slug.trim_start_matches('-').to_owned();
    if slug.is_empty() {
        "agent".into()
    } else {
        slug
    }
}

/// `claudeAgentName`.
fn claude_agent_name(args: &[String]) -> Option<String> {
    if let Some(i) = args.iter().position(|a| a == "--agent") {
        return args.get(i + 1).cloned();
    }
    args.iter()
        .find_map(|a| a.strip_prefix("--agent=").map(str::to_owned))
}

pub(super) fn is_role_key(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// `planRoleKeyAdoption`: `(id, key, label)`.
fn role_key_plan(rows: &[Row]) -> Result<Vec<(String, String, String)>, Unheld> {
    let mut plans = Vec::new();
    for row in rows {
        if row.parent().is_none() || row.role_key.as_deref().is_some_and(|k| !k.is_empty()) {
            continue;
        }
        let name = if row.preset_id == "claude" {
            claude_agent_name(&parse_argv(&row.args_json)?)
        } else {
            None
        };
        let key = name
            .filter(|n| is_role_key(n))
            .unwrap_or_else(|| slugify_role_key(&row.label));
        plans.push((row.id.clone(), key, row.label.clone()));
    }
    Ok(plans)
}

/// Whether `prepareAgentRows` would write anything for these rows.
pub(super) fn needs_preparing(rows: &[Row]) -> Result<bool, Unheld> {
    if !backfill_plan(rows)?.is_empty() || !legacy_plan(rows)?.is_empty() {
        return Ok(true);
    }
    Ok(!role_key_plan(rows)?.is_empty())
}

/// `prepareAgentRows`: seeds the defaults into an empty table, gives untouched presets their
/// fork args, moves legacy `--agent` agents under their provider, and gives role rows an agent.
/// An empty table is left to the original (`refuse_empty`), so seeding is not here.
pub(super) fn prepare(conn: &Connection) -> rusqlite::Result<Vec<Row>> {
    let mut rows = list_ordered(conn)?;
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
    let legacy = legacy_plan(&rows).map_err(|_| unheld())?;
    if !legacy.is_empty() {
        let now = now_ms();
        for plan in &legacy {
            conn.execute(
                "update \"host_agent_configs\" set \"preset_id\" = ?1, \"args_json\" = ?2, \"updated_at\" = ?3, \"parent_id\" = ?4 where \"host_agent_configs\".\"id\" = ?5",
                params![plan.preset_id, strings(&plan.args), now, plan.parent_id, plan.id],
            )?;
        }
        rows = list_ordered(conn)?;
    }
    let role_keys = role_key_plan(&rows).map_err(|_| unheld())?;
    if !role_keys.is_empty() {
        let now = now_ms();
        let roles: Vec<(String, i64)> = conn
            .prepare("select \"key\", \"display_order\" from \"host_roles\"")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut known: BTreeSet<String> = roles.iter().map(|(k, _)| k.clone()).collect();
        let mut next = roles.iter().map(|(_, o)| *o).max().map_or(0, |m| m + 1);
        for (id, key, label) in &role_keys {
            if !known.contains(key) {
                conn.execute(
                    "insert into \"host_roles\" (\"key\", \"label\", \"display_order\", \"created_at\", \"updated_at\") values (?1, ?2, ?3, ?4, ?4)",
                    params![key, label, next, now],
                )?;
                next += 1;
                known.insert(key.clone());
            }
            conn.execute(
                "update \"host_agent_configs\" set \"updated_at\" = ?1, \"role_key\" = ?2 where \"host_agent_configs\".\"id\" = ?3",
                params![now, key, id],
            )?;
        }
        rows = list_ordered(conn)?;
    }
    Ok(rows)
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
pub(super) fn refuse_empty(rows: &[Row]) -> rusqlite::Result<()> {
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
    let read = read_db(&ctx, |conn| {
        let snapshot = conn.unchecked_transaction()?;
        let rows = list_ordered(&snapshot)?;
        refuse_empty(&rows)?;
        match needs_preparing(&rows) {
            Err(Unheld) => Err(unheld()),
            Ok(true) => Ok(None),
            Ok(false) => {
                let disabled = disabled_role_keys(&snapshot)?;
                outputs(&rows, &disabled).map(Some).map_err(|_| unheld())
            }
        }
    })
    .await;
    match read {
        None => Answer::Original,
        Some(Some(out)) => value(out),
        Some(None) => {
            let written = write_db(&ctx, |tx| {
                let rows = prepare(tx)?;
                outputs(&rows, &disabled_role_keys(tx)?).map_err(|_| unheld())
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
    parent_id: Option<String>,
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
        parent_id: optional(input.get("parentId"), |v| trimmed(v, 1, NO_LIMIT))?,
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
        let parent = match &input.parent_id {
            Some(id) => get_row(tx, id)?,
            None => None,
        };
        if input.parent_id.is_some() && parent.as_ref().is_none_or(|p| p.parent().is_some()) {
            return Ok(Done::Error(
                "BAD_REQUEST",
                "A role must belong to an existing provider agent".into(),
            ));
        }
        let id = js::random_uuid().ok_or(rusqlite::Error::InvalidQuery)?;
        let now = now_ms();
        let (preset_id, command, transport) = match &parent {
            Some(p) => (p.preset_id.clone(), p.command.clone(), p.prompt_transport.clone()),
            None => (
                input.preset_id.clone().unwrap_or_else(|| "custom".into()),
                input.command.clone(),
                input.transport.clone(),
            ),
        };
        tx.execute(
            "insert into \"host_agent_configs\" (\"id\", \"preset_id\", \"icon_id\", \"label\", \"command\", \"args_json\", \"prompt_transport\", \"prompt_args_json\", \"resume_args_json\", \"fork_args_json\", \"env_json\", \"display_order\", \"created_at\", \"updated_at\", \"parent_id\") values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13, ?14)",
            params![
                id,
                preset_id,
                input.icon_id,
                input.label,
                command,
                strings(&input.args),
                transport,
                strings(&input.prompt_args),
                strings(&input.resume_args),
                strings(&input.fork_args),
                stringify(&Value::Object(input.env.clone())),
                next,
                now,
                parent.as_ref().map(|p| p.id.clone()),
            ],
        )?;
        let created = get_row(tx, &id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        output_for(tx, &created).map(Done::Value)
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
        let Some(existing) = get_row(tx, &id)? else {
            return Ok(not_found(&id));
        };
        let launch = patch.command.is_some()
            || patch.transport.is_some()
            || patch.prompt_args.is_some()
            || patch.resume_args.is_some()
            || patch.fork_args.is_some();
        if existing.parent().is_some() && launch {
            return Ok(Done::Error(
                "BAD_REQUEST",
                "A role launches with its provider's command; change the provider instead".into(),
            ));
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
        output_for(tx, &updated).map(Done::Value)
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
        let preset = if existing.parent().is_some() {
            None
        } else {
            preset(&existing.preset_id)
        };
        let Some(preset) = preset else {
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
        output_for(tx, &restored).map(Done::Value)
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
            "delete from \"host_agent_configs\" where (\"host_agent_configs\".\"id\" = ?1 or \"host_agent_configs\".\"parent_id\" = ?1)",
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
        let rows = list_ordered(tx)?;
        outputs(&rows, &disabled_role_keys(tx)?)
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
        let rows = list_ordered(tx)?;
        outputs(&rows, &disabled_role_keys(tx)?).map_err(|_| unheld())
    })
    .await;
    written.map_or(Answer::Original, value)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn role_keys_come_from_the_agent_name_or_the_label() {
        assert_eq!(slugify_role_key("Business Analyst"), "business-analyst");
        assert_eq!(slugify_role_key("  --Ops!! Lead--  "), "ops-lead");
        assert_eq!(slugify_role_key("Ünïcödé"), "n-c-d");
        assert_eq!(slugify_role_key("!!!"), "agent");
        let args = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            claude_agent_name(&args(&["--agent", "dev"])),
            Some("dev".into())
        );
        assert_eq!(claude_agent_name(&args(&["--agent"])), None);
        assert_eq!(claude_agent_name(&args(&["--agent=qa"])), Some("qa".into()));
        assert!(is_role_key("dev_2-x"));
        assert!(!is_role_key("Dev"));
        assert!(!is_role_key("-dev"));
        assert_eq!(
            role_own_args(&args(&["--x", "--agent", "a"]), &args(&["--x"])),
            args(&["--agent", "a"])
        );
        assert_eq!(
            role_own_args(&args(&["--agent", "a"]), &args(&["--x"])),
            args(&["--agent", "a"])
        );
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
