//! `settings` procedures on the one `host_settings` row (`id = 1`): the branch prefix
//! (trpc/router/settings/branch-prefix.ts), chat retention (chat-retention.ts), the worktree
//! location (worktree-location.ts) and the instructions for Claude
//! (terminal-agents/claude-instructions.ts). `branchPrefix.gitInfo` asks git and `gh`: wave 5.
//!
//! Input the original's validation would refuse goes back to the original, so its error is
//! the answer. Nothing is written before that.

use rusqlite::OptionalExtension;
use serde_json::{Map, Value, json};

use super::workspace::json_value;
use super::{Answer, Ctx, read_db, write_db};
use crate::js;
use crate::node_path;
use crate::trpc::{Call, Output, procedure_error};

/// `BRANCH_PREFIX_MODES` (shared/workspace-launch/branch.ts).
const BRANCH_PREFIX_MODES: [&str; 4] = ["none", "github", "author", "custom"];
/// `CHAT_RETENTION_DEFAULT_DAYS` and `CHAT_RETENTION_CHOICES` (chat-retention.ts).
const CHAT_RETENTION_DEFAULT_DAYS: i64 = 90;
const CHAT_RETENTION_CHOICES: [i64; 5] = [30, 90, 180, 365, 0];
/// `z.string().max(8_000)`: zod 4.6 measures strings in code points, not UTF-16 units
/// (`$ZodCheckMaxLength`, zod/v4/core/checks.js).
const CLAUDE_INSTRUCTIONS_MAX: usize = 8_000;
/// `DEFAULT_CLAUDE_INSTRUCTIONS` (claude-instructions.ts): four sentences joined by a space.
pub const DEFAULT_CLAUDE_INSTRUCTIONS: &str = "Answer in short sentences. \
Start with a one-line overview of the situation, then give your recommendation. \
Back every claim with a fact you checked in this session: a file and line, command output, \
or a source link, and say plainly when something is unverified. \
Never over-promise: do not say something works, is fixed or is done unless you verified it, \
and state limits and risks.";

fn success() -> Answer {
    Answer::Value(Output::json(json!({ "success": true })))
}

fn answer(value: Value) -> Answer {
    Answer::Value(Output::json(value))
}

/// The input object as zod sees it, or `None` for the original to answer. superjson's
/// `undefined` annotations (`{"values": {"key": ["undefined"]}, "v": 1}`) make their key absent,
/// whatever the JSON holds there. Other meta goes to the original: a `Date` sent where a string
/// is expected reads as a string here, and zod refuses it there. So does an annotation path
/// superjson treats specially (nested, escaped, or a prototype key it refuses).
fn input(call: &Call) -> Option<Map<String, Value>> {
    let mut object = call.input_json()?.as_object()?.clone();
    if let Some(meta) = call.input.as_ref().and_then(|i| i.get("meta")) {
        let meta = meta.as_object()?;
        if meta.keys().any(|k| k != "values" && k != "v") {
            return None;
        }
        for (path, kind) in meta.get("values")?.as_object()? {
            let plain = !path.is_empty()
                && !path.contains(['.', '\\'])
                && !["__proto__", "constructor", "prototype"].contains(&path.as_str());
            if !plain || *kind != json!(["undefined"]) {
                return None;
            }
            object.remove(path);
        }
    }
    Some(object)
}

/// A stored value as better-sqlite3 hands it to JavaScript, or `None` where that differs from
/// plain JSON: a BLOB (a `Buffer`), a REAL that is not finite, an INTEGER past 2^53 (rounded
/// to a double there).
fn stored(value: rusqlite::types::ValueRef<'_>) -> Option<Value> {
    use rusqlite::types::ValueRef;
    match value {
        ValueRef::Blob(_) => None,
        ValueRef::Real(f) if !f.is_finite() => None,
        ValueRef::Integer(i) if i.unsigned_abs() > 1 << 53 => None,
        other => Some(json_value(other)),
    }
}

