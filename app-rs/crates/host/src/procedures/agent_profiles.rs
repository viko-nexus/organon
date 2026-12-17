//! `agentProfiles.*`: agent profiles after OpenBot (phase 19, D-91, D-94). Each profile is one row
//! of `agent_profiles`, shaped as OpenBot's `projection_agents`: the whole profile as JSON with its
//! id, list order and last change beside it, and OpenBot's field names. Only this host answers
//! these; host-service declares them for the typed client and refuses when this host is off.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{Answer, Ctx, read_db, write_db};
use crate::trpc::{Call, Output, procedure_error};

pub(super) const DEFAULT_ID: &str = "default";
// OpenBot's input limits (packages/contracts/src/input-limits.ts, ipc-agents.ts), counted in
// UTF-16 units as zod counts them.
const NAME_MAX: usize = 80;
const TITLE_MAX: usize = 120;
const DESCRIPTION_MAX: usize = 2_000;
const INSTRUCTIONS_MAX: usize = 32_000;
/// Ours: OpenBot has no rules.
const RULES_MAX: usize = 100;
const RULE_MAX: usize = 500;
const BACKUP_MAX: usize = 8;
const REF_MAX: usize = 200;

pub(super) fn is_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn new_id() -> String {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let digest = Sha256::digest(format!("{nanos}:{}:{count}", std::process::id()));
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn text(value: &Value, max: usize) -> Option<Value> {
    let s = value.as_str()?;
    (s.encode_utf16().count() <= max).then(|| Value::String(s.to_owned()))
}

/// A provider, model, account or effort: `null`, or a non-empty string.
fn reference(value: &Value) -> Option<Value> {
    match value {
        Value::Null => Some(Value::Null),
        Value::String(s) if !s.is_empty() && s.encode_utf16().count() <= REF_MAX => {
            Some(value.clone())
        }
        _ => None,
    }
}

/// OpenBot's `AgentBackupModels`: `{automatic, order}` of at most 8 `AgentBackupModelChoice`.
fn backup_models(value: &Value) -> Option<Value> {
    if value.is_null() {
        return Some(Value::Null);
    }
    let object = value.as_object()?;
    let automatic = object.get("automatic")?.as_bool()?;
    let order = object.get("order")?.as_array()?;
    if order.len() > BACKUP_MAX {
        return None;
    }
    let mut entries = Vec::with_capacity(order.len());
    for entry in order {
        let entry = entry.as_object()?;
        let mut out = Map::new();
        for key in ["provider", "model"] {
            let v = reference(entry.get(key)?).filter(|v| !v.is_null())?;
            out.insert(key.into(), v);
        }
        for key in ["providerAccountId", "reasoningEffort"] {
            out.insert(
                key.into(),
                reference(entry.get(key).unwrap_or(&Value::Null))?,
            );
        }
        entries.push(Value::Object(out));
    }
    Some(json!({ "automatic": automatic, "order": entries }))
}

/// What an agent must ask for first and what it may never do, as Claude Code permission rules
/// (`Bash(gh pr merge *)`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Rules {
    pub(crate) ask: Vec<String>,
    pub(crate) deny: Vec<String>,
}

impl Rules {
    fn parse(value: &Value) -> Option<Self> {
        let list = |key: &str| -> Option<Vec<String>> {
            let rules = value.get(key)?.as_array()?;
            (rules.len() <= RULES_MAX).then_some(())?;
            rules
                .iter()
                .map(|rule| {
                    let rule = rule.as_str()?;
                    let fits = rule.encode_utf16().count() <= RULE_MAX;
                    (fits && !crate::js::trim(rule).is_empty()).then(|| rule.to_owned())
                })
                .collect()
        };
        Some(Self {
            ask: list("ask")?,
            deny: list("deny")?,
        })
    }

    pub(super) fn json(&self) -> Value {
        json!({ "ask": self.ask, "deny": self.deny })
    }

    /// Claude Code's `permissions`. The `rtk` hook rewrites `gh pr merge` to `rtk gh pr merge`
    /// before the rules are matched, and `rtk bypass gh pr merge` runs it as it is, so each command
    /// rule is given in those forms too.
    pub(crate) fn claude_permissions(&self) -> Value {
        let all = |rules: &[String]| -> Vec<String> {
            rules
                .iter()
                .flat_map(|rule| {
                    let command = rule
                        .strip_prefix("Bash(")
                        .filter(|command| !command.starts_with(['*', ')']));
                    let wrapped = command.into_iter().flat_map(|command| {
                        [
                            format!("Bash(rtk {command}"),
                            format!("Bash(rtk * {command}"),
                        ]
                    });
                    std::iter::once(rule.clone()).chain(wrapped)
                })
                .collect()
        };
        json!({ "ask": all(&self.ask), "deny": all(&self.deny) })
    }
}

