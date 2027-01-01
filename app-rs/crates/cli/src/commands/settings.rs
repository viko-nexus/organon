//! `organon settings` (commands/settings, lib/settings): the desktop settings row in `local.db`,
//! the git settings the host keeps, and the nudge that makes a running app re-read them.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use organon_host_client::{CliError, manifest, trpc};
use rusqlite::types::Value as Sql;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::output::{Outcome, js_string, table};
use crate::parse::Invocation;
use crate::spec::{Arg, Cmd};
use crate::{Env, Failure};

const LOCAL_DB_EFFECT: &str =
    "The desktop app picks this up the next time its window regains focus (no restart needed).";
const HOST_EFFECT: &str = "Applied host-wide via the host service; the desktop app reflects it the next time its window regains focus.";
const RINGTONE_EFFECT: &str = "The new sound plays immediately; the selection shown in Settings → Notifications updates after the next app restart.";
pub(crate) const REFRESHED: &str = "The running desktop app refreshed immediately.";

pub fn specs() -> Vec<Cmd> {
    let key = || Arg::positional("key", "Setting key (see: settings list)").required();
    vec![
        Cmd::command("get", "Print the current value of a desktop app setting").arg(key()),
        Cmd::command("list", "List desktop app settings and their current values"),
        Cmd::command("reset", "Reset a desktop app setting to its default").arg(key()),
        Cmd::command("set", "Set a desktop app setting")
            .arg(key())
            .arg(Arg::positional("value", "New value").required()),
        Cmd::group(
            "theme",
            "Manage the desktop app theme",
            super::themes::specs(),
        ),
    ]
}

/// `SettingDefinition`, from `settings_registry.json` (the TS CLI's `SETTINGS`).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Def {
    pub key: String,
    #[serde(rename = "type")]
    kind: String,
    section: String,
    description: String,
    enum_values: Option<Vec<String>>,
    number_choices: Option<Vec<f64>>,
    min: Option<f64>,
    max: Option<f64>,
    step: Option<f64>,
    integer: Option<bool>,
    max_length: Option<usize>,
    default_value: Value,
    store: Option<String>,
}

fn registry() -> &'static [Def] {
    static DEFS: OnceLock<Vec<Def>> = OnceLock::new();
    DEFS.get_or_init(|| serde_json::from_str(include_str!("settings_registry.json")).unwrap())
}

impl Def {
    fn on_host(&self) -> bool {
        self.store.as_deref() == Some("hostService")
    }

    /// The `settings` column: drizzle's snake_case name.
    fn column(&self) -> String {
        column(&self.key)
    }
}

pub(crate) fn column(key: &str) -> String {
    key.chars().fold(String::new(), |mut out, c| {
        if c.is_ascii_uppercase() {
            out.push('_');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
        out
    })
}

/// `getSettingDefinition`.
fn definition(key: &str) -> Result<&'static Def, CliError> {
    registry().iter().find(|d| d.key == key).ok_or_else(|| {
        CliError::new(
            format!("Unknown setting: {key}"),
            Some("Run: organon settings list"),
        )
    })
}

fn num(n: f64) -> String {
    js_string(&crate::output::js_number(n))
}

/// `allowedValues`.
fn allowed(def: &Def) -> String {
    match def.kind.as_str() {
        "boolean" => "true | false".into(),
        "enum" => def
            .enum_values
            .iter()
            .flatten()
            .cloned()
            .collect::<Vec<_>>()
            .join(" | "),
        "number" => {
            if let Some(choices) = &def.number_choices {
                return choices
                    .iter()
                    .map(|n| num(*n))
                    .collect::<Vec<_>>()
                    .join(" | ");
            }
            let kind = if def.integer == Some(true) {
                "integer"
            } else {
                "number"
            };
            let range = if def.min.is_some() || def.max.is_some() {
                format!(
                    " {}..{}",
                    def.min.map_or("-inf".into(), num),
                    def.max.map_or("inf".into(), num)
                )
            } else {
                String::new()
            };
            let step = def
                .step
                .map(|s| format!(" (step {})", num(s)))
                .unwrap_or_default();
            format!("{kind}{range}{step}")
        }
        _ => match def.max_length {
            Some(max) => format!("string (max {max} chars)"),
            None => "string".into(),
        },
    }
}