/// Columns of the settings row, read in one statement: `None` when the read failed or a value
/// is one `stored` leaves to the original, `Some(None)` when there is no row. `scan_first`
/// reads the first row as drizzle's `select().from(hostSettings).get()` does; otherwise the
/// row with `id = 1`.
async fn columns(
    ctx: &Ctx,
    names: &'static [&'static str],
    scan_first: bool,
) -> Option<Option<Vec<Value>>> {
    let list = names
        .iter()
        .map(|n| format!("\"{n}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let filter = if scan_first {
        ""
    } else {
        " where \"host_settings\".\"id\" = 1"
    };
    let sql = format!("select {list} from \"host_settings\"{filter} limit 1");
    let row = read_db(ctx, move |conn| {
        conn.query_row(&sql, [], |r| {
            (0..names.len())
                .map(|i| Ok(stored(r.get_ref(i)?)))
                .collect::<rusqlite::Result<Vec<Option<Value>>>>()
        })
        .optional()
    })
    .await?;
    match row {
        None => Some(None),
        Some(values) => values.into_iter().collect::<Option<Vec<_>>>().map(Some),
    }
}

/// One column of the settings row; see `columns`.
async fn column(ctx: &Ctx, name: &'static str, scan_first: bool) -> Option<Option<Value>> {
    let names: &'static [&'static str] = match name {
        "chat_retention_days" => &["chat_retention_days"],
        "claude_instructions" => &["claude_instructions"],
        "worktree_base_dir" => &["worktree_base_dir"],
        _ => return None,
    };
    let row = columns(ctx, names, scan_first).await?;
    Some(row.and_then(|mut values| values.pop()))
}

