//! `settings.roles` (trpc/router/settings/roles.ts): agents such as Developer or Tester, each
//! run on the providers that support agents (Claude) as a role row under that provider.
//!
//! A procedure's database writes go in one transaction. The role files a Claude provider needs
//! are written before that commits; they are written only when missing, with the same text the
//! original writes, so a call handed back to the original after a failure ends the same way.

use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use super::agent_configs::{
    self, Row, is_role_key, list_ordered, needs_preparing, now_ms, prepare, refuse_empty,
    slugify_role_key, unheld,
};
use super::{Answer, Ctx, read_db, write_db};
use crate::js;
use crate::trpc::{Call, Output, procedure_error};

/// `ROLE_SUPPORTED_PRESET_IDS`.
const ROLE_PRESETS: [&str; 1] = ["claude"];

struct Role {
    key: String,
    label: String,
    enabled: bool,
    order: i64,
}

/// `host_roles.enabled` as drizzle reads it (`Number(value) === 1`); `Err` for a stored value
/// JavaScript's `Number` would read in a way not copied here (text, a blob).
fn enabled(value: rusqlite::types::ValueRef<'_>) -> rusqlite::Result<bool> {
    use rusqlite::types::ValueRef;
    match value {
        ValueRef::Integer(i) => Ok(i == 1),
        ValueRef::Real(f) => Ok(f == 1.0),
        ValueRef::Null => Ok(false),
        _ => Err(unheld()),
    }
}

fn roles_by_order(conn: &Connection) -> rusqlite::Result<Vec<Role>> {
    conn.prepare(
        "select \"key\", \"label\", \"enabled\", \"display_order\" from \"host_roles\" order by \"host_roles\".\"display_order\" asc",
    )?
    .query_map([], |r| {
        Ok(Role {
            key: r.get(0)?,
            label: r.get(1)?,
            enabled: enabled(r.get_ref(2)?)?,
            order: r.get(3)?,
        })
    })?
    .collect()
}

/// `listRoles`, from rows already prepared.
fn list_output(conn: &Connection, rows: &[Row]) -> rusqlite::Result<Value> {
    let roles: Vec<Value> = roles_by_order(conn)?
        .into_iter()
        .map(|role| {
            let providers: Vec<Value> = rows
                .iter()
                .filter(|row| row.role_key.as_deref() == Some(role.key.as_str()))
                .filter_map(|row| {
                    row.parent()
                        .map(|parent| json!({ "providerId": parent, "configId": row.id }))
                })
                .collect();
            json!({
                "key": role.key,
                "label": role.label,
                "enabled": role.enabled,
                "order": role.order,
                "providers": providers,
            })
        })
        .collect();
    Ok(json!({ "roles": roles, "supportedPresetIds": ROLE_PRESETS }))
}

/// `listRoles` inside a write: prepares the agent rows as `prepareAgentRows` does first.
fn list_roles(conn: &Connection) -> rusqlite::Result<Value> {
    let rows = prepare(conn)?;
    list_output(conn, &rows)
}

fn value(v: Value) -> Answer {
    Answer::Value(Output::json(v))
}