/// `parseSettingValue`.
fn parse_value(def: &Def, raw: &str) -> Result<Value, CliError> {
    let key = &def.key;
    let invalid = || {
        CliError::new(
            format!("Invalid value \"{raw}\" for {key}"),
            Some(&format!("Allowed: {}", allowed(def))),
        )
    };
    let plain = |message: String| CliError::new(message, None);
    match def.kind.as_str() {
        "boolean" => match raw.to_lowercase().as_str() {
            "true" | "1" | "on" | "yes" => Ok(json!(true)),
            "false" | "0" | "off" | "no" => Ok(json!(false)),
            _ => Err(plain(format!("{key} expects true or false, got \"{raw}\""))),
        },
        "enum" => {
            if def.enum_values.iter().flatten().any(|v| v == raw) {
                Ok(json!(raw))
            } else {
                Err(invalid())
            }
        }
        "number" => {
            if raw.trim().is_empty() {
                return Err(plain(format!("{key} expects a number, got \"\"")));
            }
            let value = crate::parse::js_number_literal(raw.trim())
                .filter(|v| v.is_finite())
                .ok_or_else(|| plain(format!("{key} expects a number, got \"{raw}\"")))?;
            if def
                .number_choices
                .as_ref()
                .is_some_and(|c| !c.contains(&value))
            {
                return Err(invalid());
            }
            if def.integer == Some(true) && value.fract() != 0.0 {
                return Err(plain(format!("{key} expects an integer, got \"{raw}\"")));
            }
            if def.min.is_some_and(|m| value < m) || def.max.is_some_and(|m| value > m) {
                let bound = |b: Option<f64>| b.map_or("undefined".into(), num);
                return Err(plain(format!(
                    "{key} must be between {} and {}, got \"{raw}\"",
                    bound(def.min),
                    bound(def.max)
                )));
            }
            if let Some(step) = def.step
                && ((value / step) - (value / step).round()).abs() > 1e-9
            {
                return Err(plain(format!(
                    "{key} must be a multiple of {}, got \"{raw}\"",
                    num(step)
                )));
            }
            Ok(crate::output::js_number(value))
        }
        _ => {
            if def
                .max_length
                .is_some_and(|max| crate::output::js_len(raw) > max)
            {
                return Err(plain(format!(
                    "{key} must be at most {} characters",
                    def.max_length.unwrap_or_default()
                )));
            }
            Ok(json!(raw))
        }
    }
}

/// `formatSettingValue`.
fn format_value(value: &Value) -> String {
    if value.is_null() {
        String::new()
    } else {
        js_string(value)
    }
}

pub(crate) fn local_db_path(env: &Env) -> PathBuf {
    env.app_home().join("local.db")
}

fn missing_table(error: &rusqlite::Error) -> bool {
    error.to_string().contains("no such table")
}

fn sql_error(error: rusqlite::Error) -> CliError {
    CliError::new(error.to_string(), None)
}

/// `openLocalDb`: read-write and never created; the desktop app owns the file and its migrations.
fn open(path: &Path) -> Result<rusqlite::Connection, CliError> {
    let shown = path.display();
    if !path.exists() {
        return Err(CliError::new(
            format!("Organon local database not found at {shown}"),
            Some("Launch the Organon desktop app once on this machine first."),
        ));
    }
    let flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = rusqlite::Connection::open_with_flags(path, flags).map_err(|e| {
        CliError::new(
            format!("Could not open {shown} ({e})"),
            Some("Check the file's permissions; the CLI opens it read-write like the desktop app."),
        )
    })?;
    connection
        .busy_timeout(Duration::from_millis(2000))
        .map_err(sql_error)?;
    Ok(connection)
}

/// The first settings row (no id filter, as the desktop's `getSettings()` reads it), by column.
fn first_row(connection: &rusqlite::Connection) -> rusqlite::Result<Option<Map<String, Value>>> {
    let mut statement = connection.prepare("SELECT * FROM settings LIMIT 1")?;
    let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
    let mut rows = statement.query([])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    let mut map = Map::new();
    for (i, name) in names.into_iter().enumerate() {
        let value = match row.get::<_, Sql>(i)? {
            Sql::Null | Sql::Blob(_) => Value::Null,
            Sql::Integer(n) => json!(n),
            Sql::Real(n) => crate::output::js_number(n),
            Sql::Text(text) => json!(text),
        };
        map.insert(name, value);
    }
    Ok(Some(map))
}

/// `readSettingsRow`: `None` on a fresh machine (no database, table or row).
pub(crate) fn read_row(env: &Env) -> Result<Option<Map<String, Value>>, CliError> {
    let path = local_db_path(env);
    if !path.exists() {
        return Ok(None);
    }
    match first_row(&open(&path)?) {
        Ok(row) => Ok(row),
        Err(e) if missing_table(&e) => Ok(None),
        Err(e) => Err(sql_error(e)),
    }
}

