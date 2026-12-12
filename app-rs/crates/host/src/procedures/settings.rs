//! `settings` procedures on the one `host_settings` row (`id = 1`): the branch prefix
//! (trpc/router/settings/branch-prefix.ts), chat retention (chat-retention.ts), the worktree
//! location (worktree-location.ts) and the instructions for Claude
//! (terminal-agents/claude-instructions.ts), and `branchPrefix.gitInfo`, which asks git and `gh`.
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
pub(super) const BRANCH_PREFIX_MODES: [&str; 4] = ["none", "github", "author", "custom"];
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

fn input(call: &Call) -> Option<Map<String, Value>> {
    super::input::object(call)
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

/// Node's `execFile` default `maxBuffer`, on each of stdout and stderr.
const EXEC_FILE_MAX_OUTPUT: usize = 1024 * 1024;

/// simple-git's `getConfig(key)` reading of `config --null --show-origin --get-all <key>`:
/// origin and value pairs, the last value of `key`. A value holding a line break reads as
/// `name\nvalue` (simple-git's `splitOn`), so it counts only when that name is `key`.
fn last_config_value<'a>(output: &'a str, key: &str) -> Option<&'a str> {
    let parts: Vec<&str> = output.split('\0').collect();
    let mut last = None;
    for at in (0..parts.len().saturating_sub(1)).step_by(2) {
        let entry = parts[at + 1];
        let (name, value) = match entry.find('\n') {
            None => (key, entry),
            Some(0) => (entry, ""),
            Some(nl) => (&entry[..nl], &entry[nl + 1..]),
        };
        if name == key {
            last = Some(value);
        }
    }
    last
}

fn non_empty(text: &str) -> Option<String> {
    Some(js::trim(text).to_owned()).filter(|t| !t.is_empty())
}

/// The worker pool's limit on a task (`DEFAULT_TIMEOUT_MS`, workers/WorkerTaskRunner.ts).
const WORKER_TASK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// `branchPrefix.gitInfo` (`readGitIdentity`, runtime/git/identity.ts): the login `gh` is
/// signed in with and git's `user.name`, each `null` when it cannot be read. The config is read
/// in the home folder with this host's environment, `gh` runs in the login shell's. With no
/// login shell environment read, or past the worker task's limit, the original answers: it
/// gives `gh` its own environment then, and its timeout error is its own.
pub async fn branch_prefix_git_info(ctx: Ctx) -> Answer {
    // simple-git refuses a base folder that is not there; that error is the original's.
    let Some(home) = ctx
        .home
        .clone()
        .filter(|h| std::path::Path::new(h).is_dir())
    else {
        return Answer::Original;
    };
    let Some(env) = crate::git_env::shell_env().await else {
        return Answer::Original;
    };
    let login = async {
        match super::issues::gh(&["api", "user", "--jq", ".login"], &env).await {
            super::issues::Gh::Exited(out)
                if out.status.success()
                    && out.stdout.len() <= EXEC_FILE_MAX_OUTPUT
                    && out.stderr.len() <= EXEC_FILE_MAX_OUTPUT =>
            {
                non_empty(&String::from_utf8_lossy(&out.stdout))
            }
            _ => None,
        }
    };
    let args = [
        "config",
        "--null",
        "--show-origin",
        "--get-all",
        "user.name",
    ];
    let read = async { tokio::join!(login, super::project_create::run(&home, &args)) };
    let Ok((login, config)) = tokio::time::timeout(WORKER_TASK_TIMEOUT, read).await else {
        return Answer::Original;
    };
    let author = config
        .ok()
        .and_then(|out| last_config_value(&out, "user.name").and_then(non_empty));
    answer(json!({ "githubUsername": login, "authorName": author }))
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

/// Node's existing review worker reads this host-wide preference until phase 19 moves it to Rust.
pub async fn memory_auto_update(ctx: Ctx, call: Call, write: bool) -> Answer {
    let Some(home) = ctx.app_home() else {
        return Answer::Original;
    };
    let path = std::path::Path::new(&home).join("memory/auto-update");
    let selected = if write {
        let Some(enabled) = input(&call).and_then(|input| input.get("enabled")?.as_bool()) else {
            return Answer::Original;
        };
        Some(enabled)
    } else {
        None
    };
    match tokio::task::spawn_blocking(move || memory_auto_update_file(&path, selected)).await {
        Ok(Ok(enabled)) => answer(json!({"enabled": enabled})),
        _ => {
            let (shape, meta) = procedure_error(
                "INTERNAL_SERVER_ERROR",
                "Could not access memory update preference",
                &call.path,
            );
            Answer::Error(shape, meta)
        }
    }
}

fn memory_auto_update_file(
    path: &std::path::Path,
    selected: Option<bool>,
) -> std::io::Result<bool> {
    use std::io::{Error, ErrorKind, Write};
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let Some(enabled) = selected else {
        return match std::fs::read_to_string(path) {
            Ok(text) => Ok(text.trim() == "true"),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        };
    };
    let parent = path
        .parent()
        .ok_or_else(|| Error::other("Missing memory directory"))?;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(parent)?;
    let id = js::random_uuid().ok_or_else(|| Error::other("Could not mint temporary name"))?;
    let temporary = parent.join(format!(".auto-update-{id}"));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temporary)?;
    let result = file
        .write_all(if enabled { b"true" } else { b"false" })
        .and_then(|()| file.sync_all())
        .and_then(|()| std::fs::rename(&temporary, path));
    if result.is_err() {
        let _ = std::fs::remove_file(temporary);
    }
    result.map(|()| enabled)
}