enum Done {
    Value(Value),
    Error(&'static str, String),
}

impl Done {
    fn answer(self, path: &str) -> Answer {
        match self {
            Self::Value(v) => value(v),
            Self::Error(code, message) => {
                let (shape, meta) = procedure_error(code, &message, path);
                Answer::Error(shape, meta)
            }
        }
    }
}

fn not_found(message: String) -> Done {
    Done::Error("NOT_FOUND", message)
}

/// `getRole`: `(key, label)`.
fn get_role(conn: &Connection, key: &str) -> rusqlite::Result<Option<(String, String)>> {
    conn.query_row(
        "select \"key\", \"label\" from \"host_roles\" where \"host_roles\".\"key\" = ?1 limit 1",
        [key],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

/// The error `runOnProvider` throws before writing anything, if any.
fn provider_error(conn: &Connection, provider_id: &str) -> rusqlite::Result<Option<Done>> {
    let provider: Option<(String, String)> = conn
        .query_row(
            "select \"preset_id\", \"label\" from \"host_agent_configs\" where (\"host_agent_configs\".\"id\" = ?1 and \"host_agent_configs\".\"parent_id\" is null) limit 1",
            [provider_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match provider {
        None => Some(not_found(format!("Provider not found: {provider_id}"))),
        Some((preset, label)) if !ROLE_PRESETS.contains(&preset.as_str()) => Some(Done::Error(
            "BAD_REQUEST",
            format!("{label} cannot run agents yet"),
        )),
        Some(_) => None,
    })
}

/// `runOnProvider`, once `provider_error` found nothing: the role's row under the provider,
/// and for Claude its role files.
fn run_on_provider(
    conn: &Connection,
    config_dir: &str,
    key: &str,
    label: &str,
    provider_id: &str,
) -> rusqlite::Result<()> {
    let provider = agent_configs::get_row(conn, provider_id)?
        .filter(|p| p.parent_id.is_none())
        .ok_or(rusqlite::Error::QueryReturnedNoRows)?;
    let existing: Option<String> = conn
        .query_row(
            "select \"id\" from \"host_agent_configs\" where (\"host_agent_configs\".\"parent_id\" = ?1 and \"host_agent_configs\".\"role_key\" = ?2) limit 1",
            [provider_id, key],
            |r| r.get(0),
        )
        .optional()?;
    if existing.is_some() {
        return Ok(());
    }
    // `roleLaunchArgs` for Claude.
    let settings = crate::node_path::join(&[config_dir, "roles", &format!("{key}.settings.json")]);
    let args = json!(["--agent", key, "--settings", settings]).to_string();
    super::claude_roles::ensure_role_files(config_dir, key, label).map_err(|()| unheld())?;
    let next = list_ordered(conn)?
        .iter()
        .map(|r| r.display_order)
        .max()
        .map_or(0, |m| m + 1);
    let id = js::random_uuid().ok_or(rusqlite::Error::InvalidQuery)?;
    let now = now_ms();
    conn.execute(
        "insert into \"host_agent_configs\" (\"id\", \"preset_id\", \"icon_id\", \"label\", \"command\", \"args_json\", \"prompt_transport\", \"display_order\", \"created_at\", \"updated_at\", \"parent_id\", \"role_key\") values (?1, ?2, null, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9, ?10)",
        params![
            id,
            provider.preset_id,
            label,
            provider.command,
            args,
            provider.prompt_transport,
            next,
            now,
            provider.id,
            key
        ],
    )?;
    Ok(())
}

/// `uniqueRoleKey`.
fn unique_role_key(base: &str, taken: &BTreeSet<String>) -> String {
    if !taken.contains(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|candidate| !taken.contains(candidate))
        .unwrap_or_default()
}

// ── Input ────────────────────────────────────────────────────────────

/// `z.string().trim().min(1).max(80)`, in code points.
fn label(value: Option<&Value>) -> Option<String> {
    let text = js::trim(value?.as_str()?);
    (1..=80)
        .contains(&text.chars().count())
        .then(|| text.to_owned())
}

/// `keySchema`.
fn key(value: Option<&Value>) -> Option<String> {
    value?
        .as_str()
        .filter(|k| is_role_key(k))
        .map(str::to_owned)
}

/// `z.string().min(1)`.
fn provider_id(value: Option<&Value>) -> Option<String> {
    value?.as_str().filter(|p| !p.is_empty()).map(str::to_owned)
}

fn ready(ctx: &Ctx) -> Option<String> {
    (agent_configs::ready() && super::claude_roles::ready())
        .then(|| super::claude_roles::config_dir(ctx))
        .flatten()
}

// ── Procedures ───────────────────────────────────────────────────────

pub async fn list(ctx: Ctx) -> Answer {
    if ready(&ctx).is_none() {
        return Answer::Original;
    }
    let read = read_db(&ctx, |conn| {
        let snapshot = conn.unchecked_transaction()?;
        let rows = list_ordered(&snapshot)?;
        refuse_empty(&rows)?;
        match needs_preparing(&rows) {
            Err(_) => Err(unheld()),
            Ok(true) => Ok(None),
            Ok(false) => list_output(&snapshot, &rows).map(Some),
        }
    })
    .await;
    match read {
        None => Answer::Original,
        Some(Some(out)) => value(out),
        Some(None) => write_db(&ctx, |tx| list_roles(tx))
            .await
            .map_or(Answer::Original, value),
    }
}

pub async fn create(ctx: Ctx, call: Call) -> Answer {
    let (Some(input), Some(dir)) = (super::input::object(&call), ready(&ctx)) else {
        return Answer::Original;
    };
    let Some(label) = label(input.get("label")) else {
        return Answer::Original;
    };
    let written = write_db(&ctx, move |tx| {
        let rows = list_ordered(tx)?;
        refuse_empty(&rows)?;
        let providers: Vec<&Row> = rows
            .iter()
            .filter(|r| r.parent().is_none() && ROLE_PRESETS.contains(&r.preset_id.as_str()))
            .collect();
        // A provider whose parent is "" passes the original's filter and then fails its
        // lookup, after the role is inserted: left to the original.
        if providers.iter().any(|p| p.parent_id.is_some()) {
            return Err(unheld());
        }
        let roles: Vec<(String, i64)> = tx
            .prepare("select \"key\", \"display_order\" from \"host_roles\"")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let taken: BTreeSet<String> = roles.iter().map(|(k, _)| k.clone()).collect();
        let key = unique_role_key(&slugify_role_key(&label), &taken);
        let order = roles.iter().map(|(_, o)| *o).max().map_or(0, |m| m + 1);
        let now = now_ms();
        tx.execute(
            "insert into \"host_roles\" (\"key\", \"label\", \"display_order\", \"created_at\", \"updated_at\") values (?1, ?2, ?3, ?4, ?4)",
            params![key, label, order, now],
        )?;
        let ids: Vec<String> = providers.iter().map(|p| p.id.clone()).collect();
        for id in ids {
            run_on_provider(tx, &dir, &key, &label, &id)?;
        }
        Ok(json!({ "key": key }))
    })
    .await;
    written.map_or(Answer::Original, value)
}

pub async fn update(ctx: Ctx, call: Call) -> Answer {
    let (Some(input), true) = (super::input::object(&call), ready(&ctx).is_some()) else {
        return Answer::Original;
    };
    let Some(key) = key(input.get("key")) else {
        return Answer::Original;
    };
    let new_label = match input.get("label") {
        None => None,
        some => match label(some) {
            Some(l) => Some(l),
            None => return Answer::Original,
        },
    };
    let enabled = match input.get("enabled") {
        None => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => return Answer::Original,
    };
    let written = write_db(&ctx, move |tx| {
        if get_role(tx, &key)?.is_none() {
            return Ok(not_found(format!("Agent not found: {key}")));
        }
        let now = now_ms();
        if let Some(l) = &new_label {
            tx.execute("update \"host_roles\" set \"label\" = ?1 where \"host_roles\".\"key\" = ?2", params![l, key])?;
        }
        if let Some(e) = enabled {
            tx.execute("update \"host_roles\" set \"enabled\" = ?1 where \"host_roles\".\"key\" = ?2", params![i64::from(e), key])?;
        }
        tx.execute("update \"host_roles\" set \"updated_at\" = ?1 where \"host_roles\".\"key\" = ?2", params![now, key])?;
        if let Some(l) = &new_label {
            tx.execute(
                "update \"host_agent_configs\" set \"label\" = ?1, \"updated_at\" = ?2 where \"host_agent_configs\".\"role_key\" = ?3",
                params![l, now, key],
            )?;
        }
        list_roles(tx).map(Done::Value)
    })
    .await;
    written.map_or(Answer::Original, |d| d.answer(&call.path))
}

pub async fn set_provider(ctx: Ctx, call: Call) -> Answer {
    let (Some(input), Some(dir)) = (super::input::object(&call), ready(&ctx)) else {
        return Answer::Original;
    };
    let (Some(key), Some(provider), Some(Value::Bool(enabled))) = (
        key(input.get("key")),
        provider_id(input.get("providerId")),
        input.get("enabled").cloned(),
    ) else {
        return Answer::Original;
    };
    let written = write_db(&ctx, move |tx| {
        refuse_empty(&list_ordered(tx)?)?;
        let Some((key, label)) = get_role(tx, &key)? else {
            return Ok(not_found(format!("Agent not found: {key}")));
        };
        if enabled {
            if let Some(error) = provider_error(tx, &provider)? {
                return Ok(error);
            }
            run_on_provider(tx, &dir, &key, &label, &provider)?;
        } else {
            tx.execute(
                "delete from \"host_agent_configs\" where (\"host_agent_configs\".\"parent_id\" = ?1 and \"host_agent_configs\".\"role_key\" = ?2)",
                params![provider, key],
            )?;
        }
        list_roles(tx).map(Done::Value)
    })
    .await;
    written.map_or(Answer::Original, |d| d.answer(&call.path))
}

pub async fn run_all_on_provider(ctx: Ctx, call: Call) -> Answer {
    let (Some(input), Some(dir)) = (super::input::object(&call), ready(&ctx)) else {
        return Answer::Original;
    };
    let Some(provider) = provider_id(input.get("providerId")) else {
        return Answer::Original;
    };
    let written = write_db(&ctx, move |tx| {
        refuse_empty(&list_ordered(tx)?)?;
        // As the original queries them: enabled = 1, by display order.
        let active: Vec<(String, String)> = tx
            .prepare(
                "select \"key\", \"label\" from \"host_roles\" where \"host_roles\".\"enabled\" = 1 order by \"host_roles\".\"display_order\" asc",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        if !active.is_empty()
            && let Some(error) = provider_error(tx, &provider)?
        {
            return Ok(error);
        }
        for (key, label) in &active {
            run_on_provider(tx, &dir, key, label, &provider)?;
        }
        list_roles(tx).map(Done::Value)
    })
    .await;
    written.map_or(Answer::Original, |d| d.answer(&call.path))
}

pub async fn remove(ctx: Ctx, call: Call) -> Answer {
    let (Some(input), true) = (super::input::object(&call), ready(&ctx).is_some()) else {
        return Answer::Original;
    };
    let Some(key) = key(input.get("key")) else {
        return Answer::Original;
    };
    let written = write_db(&ctx, move |tx| {
        if get_role(tx, &key)?.is_none() {
            return Ok(not_found(format!("Agent not found: {key}")));
        }
        tx.execute(
            "delete from \"host_agent_configs\" where \"host_agent_configs\".\"role_key\" = ?1",
            [&key],
        )?;
        tx.execute(
            "delete from \"host_roles\" where \"host_roles\".\"key\" = ?1",
            [&key],
        )?;
        list_roles(tx).map(Done::Value)
    })
    .await;
    written.map_or(Answer::Original, |d| d.answer(&call.path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taken_key_gets_the_first_free_suffix() {
        let taken: BTreeSet<String> = ["dev", "dev-2", "dev-4"].map(String::from).into();
        assert_eq!(unique_role_key("ops", &taken), "ops");
        assert_eq!(unique_role_key("dev", &taken), "dev-3");
    }

    #[test]
    fn labels_follow_the_zod_schema() {
        assert_eq!(
            label(Some(&json!("  Ops Lead "))).as_deref(),
            Some("Ops Lead")
        );
        assert_eq!(label(Some(&json!("   "))), None);
        assert_eq!(
            label(Some(&json!("😀".repeat(80)))).map(|l| l.chars().count()),
            Some(80)
        );
        assert_eq!(label(Some(&json!("x".repeat(81)))), None);
        assert_eq!(label(Some(&json!(5))), None);
    }
}