/// `updateSettingsAtomically`: read the row and upsert the columns the updater returns, in one
/// immediate transaction, on the id of the row that was read.
pub(crate) fn update_row<R>(
    env: &Env,
    updater: impl FnOnce(Option<&Map<String, Value>>) -> Result<(Vec<(String, Sql)>, R), CliError>,
) -> Result<R, CliError> {
    let mut connection = open(&local_db_path(env))?;
    let no_table = || {
        CliError::new(
            "The Organon local database has no settings table",
            Some("Launch the Organon desktop app once to run its migrations, then retry."),
        )
    };
    let fail = |e: rusqlite::Error| {
        if missing_table(&e) {
            no_table()
        } else {
            sql_error(e)
        }
    };
    let transaction = connection
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(fail)?;
    let row = first_row(&transaction).map_err(fail)?;
    let (patch, result) = updater(row.as_ref())?;
    let id = row
        .as_ref()
        .and_then(|r| r.get("id"))
        .and_then(Value::as_i64)
        .unwrap_or(1);
    let columns: Vec<String> = patch.iter().map(|(c, _)| format!("\"{c}\"")).collect();
    let sql = format!(
        "INSERT INTO settings (\"id\"{}) VALUES (?{}) ON CONFLICT (\"id\") DO UPDATE SET {}",
        columns.iter().map(|c| format!(", {c}")).collect::<String>(),
        ", ?".repeat(columns.len()),
        columns
            .iter()
            .map(|c| format!("{c} = excluded.{c}"))
            .collect::<Vec<_>>()
            .join(", "),
    );
    let mut values = vec![Sql::Integer(id)];
    values.extend(patch.into_iter().map(|(_, v)| v));
    transaction
        .execute(&sql, rusqlite::params_from_iter(values))
        .map_err(fail)?;
    transaction.commit().map_err(fail)?;
    Ok(result)
}

/// A setting's value as drizzle writes it.
fn sql_value(def: &Def, value: &Value) -> Sql {
    match value {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        Value::Number(n) if def.kind == "number" && n.is_f64() => {
            Sql::Real(n.as_f64().unwrap_or_default())
        }
        Value::Number(n) => n
            .as_i64()
            .map_or_else(|| Sql::Real(n.as_f64().unwrap_or_default()), Sql::Integer),
        Value::String(s) => Sql::Text(s.clone()),
        other => Sql::Text(other.to_string()),
    }
}

fn write_local(env: &Env, def: &Def, value: &Value) -> Result<(), CliError> {
    update_row(env, |_| {
        Ok((vec![(def.column(), sql_value(def, value))], ()))
    })
}

/// A column as drizzle reads it: `mode: "boolean"` columns are `value === 1`.
fn stored(def: &Def, row: Option<&Map<String, Value>>) -> Value {
    let value = row
        .and_then(|r| r.get(&def.column()))
        .cloned()
        .unwrap_or(Value::Null);
    match (&value, def.kind.as_str()) {
        (Value::Number(n), "boolean") => json!(n.as_f64() == Some(1.0)),
        _ => value,
    }
}

/// `notifyDesktopSettingsChanged`: whether a running desktop app took the nudge.
pub(crate) async fn notify(env: &Env) -> bool {
    let port = env.get("DESKTOP_NOTIFICATIONS_PORT").unwrap_or("51741");
    let Ok(client) = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(500))
        .build()
    else {
        return false;
    };
    client
        .post(format!("http://127.0.0.1:{port}/settings-changed"))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
}

fn not_running() -> CliError {
    CliError::new(
        "The host service isn't running on this machine",
        Some("Launch the Organon desktop app or run: organon start"),
    )
}