/// `null` for an agent without rules, which an empty pair of lists also means.
fn rules(value: &Value) -> Option<Value> {
    if value.is_null() {
        return Some(Value::Null);
    }
    let rules = Rules::parse(value)?;
    Some(if rules == Rules::default() {
        Value::Null
    } else {
        rules.json()
    })
}

/// What an agent brings to its chats: its instructions, and its rules when it has any.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Briefing {
    pub(crate) instructions: String,
    pub(crate) rules: Option<Rules>,
}

/// The briefing of the agent a chat runs as; none for a chat without one, or one since deleted.
/// An agent that cannot be read is an error: its chat must not start without its rules.
pub(crate) fn briefing(conn: &Connection, id: Option<&str>) -> anyhow::Result<Briefing> {
    let Some(id) = id else {
        return Ok(Briefing::default());
    };
    let agent = match read(conn, id)? {
        Read::Missing => return Ok(Briefing::default()),
        Read::Broken => anyhow::bail!("The stored profile of agent {id} cannot be read"),
        Read::Found(agent) => agent,
    };
    let rules = match &agent["rules"] {
        Value::Null => None,
        stored => Some(
            Rules::parse(stored)
                .ok_or_else(|| anyhow::anyhow!("The rules of agent {id} cannot be read"))?,
        ),
    };
    let instructions = agent["instructions"].as_str().unwrap_or_default();
    Ok(Briefing {
        instructions: crate::js::trim(instructions).to_owned(),
        rules: rules.filter(|rules| *rules != Rules::default()),
    })
}

/// The profile fields present in `input`, checked as the zod schema does; unknown keys are
/// dropped as zod drops them. `None` when one field is refused.
pub(super) fn fields(input: &Map<String, Value>) -> Option<Map<String, Value>> {
    let mut out = Map::new();
    for (key, value) in input {
        let checked = match key.as_str() {
            "name" => text(value, NAME_MAX)
                .filter(|v| v.as_str().is_some_and(|s| !crate::js::trim(s).is_empty())),
            "title" => text(value, TITLE_MAX),
            "description" => text(value, DESCRIPTION_MAX),
            "provider" | "model" | "reasoningEffort" | "providerAccountId" => reference(value),
            "backupModels" => backup_models(value),
            "instructions" => text(value, INSTRUCTIONS_MAX),
            "rules" => rules(value),
            "access" => value
                .as_str()
                .filter(|s| matches!(*s, "full" | "workspace"))
                .map(|_| value.clone()),
            "busyMessageMode" => value
                .as_str()
                .filter(|s| matches!(*s, "steer" | "queue"))
                .map(|_| value.clone()),
            _ => continue,
        };
        out.insert(key.clone(), checked?);
    }
    Some(out)
}

fn blank(id: &str, name: &str, now: i64) -> Map<String, Value> {
    json!({
        "id": id, "name": name, "title": "", "description": "",
        "instructions": "", "rules": null,
        "provider": null, "model": null, "reasoningEffort": null, "providerAccountId": null,
        "backupModels": null, "access": "full", "busyMessageMode": "steer",
        "createdAt": now, "updatedAt": now,
    })
    .as_object()
    .cloned()
    .unwrap_or_default()
}

fn default_agent() -> Map<String, Value> {
    blank(DEFAULT_ID, "Default", 0)
}

#[derive(Debug, PartialEq)]
enum Read {
    Missing,
    /// `agent_json` that is not this agent's object (a hand edit); never overwritten.
    Broken,
    Found(Map<String, Value>),
}

fn parse(id: &str, text: &str) -> Read {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(mut map)) if map.get("id").and_then(Value::as_str) == Some(id) => {
            // Agents saved before these fields were.
            map.entry("instructions").or_insert_with(|| json!(""));
            map.entry("rules").or_insert(Value::Null);
            Read::Found(map)
        }
        _ => Read::Broken,
    }
}