#[test]
fn memory_auto_update_defaults_off_and_only_changes_the_preference() -> std::io::Result<()> {
    let dir = tempfile::tempdir()?;
    let preference = dir.path().join("auto-update");
    let pending = dir.path().join("pending.json");
    std::fs::write(&pending, "legacy bytes")?;
    assert!(!memory_auto_update_file(&preference, None)?);
    assert!(memory_auto_update_file(&preference, Some(true))?);
    assert!(memory_auto_update_file(&preference, None)?);
    assert!(!memory_auto_update_file(&preference, Some(false))?);
    assert!(!memory_auto_update_file(&preference, None)?);
    assert_eq!(std::fs::read_to_string(pending)?, "legacy bytes");
    Ok(())
}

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

pub(super) const WORKTREE_LOCATION_ERROR: &str =
    "Worktree location must be an absolute path or start with ~";

/// `normalizeWorktreeBaseDir` (workspace-creation/shared/worktree-paths.ts): `Err` is its
/// `BAD_REQUEST`.
pub(super) fn normalize_worktree_base_dir(
    input: Option<&str>,
    home: &str,
) -> Result<Option<String>, ()> {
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
    fn the_config_value_is_read_as_simple_git_reads_it() {
        let key = "user.name";
        assert_eq!(last_config_value("", key), None);
        assert_eq!(
            last_config_value("file:/h/.gitconfig\0Ann\0", key),
            Some("Ann")
        );
        // The last of several, from any file.
        let several = "file:/etc/gitconfig\0Sys\0file:/h/.gitconfig\0Ann \0";
        assert_eq!(last_config_value(several, key), Some("Ann "));
        // A line break splits off a name, which then has to be the key.
        let broken = "file:a\0Ann\0file:b\0two\nlines\0file:c\0user.name\nBea\0file:d\0\nlead\0";
        assert_eq!(last_config_value(broken, key), Some("Bea"));
        assert_eq!(non_empty(" \n"), None);
        assert_eq!(non_empty(" Ann\n").as_deref(), Some("Ann"));
    }

    #[tokio::test]
    async fn git_info_without_a_home_folder_goes_to_the_original() {
        let mut ctx = super::super::tests::ctx(&[]);
        ctx.home = Some("/nonexistent/organon-home".into());
        assert!(matches!(
            branch_prefix_git_info(ctx).await,
            Answer::Original
        ));
    }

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
}