/// `findManifest`: a live host manifest, the configured organization's first.
fn host(env: &Env) -> Result<trpc::Client, CliError> {
    let home = env.app_home();
    let mut orgs: Vec<String> = Vec::new();
    if let Ok(text) = std::fs::read_to_string(crate::context::config_path(&home))
        && let Ok(config) = serde_json::from_str::<Value>(&text)
        && let Some(org) = config
            .get("organizationId")
            .and_then(Value::as_str)
            .filter(|o| !o.is_empty())
    {
        orgs.push(org.to_owned());
    }
    let mut entries: Vec<String> = std::fs::read_dir(home.join("host"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    entries.sort();
    for entry in entries {
        if !orgs.contains(&entry) {
            orgs.push(entry);
        }
    }
    orgs.iter()
        .filter_map(|org| manifest::read(&manifest::dir(&home, org)))
        .find(|m| {
            !m.endpoint.is_empty() && !m.auth_token.is_empty() && manifest::is_process_alive(m.pid)
        })
        .map(|m| {
            trpc::Client::new(
                format!("{}/trpc", m.endpoint),
                vec![("Authorization".into(), format!("Bearer {}", m.auth_token))],
            )
        })
        .ok_or_else(not_running)
}

/// `HOST_REQUEST_TIMEOUT_MS`: a wedged host fails fast.
const HOST_TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

/// `callHost`: transport and auth failures as errors a person can act on.
fn host_error(error: trpc::Error) -> CliError {
    let message = error.to_string();
    let upper = message.to_uppercase();
    if upper.contains("UNAUTHORIZED")
        || message.contains("401")
        || error.code() == Some("UNAUTHORIZED")
    {
        return CliError::new(
            "The host service rejected the CLI's credentials",
            Some("The service may have restarted with new credentials. Run: organon start"),
        );
    }
    let short = String::from_utf16_lossy(&message.encode_utf16().take(80).collect::<Vec<_>>());
    CliError::new(
        format!("Could not reach the host service ({short})"),
        Some("Launch the Organon desktop app or run: organon start"),
    )
}

/// `readHostGitSettings`: `(branchPrefixMode, branchPrefixCustom, worktreeBaseDir)`.
async fn host_git(env: &Env) -> Result<Map<String, Value>, CliError> {
    let client = host(env)?;
    let (prefix, location) = tokio::join!(
        client.query("settings.branchPrefix.get", None, HOST_TIMEOUT),
        client.query("settings.worktreeLocation.get", None, HOST_TIMEOUT),
    );
    let (prefix, location) = (
        prefix.map_err(host_error)?.unwrap_or(Value::Null),
        location.map_err(host_error)?.unwrap_or(Value::Null),
    );
    let field = |v: &Value, k: &str| v.get(k).cloned().unwrap_or(Value::Null);
    let mut out = Map::new();
    out.insert("branchPrefixMode".into(), field(&prefix, "mode"));
    out.insert("branchPrefixCustom".into(), field(&prefix, "customPrefix"));
    out.insert(
        "worktreeBaseDir".into(),
        field(&location, "worktreeBaseDir"),
    );
    Ok(out)
}

async fn write_host_git(env: &Env, key: &str, value: &Value) -> Result<(), CliError> {
    let client = host(env)?;
    if key == "worktreeBaseDir" {
        let input = json!({ "path": value });
        client
            .mutation("settings.worktreeLocation.set", Some(&input), HOST_TIMEOUT)
            .await
            .map_err(host_error)?;
        return Ok(());
    }
    let current = client
        .query("settings.branchPrefix.get", None, HOST_TIMEOUT)
        .await
        .map_err(host_error)?
        .unwrap_or(Value::Null);
    let field = |k: &str| current.get(k).cloned().unwrap_or(Value::Null);
    let input = if key == "branchPrefixMode" {
        json!({ "mode": if value.is_null() { json!("none") } else { value.clone() }, "customPrefix": field("customPrefix") })
    } else {
        json!({ "mode": field("mode"), "customPrefix": value })
    };
    client
        .mutation("settings.branchPrefix.set", Some(&input), HOST_TIMEOUT)
        .await
        .map_err(host_error)?;
    Ok(())
}

/// `hostReading`: `(value, isSet)`.
fn host_reading(host: &Map<String, Value>, key: &str) -> (Value, bool) {
    let value = host.get(key).cloned().unwrap_or(Value::Null);
    let set = if key == "branchPrefixMode" {
        value != json!("none")
    } else {
        !value.is_null()
    };
    (value, set)
}

/// `writeSettingValue`: whether a running desktop app took the nudge.
async fn write_value(env: &Env, def: &Def, value: &Value) -> Result<bool, CliError> {
    if def.on_host() {
        write_host_git(env, &def.key, value).await?;
        // The legacy local.db columns stay in sync for v1 surfaces.
        let _ = write_local(env, def, value);
    } else {
        write_local(env, def, value)?;
    }
    Ok(notify(env).await)
}

pub async fn list(env: &Env) -> Result<Outcome, Failure> {
    let row = read_row(env)?;
    let host = host_git(env).await.ok();
    let data = Value::Array(
        registry()
            .iter()
            .map(|def| {
                let (value, set, note) = match (&host, def.on_host()) {
                    (Some(host), true) => {
                        let (value, set) = host_reading(host, &def.key);
                        (value, set, None)
                    }
                    (None, true) => (Value::Null, false, Some("host service not running")),
                    (_, false) => {
                        let value = stored(def, row.as_ref());
                        let set = !value.is_null();
                        (value, set, None)
                    }
                };
                let shown = match note {
                    Some(note) => format!("({note})"),
                    None => format_value(if set { &value } else { &def.default_value }),
                };
                json!({
                    "key": def.key, "value": shown, "isSet": set,
                    "default": format_value(&def.default_value), "allowed": allowed(def),
                    "section": def.section, "description": def.description,
                })
            })
            .collect(),
    );
    let text = table(
        &data,
        &["key", "value", "default", "section", "description"],
        &["KEY", "VALUE", "DEFAULT", "SECTION", "DESCRIPTION"],
        &[30, 24, 18, 20, 60],
    );
    Ok(Outcome::Display { data, text })
}

pub async fn get(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let def = definition(invocation.arg("key").unwrap_or_default())?;
    let (value, set) = if def.on_host() {
        host_reading(&host_git(env).await?, &def.key)
    } else {
        let value = stored(def, read_row(env)?.as_ref());
        let set = !value.is_null();
        (value, set)
    };
    let effective = if set {
        value
    } else {
        def.default_value.clone()
    };
    Ok(Outcome::Data {
        message: Some(format_value(&effective)),
        data: Some(json!({
            "key": def.key, "value": effective, "isSet": set, "default": def.default_value,
            "allowed": allowed(def), "description": def.description,
        })),
    })
}

pub async fn set(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let def = definition(invocation.arg("key").unwrap_or_default())?;
    let value = parse_value(def, invocation.arg("value").unwrap_or_default())?;
    let effect = if write_value(env, def, &value).await? {
        REFRESHED
    } else if def.on_host() {
        HOST_EFFECT
    } else if def.key == "selectedRingtoneId" {
        RINGTONE_EFFECT
    } else {
        LOCAL_DB_EFFECT
    };
    Ok(Outcome::Data {
        message: Some(format!("Set {} = {}. {effect}", def.key, js_string(&value))),
        data: Some(json!({ "key": def.key, "value": value })),
    })
}

pub async fn reset(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let def = definition(invocation.arg("key").unwrap_or_default())?;
    let effect = if write_value(env, def, &Value::Null).await? {
        REFRESHED
    } else if def.on_host() {
        HOST_EFFECT
    } else {
        LOCAL_DB_EFFECT
    };
    let label = Some(format_value(&def.default_value)).filter(|l| !l.is_empty());
    Ok(Outcome::Data {
        message: Some(format!(
            "Reset {} to its default ({}). {effect}",
            def.key,
            label.as_deref().unwrap_or("app default")
        )),
        data: Some(json!({ "key": def.key, "value": null, "default": def.default_value })),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_parsed_as_parse_setting_value_parses_them() {
        let def = |key: &str| definition(key).unwrap();
        let parse =
            |key: &str, raw: &str| parse_value(def(key), raw).map_err(|e| (e.message, e.hint));
        assert_eq!(parse("confirmOnQuit", "YES"), Ok(json!(true)));
        assert_eq!(
            parse("confirmOnQuit", "maybe").unwrap_err().0,
            "confirmOnQuit expects true or false, got \"maybe\""
        );
        assert_eq!(parse("terminalFontSize", " 14.5 "), Ok(json!(14.5)));
        assert_eq!(
            parse("terminalFontSize", "14.2").unwrap_err().0,
            "terminalFontSize must be a multiple of 0.5, got \"14.2\""
        );
        assert_eq!(
            parse("terminalFontSize", "30").unwrap_err().0,
            "terminalFontSize must be between 10 and 24, got \"30\""
        );
        assert_eq!(
            parse("notificationVolume", "5.5").unwrap_err().0,
            "notificationVolume expects an integer, got \"5.5\""
        );
        assert_eq!(parse("notificationVolume", "0x10"), Ok(json!(16)));
        assert_eq!(
            parse("notificationVolume", "").unwrap_err().0,
            "notificationVolume expects a number, got \"\""
        );
        assert_eq!(
            parse("notificationVolume", "abc").unwrap_err().0,
            "notificationVolume expects a number, got \"abc\""
        );
        assert_eq!(
            parse("terminalMinimumContrast", "2"),
            Err((
                "Invalid value \"2\" for terminalMinimumContrast".into(),
                Some("Allowed: 1 | 3 | 4.5 | 7".into())
            ))
        );
        assert_eq!(
            parse("fileOpenMode", "x"),
            Err((
                "Invalid value \"x\" for fileOpenMode".into(),
                Some("Allowed: split-pane | new-tab".into())
            ))
        );
        assert_eq!(
            definition("nope").unwrap_err().hint.as_deref(),
            Some("Run: organon settings list")
        );
        assert_eq!(
            column("useCompactTerminalAddButton"),
            "use_compact_terminal_add_button"
        );
    }
}