/// Upserts columns of the settings row as the original does: insert row 1 with them, or set
/// them on the row that is there.
async fn upsert(ctx: &Ctx, columns: &'static [&'static str], values: Vec<Value>) -> Answer {
    let names = columns
        .iter()
        .map(|c| format!("\"{c}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let marks = (1..=columns.len())
        .map(|i| format!("?{i}"))
        .collect::<Vec<_>>()
        .join(", ");
    let sets = columns
        .iter()
        .enumerate()
        .map(|(i, c)| format!("\"{c}\" = ?{}", i + 1))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "insert into \"host_settings\" (\"id\", {names}) values (1, {marks}) on conflict (\"id\") do update set {sets}"
    );
    let written = write_db(ctx, move |tx| {
        let params: Vec<rusqlite::types::Value> = values.iter().map(sql_value).collect();
        tx.execute(&sql, rusqlite::params_from_iter(params))
    })
    .await;
    match written {
        Some(_) => success(),
        None => Answer::Original,
    }
}

fn sql_value(value: &Value) -> rusqlite::types::Value {
    use rusqlite::types::Value as Sql;
    match value {
        Value::String(s) => Sql::Text(s.clone()),
        Value::Number(n) => n
            .as_i64()
            .map_or_else(|| Sql::Real(n.as_f64().unwrap_or_default()), Sql::Integer),
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        _ => Sql::Null,
    }
}

// ── branchPrefix ─────────────────────────────────────────────────────

pub async fn branch_prefix_get(ctx: Ctx) -> Answer {
    // One read, as the original's: a write between two reads would mix two rows.
    let names = &["branch_prefix_mode", "branch_prefix_custom"];
    let Some(row) = columns(&ctx, names, true).await else {
        return Answer::Original;
    };
    let mut values = row.unwrap_or_default().into_iter();
    let mode = values
        .next()
        .filter(|m| !m.is_null())
        .unwrap_or(json!("none"));
    let custom = values.next().unwrap_or(Value::Null);
    answer(json!({ "mode": mode, "customPrefix": custom }))
}

pub async fn branch_prefix_set(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = input(&call) else {
        return Answer::Original;
    };
    let mode = match input.get("mode") {
        Some(Value::String(m)) if BRANCH_PREFIX_MODES.contains(&m.as_str()) => m.clone(),
        _ => return Answer::Original,
    };
    let custom = match input.get("customPrefix") {
        None | Some(Value::Null) => Value::Null,
        Some(Value::String(s)) => json!(s),
        Some(_) => return Answer::Original,
    };
    upsert(
        &ctx,
        &["branch_prefix_mode", "branch_prefix_custom"],
        vec![json!(mode), custom],
    )
    .await
}

// ── chatRetention ────────────────────────────────────────────────────

pub async fn chat_retention_get(ctx: Ctx) -> Answer {
    let Some(days) = column(&ctx, "chat_retention_days", false).await else {
        return Answer::Original;
    };
    let days = days
        .filter(|d| !d.is_null())
        .unwrap_or(json!(CHAT_RETENTION_DEFAULT_DAYS));
    answer(json!({ "days": days }))
}

pub async fn chat_retention_set(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = input(&call) else {
        return Answer::Original;
    };
    // `z.number().int()` and one of the choices. `-0` is left to the original: it binds a
    // JavaScript `-0`, which this does not reproduce.
    let days = input
        .get("days")
        .and_then(Value::as_f64)
        .filter(|d| d.fract() == 0.0 && !(*d == 0.0 && d.is_sign_negative()))
        .and_then(|d| CHAT_RETENTION_CHOICES.into_iter().find(|c| *c as f64 == d));
    let Some(days) = days else {
        return Answer::Original;
    };
    upsert(&ctx, &["chat_retention_days"], vec![json!(days)]).await
}

// ── claudeInstructions ───────────────────────────────────────────────

pub async fn claude_instructions_get(ctx: Ctx) -> Answer {
    let Some(stored) = column(&ctx, "claude_instructions", false).await else {
        return Answer::Original;
    };
    let stored = stored.filter(|t| !t.is_null());
    let text = match &stored {
        None => DEFAULT_CLAUDE_INSTRUCTIONS,
        Some(Value::String(text)) => js::trim(text),
        // `.trim()` on a number throws there.
        Some(_) => return Answer::Original,
    };
    answer(json!({
        "text": text,
        "isDefault": stored.is_none(),
        "defaultText": DEFAULT_CLAUDE_INSTRUCTIONS,
    }))
}

pub async fn claude_instructions_set(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = input(&call) else {
        return Answer::Original;
    };
    let Some(Value::String(text)) = input.get("text") else {
        return Answer::Original;
    };
    if text.chars().count() > CLAUDE_INSTRUCTIONS_MAX {
        return Answer::Original;
    }
    let text = js::trim(text).to_owned();
    upsert(&ctx, &["claude_instructions"], vec![json!(text)]).await
}

pub async fn claude_instructions_reset(ctx: Ctx) -> Answer {
    upsert(&ctx, &["claude_instructions"], vec![Value::Null]).await
}

// ── worktreeLocation ─────────────────────────────────────────────────

const WORKTREE_LOCATION_ERROR: &str = "Worktree location must be an absolute path or start with ~";

/// `normalizeWorktreeBaseDir` (workspace-creation/shared/worktree-paths.ts): `Err` is its
/// `BAD_REQUEST`.
fn normalize_worktree_base_dir(input: Option<&str>, home: &str) -> Result<Option<String>, ()> {
    let trimmed = js::trim(input.unwrap_or_default());
    if trimmed.is_empty() {
        return Ok(None);
    }
    if let Some(rest) = trimmed.strip_prefix('~')
        && (rest.is_empty() || rest.starts_with('/') || rest.starts_with('\\'))
    {
        return Ok(Some(node_path::normalize(&node_path::join(&[home, rest]))));
    }
    if !node_path::is_absolute(trimmed) {
        return Err(());
    }
    node_path::resolve(&[trimmed]).map(Some).ok_or(())
}

fn worktree_location(ctx: &Ctx, base_dir: Value) -> Option<Value> {
    let app_home = ctx.app_home()?;
    Some(json!({
        "worktreeBaseDir": base_dir,
        "defaultWorktreeBaseDir": node_path::join(&[&app_home, "worktrees"]),
    }))
}

pub async fn worktree_location_get(ctx: Ctx) -> Answer {
    // No row: the original inserts one, from a legacy setting it reads from its environment.
    let Some(Some(base_dir)) = column(&ctx, "worktree_base_dir", false).await else {
        return Answer::Original;
    };
    worktree_location(&ctx, base_dir).map_or(Answer::Original, answer)
}

pub async fn worktree_location_set(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = input(&call) else {
        return Answer::Original;
    };
    let path = match input.get("path") {
        Some(Value::Null) => None,
        Some(Value::String(path)) => Some(path.as_str()),
        _ => return Answer::Original,
    };
    let Some(home) = ctx.home.clone() else {
        return Answer::Original;
    };
    let base_dir = match normalize_worktree_base_dir(path, &home) {
        Ok(dir) => dir.map_or(Value::Null, Value::String),
        Err(()) => {
            let (shape, meta) = procedure_error("BAD_REQUEST", WORKTREE_LOCATION_ERROR, &call.path);
            return Answer::Error(shape, meta);
        }
    };
    let Some(out) = worktree_location(&ctx, base_dir.clone()) else {
        return Answer::Original;
    };
    match upsert(&ctx, &["worktree_base_dir"], vec![base_dir]).await {
        Answer::Value(_) => answer(out),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktree_locations_are_normalized_as_the_original_does() {
        let home = "/Users/me";
        type Case<'a> = (Option<&'a str>, Result<Option<&'a str>, ()>);
        let cases: [Case<'_>; 11] = [
            (None, Ok(None)),
            (Some("  \u{a0}"), Ok(None)),
            (Some("~"), Ok(Some("/Users/me"))),
            (Some("~/wt/"), Ok(Some("/Users/me/wt/"))),
            (Some("~\\wt"), Ok(Some("/Users/me/\\wt"))),
            (Some(" /a/b/../c/ "), Ok(Some("/a/c"))),
            (Some("/"), Ok(Some("/"))),
            (Some("//a//b"), Ok(Some("/a/b"))),
            (Some("~user/x"), Err(())),
            (Some("relative/x"), Err(())),
            (Some("./x"), Err(())),
        ];
        for (input, expected) in cases {
            assert_eq!(
                normalize_worktree_base_dir(input, home),
                expected.map(|o| o.map(str::to_owned)),
                "{input:?}"
            );
        }
    }

    #[test]
    fn the_default_instructions_are_the_four_sentences() {
        assert_eq!(DEFAULT_CLAUDE_INSTRUCTIONS.matches(". ").count(), 3);
        assert!(DEFAULT_CLAUDE_INSTRUCTIONS.ends_with("state limits and risks."));
        assert!(!DEFAULT_CLAUDE_INSTRUCTIONS.contains("  "));
    }

    #[test]
    fn values_better_sqlite3_reads_differently_go_to_the_original() {
        use rusqlite::types::ValueRef;
        assert_eq!(stored(ValueRef::Integer(30)), Some(json!(30)));
        assert_eq!(stored(ValueRef::Real(30.0)), Some(json!(30)));
        assert_eq!(stored(ValueRef::Text(b"x")), Some(json!("x")));
        assert_eq!(stored(ValueRef::Null), Some(Value::Null));
        assert_eq!(stored(ValueRef::Integer(1 << 53)), Some(json!(1_i64 << 53)));
        assert_eq!(stored(ValueRef::Integer((1 << 53) + 1)), None);
        assert_eq!(stored(ValueRef::Real(f64::INFINITY)), None);
        assert_eq!(stored(ValueRef::Blob(b"ab")), None);
    }

    #[test]
    fn input_with_typed_meta_goes_to_the_original() {
        let call = |input: Value| Call {
            path: "settings.claudeInstructions.set".into(),
            input: Some(input),
        };
        let plain = call(json!({ "json": { "text": "x" } }));
        assert!(input(&plain).is_some());
        // An `undefined` annotation makes its key absent, whatever the JSON holds there.
        let undefined = call(json!({
            "json": { "mode": "none", "customPrefix": "abc" },
            "meta": { "values": { "customPrefix": ["undefined"] }, "v": 1 },
        }));
        assert_eq!(
            input(&undefined),
            json!({ "mode": "none" }).as_object().cloned()
        );
        for path in ["constructor", "__proto__", "a.b", "", "a\\.b"] {
            let odd = call(json!({
                "json": { "mode": "none" },
                "meta": { "values": { path: ["undefined"] }, "v": 1 },
            }));
            assert!(input(&odd).is_none(), "{path:?}");
        }
        let root = call(json!({ "json": null, "meta": { "values": ["undefined"], "v": 1 } }));
        assert!(input(&root).is_none());
        let date = call(json!({
            "json": { "text": "2026-11-23T00:00:00.000Z" },
            "meta": { "values": { "text": ["Date"] }, "v": 1 },
        }));
        assert!(input(&date).is_none());
        assert!(input(&call(json!({ "json": "text" }))).is_none());
    }
}