fn read(conn: &Connection, id: &str) -> rusqlite::Result<Read> {
    let text: Option<String> = conn
        .query_row(
            "select agent_json from agent_profiles where agent_id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(text.map_or(Read::Missing, |t| parse(id, &t)))
}

fn write(
    conn: &Connection,
    agent: &Map<String, Value>,
    order: Option<i64>,
) -> rusqlite::Result<()> {
    let id = agent.get("id").and_then(Value::as_str).unwrap_or_default();
    let updated = agent
        .get("updatedAt")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    let text = Value::Object(agent.clone()).to_string();
    match order {
        Some(order) => conn.execute(
            "insert into agent_profiles (agent_id, sort_order, agent_json, updated_at) values (?1, ?2, ?3, ?4)",
            params![id, order, text, updated],
        ),
        None => conn.execute(
            "update agent_profiles set agent_json = ?2, updated_at = ?3 where agent_id = ?1",
            params![id, text, updated],
        ),
    }
    .map(|_| ())
}

/// Every agent, the default first, then in list order; rows whose `agent_json` cannot be read
/// are named in `broken`, never rewritten.
pub(super) fn list_all(conn: &Connection) -> rusqlite::Result<Value> {
    let mut statement = conn.prepare(
        "select agent_id, agent_json from agent_profiles order by agent_id != 'default', sort_order, agent_id",
    )?;
    let rows = statement.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut agents = Vec::new();
    let mut broken = Vec::new();
    for row in rows {
        let (id, text) = row?;
        match parse(&id, &text) {
            Read::Found(agent) => agents.push(Value::Object(agent)),
            _ => broken.push(id),
        }
    }
    let has_default =
        agents.iter().any(|a| a["id"] == DEFAULT_ID) || broken.iter().any(|b| b == DEFAULT_ID);
    if !has_default {
        agents.insert(0, Value::Object(default_agent()));
    }
    Ok(json!({ "agents": agents, "broken": broken }))
}

/// The default agent is there before its row is.
pub(crate) fn exists(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(id == DEFAULT_ID || read(conn, id)? != Read::Missing)
}

/// The backup models a chat moves along: its agent's own, and then `true`, else the default
/// agent's. None when there are none, or its agent is gone.
pub(crate) fn backup_order(
    conn: &Connection,
    agent: Option<&str>,
) -> rusqlite::Result<Option<(Value, bool)>> {
    let of = |id: &str| -> rusqlite::Result<Option<Value>> {
        Ok(match read(conn, id)? {
            Read::Found(agent) => Some(agent.get("backupModels").cloned().unwrap_or_default()),
            _ => None,
        })
    };
    let named = |models: &Value| models["order"].as_array().is_some_and(|o| !o.is_empty());
    if let Some(id) = agent.filter(|id| *id != DEFAULT_ID) {
        match of(id)? {
            None => return Ok(None),
            Some(models) if named(&models) => return Ok(Some((models, true))),
            Some(_) => {}
        }
    }
    Ok(of(DEFAULT_ID)?.filter(named).map(|models| (models, false)))
}

pub(super) enum Outcome {
    Value(Value),
    Refused(&'static str, String),
}

fn broken(id: &str) -> Outcome {
    Outcome::Refused(
        "CONFLICT",
        format!("The stored profile of {id} cannot be read; fix or delete its row by hand"),
    )
}

pub(super) fn create(
    conn: &Connection,
    fields: Map<String, Value>,
    now: i64,
) -> rusqlite::Result<Outcome> {
    let name = fields
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let mut id = new_id();
    while read(conn, &id)? != Read::Missing {
        id = new_id();
    }
    let order: i64 = conn.query_row(
        "select coalesce(max(sort_order), 0) + 1 from agent_profiles",
        [],
        |r| r.get(0),
    )?;
    let mut agent = blank(&id, &name, now);
    agent.extend(fields);
    write(conn, &agent, Some(order))?;
    Ok(Outcome::Value(Value::Object(agent)))
}

pub(super) fn update(
    conn: &Connection,
    id: &str,
    patch: Map<String, Value>,
    now: i64,
) -> rusqlite::Result<Outcome> {
    let (mut agent, order) = match read(conn, id)? {
        Read::Found(agent) => (agent, None),
        Read::Missing if id == DEFAULT_ID => (blank(DEFAULT_ID, "Default", now), Some(0)),
        Read::Missing => return Ok(Outcome::Refused("NOT_FOUND", format!("No agent {id}"))),
        Read::Broken => return Ok(broken(id)),
    };
    agent.extend(patch);
    agent.insert("updatedAt".into(), json!(now));
    write(conn, &agent, order)?;
    Ok(Outcome::Value(Value::Object(agent)))
}

fn delete(conn: &Connection, id: &str) -> rusqlite::Result<Outcome> {
    if id == DEFAULT_ID {
        return Ok(Outcome::Refused(
            "BAD_REQUEST",
            "The default agent cannot be deleted".into(),
        ));
    }
    match conn.execute("delete from agent_profiles where agent_id = ?1", [id])? {
        0 => Ok(Outcome::Refused("NOT_FOUND", format!("No agent {id}"))),
        _ => Ok(Outcome::Value(json!({ "id": id }))),
    }
}

/// The default agent's backup order, copied once from the renderer's fallback list: an order that
/// was saved already stays, and the rest of a saved default with it.
fn seed_default(conn: &Connection, backups: Value, now: i64) -> rusqlite::Result<Outcome> {
    match read(conn, DEFAULT_ID)? {
        Read::Found(agent) if agent.get("backupModels").is_none_or(Value::is_null) => {
            let patch = Map::from_iter([("backupModels".to_owned(), backups)]);
            update(conn, DEFAULT_ID, patch, now)
        }
        Read::Found(agent) => Ok(Outcome::Value(Value::Object(agent))),
        Read::Broken => Ok(broken(DEFAULT_ID)),
        Read::Missing => {
            let mut agent = blank(DEFAULT_ID, "Default", now);
            agent.insert("backupModels".into(), backups);
            write(conn, &agent, Some(0))?;
            Ok(Outcome::Value(Value::Object(agent)))
        }
    }
}

pub(super) fn answer(outcome: Option<Outcome>, path: &str) -> Answer {
    match outcome {
        None => Answer::Original,
        Some(Outcome::Value(v)) => Answer::Value(Output::json(v)),
        Some(Outcome::Refused(code, message)) => {
            let (shape, meta) = procedure_error(code, &message, path);
            Answer::Error(shape, meta)
        }
    }
}

fn input(call: &Call) -> Option<Map<String, Value>> {
    super::input::object(call)
}

pub(super) fn id_of(input: &Map<String, Value>) -> Option<String> {
    input
        .get("id")?
        .as_str()
        .filter(|id| is_id(id))
        .map(str::to_owned)
}

// shortcut: without the table (migration 0044 not applied) every call goes to host-service,
// which refuses; host-service then fails its own start on the same migration anyway.
pub async fn list(ctx: Ctx) -> Answer {
    let listed = read_db(&ctx, list_all).await;
    answer(listed.map(Outcome::Value), "agentProfiles.list")
}

pub async fn get(ctx: Ctx, call: Call) -> Answer {
    let Some(id) = input(&call).as_ref().and_then(id_of) else {
        return Answer::Original;
    };
    let outcome = read_db(&ctx, move |conn| {
        Ok(match read(conn, &id)? {
            Read::Found(agent) => Outcome::Value(Value::Object(agent)),
            Read::Missing if id == DEFAULT_ID => Outcome::Value(Value::Object(default_agent())),
            Read::Missing => Outcome::Refused("NOT_FOUND", format!("No agent {id}")),
            Read::Broken => broken(&id),
        })
    })
    .await;
    answer(outcome, &call.path)
}

pub async fn create_agent(ctx: Ctx, call: Call) -> Answer {
    let Some(fields) = input(&call).as_ref().and_then(fields) else {
        return Answer::Original;
    };
    if !fields.contains_key("name") {
        return Answer::Original;
    }
    let now = super::agent_configs::now_ms();
    answer(
        write_db(&ctx, move |tx| create(tx, fields, now)).await,
        &call.path,
    )
}

pub async fn update_agent(ctx: Ctx, call: Call) -> Answer {
    let Some(mut input) = input(&call) else {
        return Answer::Original;
    };
    let Some(id) = id_of(&input) else {
        return Answer::Original;
    };
    input.remove("id");
    let Some(patch) = fields(&input) else {
        return Answer::Original;
    };
    let now = super::agent_configs::now_ms();
    answer(
        write_db(&ctx, move |tx| update(tx, &id, patch, now)).await,
        &call.path,
    )
}

pub async fn delete_agent(ctx: Ctx, call: Call) -> Answer {
    let Some(id) = input(&call).as_ref().and_then(id_of) else {
        return Answer::Original;
    };
    let agent = id.clone();
    let outcome = write_db(&ctx, move |tx| delete(tx, &agent)).await;
    if matches!(outcome, Some(Outcome::Value(_))) {
        super::agent_skills::forget(&ctx, id).await;
    }
    answer(outcome, &call.path)
}

pub async fn seed(ctx: Ctx, call: Call) -> Answer {
    let Some(backups) = input(&call)
        .as_ref()
        .and_then(|i| backup_models(i.get("backupModels")?))
    else {
        return Answer::Original;
    };
    let now = super::agent_configs::now_ms();
    answer(
        write_db(&ctx, move |tx| seed_default(tx, backups, now)).await,
        &call.path,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A database with the table as migration 0044 makes it.
    fn db() -> Connection {
        let conn = Connection::open_in_memory().expect("open");
        conn.execute_batch(include_str!(
            "../../../../../app/packages/host-service/drizzle/0044_add_agent_profiles.sql"
        ))
        .expect("table");
        conn
    }

    fn fields_of(v: Value) -> Map<String, Value> {
        fields(v.as_object().expect("object")).expect("valid")
    }

    fn value(outcome: rusqlite::Result<Outcome>) -> Value {
        match outcome {
            Ok(Outcome::Value(v)) => v,
            _ => panic!("not a value"),
        }
    }

    fn refused(outcome: rusqlite::Result<Outcome>) -> &'static str {
        match outcome {
            Ok(Outcome::Refused(code, _)) => code,
            _ => panic!("not refused"),
        }
    }

    #[test]
    fn an_empty_table_lists_the_default_agent() {
        let conn = db();
        let listed = list_all(&conn).expect("list");
        assert_eq!(listed["agents"][0]["id"], "default");
        assert_eq!(listed["agents"].as_array().map(Vec::len), Some(1));
        let rows: i64 = conn
            .query_row("select count(*) from agent_profiles", [], |r| r.get(0))
            .expect("count");
        assert_eq!(rows, 0, "reading writes nothing");
    }

    #[test]
    fn an_agent_is_created_updated_and_deleted() {
        let conn = db();
        let made = value(create(
            &conn,
            fields_of(json!({ "name": "Coder", "title": "Writes code" })),
            5,
        ));
        let id = made["id"].as_str().expect("id").to_owned();
        assert_eq!(made["access"], "full");
        let second = value(create(&conn, fields_of(json!({ "name": "Tester" })), 6));

        let order = json!({ "automatic": true, "order": [{ "provider": "codex", "model": "gpt-5", "reasoningEffort": "high" }] });
        let patch = fields_of(json!({ "backupModels": order, "extra": 1 }));
        let changed = value(update(&conn, &id, patch, 9));
        assert_eq!(
            changed["backupModels"]["order"][0]["providerAccountId"],
            Value::Null
        );
        assert_eq!(
            changed["backupModels"]["order"][0]["reasoningEffort"],
            "high"
        );
        assert_eq!(changed["title"], "Writes code");
        assert_eq!(changed["updatedAt"], 9);
        assert!(changed.get("extra").is_none());

        let listed = list_all(&conn).expect("list");
        let ids: Vec<&str> = listed["agents"]
            .as_array()
            .expect("agents")
            .iter()
            .filter_map(|a| a["id"].as_str())
            .collect();
        assert_eq!(
            ids,
            ["default", id.as_str(), second["id"].as_str().expect("id")]
        );

        value(delete(&conn, &id));
        assert_eq!(refused(delete(&conn, &id)), "NOT_FOUND");
        assert_eq!(refused(delete(&conn, "default")), "BAD_REQUEST");
        assert_eq!(refused(update(&conn, &id, Map::new(), 10)), "NOT_FOUND");
    }

    #[test]
    fn input_past_the_limits_is_refused() {
        let check = |v: Value| fields(v.as_object().expect("object"));
        assert!(check(json!({ "name": "x".repeat(81) })).is_none());
        assert!(check(json!({ "name": "  " })).is_none());
        let nine = vec![json!({ "provider": "p", "model": "m" }); 9];
        assert!(check(json!({ "backupModels": { "automatic": false, "order": nine } })).is_none());
        assert!(check(json!({ "access": "root" })).is_none());
        assert!(!is_id("../x"));
    }

    #[test]
    fn an_agent_briefs_its_chats_with_its_instructions_and_rules() {
        let conn = db();
        let rules = json!({
            "ask": ["Bash(gh pr merge *)", "Bash(*deploy*)", "mcp__vps__execute"],
            "deny": ["Edit(./**)"],
        });
        let made = value(create(
            &conn,
            fields_of(json!({ "name": "Deployer", "instructions": " Ship it. ", "rules": rules })),
            1,
        ));
        assert_eq!(made["rules"], rules);
        let id = made["id"].as_str().expect("id");
        let told = briefing(&conn, Some(id)).expect("briefing");
        assert_eq!(told.instructions, "Ship it.");
        assert_eq!(
            told.rules.expect("rules").claude_permissions(),
            json!({
                "ask": ["Bash(gh pr merge *)", "Bash(rtk gh pr merge *)", "Bash(rtk * gh pr merge *)", "Bash(*deploy*)", "mcp__vps__execute"],
                "deny": ["Edit(./**)"],
            })
        );
        let emptied = value(update(
            &conn,
            id,
            fields_of(json!({ "rules": { "ask": [], "deny": [] } })),
            2,
        ));
        assert_eq!(emptied["rules"], Value::Null);

        for id in [None, Some("gone")] {
            assert_eq!(briefing(&conn, id).expect("none"), Briefing::default());
        }
        // Saved before these fields were; and rules damaged by hand, which must stop the chat.
        conn.execute_batch(
            r#"insert into agent_profiles values ('old', 8, '{"id":"old","name":"Old"}', 1);
               insert into agent_profiles values ('bad', 9, '{"id":"bad","name":"Bad","rules":{"ask":"all"}}', 1);"#,
        )
        .expect("insert");
        assert_eq!(
            briefing(&conn, Some("old")).expect("old"),
            Briefing::default()
        );
        assert!(briefing(&conn, Some("bad")).is_err());
        let check = |v: Value| fields(v.as_object().expect("object"));
        assert!(check(json!({ "instructions": "x".repeat(32_001) })).is_none());
        assert!(check(json!({ "rules": { "ask": [" "], "deny": [] } })).is_none());
        assert!(check(json!({ "rules": { "ask": [] } })).is_none());
    }

    #[test]
    fn the_default_is_seeded_once_and_can_be_updated() {
        let conn = db();
        let first =
            json!({ "automatic": true, "order": [{ "provider": "claude", "model": "opus" }] });
        let seeded = value(seed_default(&conn, first, 1));
        assert_eq!(seeded["backupModels"]["automatic"], true);
        let again = value(seed_default(
            &conn,
            json!({ "automatic": false, "order": [] }),
            2,
        ));
        assert_eq!(again["backupModels"]["automatic"], true);
        // A default saved before its backups were gets them, and keeps the rest.
        let bare = fields_of(json!({ "name": "Main", "backupModels": null }));
        value(update(&conn, DEFAULT_ID, bare, 2));
        let order = json!({ "automatic": true, "order": [] });
        let filled = value(seed_default(&conn, order.clone(), 2));
        assert_eq!(
            (&filled["name"], &filled["backupModels"]),
            (&json!("Main"), &order)
        );
        let renamed = value(update(
            &conn,
            DEFAULT_ID,
            fields_of(json!({ "title": "Fallback" })),
            3,
        ));
        assert_eq!(renamed["title"], "Fallback");
    }

    #[test]
    fn a_broken_row_is_reported_and_never_overwritten() {
        let conn = db();
        conn.execute(
            "insert into agent_profiles values ('default', 0, '{\"id\":\"other\"}', 1)",
            [],
        )
        .expect("insert");
        let listed = list_all(&conn).expect("list");
        assert_eq!(listed["broken"], json!(["default"]));
        assert_eq!(listed["agents"], json!([]));
        assert_eq!(
            refused(update(&conn, DEFAULT_ID, Map::new(), 2)),
            "CONFLICT"
        );
        assert_eq!(refused(seed_default(&conn, Value::Null, 2)), "CONFLICT");
        // The table refuses text that is not JSON at all.
        assert!(
            conn.execute(
                "update agent_profiles set agent_json = '{ no' where agent_id = 'default'",
                []
            )
            .is_err()
        );
    }
}
