//! `project` settings writes (trpc/router/project/project.ts, wave 3b): `update`, `setIcon`,
//! `setColor`, `setWorktreeBaseDir`, `setNamingInstructions`, `setSparseCheckoutPaths` and
//! `setBranchPrefix`. The first three go through `updateLocalProject`, which bumps
//! `updatedAt` and broadcasts `project:changed`: here that message goes through the bridge once
//! the write has committed. The other four write their column only, as the original does.

use rusqlite::{OptionalExtension, params};
use serde_json::{Map, Value, json};

use super::config::is_uuid;
use super::project::{Row, field, or_number, read_projects, text};
use super::settings::{BRANCH_PREFIX_MODES, WORKTREE_LOCATION_ERROR, normalize_worktree_base_dir};
use super::{Answer, Ctx, write_db};
use crate::bridge::{Change, Message};
use crate::js;
use crate::trpc::{Call, Output, procedure_error};

const NOT_SET_UP: &str = "Project is not set up on this host";
/// `MAX_PROJECT_ICON_LENGTH`. zod 4.6 measures a string in code points, not UTF-16 units
/// (`$ZodCheckMaxLength`, zod/v4/core/checks.js), as every length here.
const MAX_ICON_LENGTH: usize = 256 * 1024;
/// `MAX_NAMING_INSTRUCTIONS_LENGTH`.
const MAX_NAMING_INSTRUCTIONS_LENGTH: usize = 2000;
/// The input schema of `setSparseCheckoutPaths`: at most 1000 entries of 1024 code points.
const MAX_SPARSE_INPUTS: usize = 1000;
const MAX_SPARSE_INPUT_LENGTH: usize = 1024;
/// `MAX_SPARSE_CHECKOUT_PATHS` (sparse-checkout.ts).
const MAX_SPARSE_CHECKOUT_PATHS: usize = 200;

/// What a write found: a value to answer, or the original's error for a missing project.
enum Done {
    Value(Value),
    NotFound(String),
}

fn code_points(s: &str) -> usize {
    s.chars().count()
}

/// The input object and its `projectId` (`z.string().uuid()`); `None` for the original.
fn input(call: &Call) -> Option<(String, Map<String, Value>)> {
    let input = super::input::object(call)?;
    let id = input.get("projectId")?.as_str()?;
    is_uuid(id).then(|| (id.to_owned(), input.clone()))
}

fn answer(call: &Call, written: Option<Done>) -> Answer {
    match written {
        None => Answer::Original,
        Some(Done::Value(value)) => Answer::Value(Output::json(value)),
        Some(Done::NotFound(message)) => Answer::not_found(&message, &call.path),
    }
}

/// `getLocalProject`: a live project row.
pub(super) fn live_row(tx: &rusqlite::Connection, id: &str) -> rusqlite::Result<Option<Row>> {
    Ok(read_projects(
        tx,
        "(\"projects\".\"id\" = ?1 and \"projects\".\"deleted_at\" is null) limit 1",
        &[&id],
    )?
    .into_iter()
    .next())
}

/// `toProjectSnapshot` without tag settings.
pub(super) fn snapshot(row: &Row) -> Value {
    let name = [
        text(row, "name").to_owned(),
        js::basename(text(row, "repoPath")),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_else(|| text(row, "id").to_owned());
    json!({
        "id": field(row, "id"),
        "name": name,
        "repoPath": field(row, "repoPath"),
        "repoOwner": field(row, "repoOwner"),
        "repoName": field(row, "repoName"),
        "repoUrl": field(row, "repoUrl"),
        "worktreeBaseDir": field(row, "worktreeBaseDir"),
        "icon": field(row, "icon"),
        "color": field(row, "color"),
        "createdAt": field(row, "createdAt"),
        "updatedAt": or_number(&field(row, "updatedAt"), &field(row, "createdAt")),
    })
}

/// `updateLocalProject` for one column, then `project:changed` through the bridge.
async fn update_local(
    ctx: Ctx,
    call: Call,
    id: String,
    column: &'static str,
    value: Value,
) -> Answer {
    let Some(bridge) = ctx.bridge.clone() else {
        return Answer::Original;
    };
    let now = super::agent_configs::now_ms();
    let project_id = id.clone();
    let written = write_db(&ctx, move |tx| {
        if live_row(tx, &project_id)?.is_none() {
            return Ok(Done::NotFound(NOT_SET_UP.to_owned()));
        }
        tx.execute(
            &format!(
                "update \"projects\" set \"{column}\" = ?1, \"updated_at\" = ?2 where \"projects\".\"id\" = ?3"
            ),
            params![value.as_str(), now, project_id],
        )?;
        Ok(match live_row(tx, &project_id)? {
            Some(row) => Done::Value(snapshot(&row)),
            None => Done::NotFound(NOT_SET_UP.to_owned()),
        })
    })
    .await;
    if matches!(written, Some(Done::Value(_))) {
        let message = Message::Project {
            project_id: id.clone(),
            change: Change::Updated,
        };
        if let Err(error) = bridge.publish(&[message]).await {
            eprintln!("[front-door] project:changed for {id} was not sent: {error:#}");
        }
    }
    answer(&call, written)
}

/// A column write on a live project, `... where id = ? and deleted_at is null returning id`.
async fn set_column(
    ctx: &Ctx,
    id: String,
    sets: &'static str,
    values: Vec<Option<String>>,
    not_found: String,
    out: Value,
) -> Option<Done> {
    write_db(ctx, move |tx| {
        let mut bound: Vec<&dyn rusqlite::ToSql> = values.iter().map(|v| v as _).collect();
        bound.push(&id);
        let id_mark = bound.len();
        let updated: Option<String> = tx
            .query_row(
                &format!(
                    "update \"projects\" set {sets} where (\"projects\".\"id\" = ?{id_mark} and \"projects\".\"deleted_at\" is null) returning \"id\""
                ),
                bound.as_slice(),
                |r| r.get(0),
            )
            .optional()?;
        Ok(match updated {
            Some(_) => Done::Value(out),
            None => Done::NotFound(not_found),
        })
    })
    .await
}

pub async fn update(ctx: Ctx, call: Call) -> Answer {
    let Some((id, input)) = input(&call) else {
        return Answer::Original;
    };
    let Some(name) = input
        .get("name")
        .and_then(Value::as_str)
        .filter(|n| !n.is_empty())
    else {
        return Answer::Original;
    };
    let name = json!(name);
    update_local(ctx, call, id, "name", name).await
}

/// `setIcon`'s schema: an image data URI within the limit, `"none"`, or `null`.
fn icon_input(value: Option<&Value>) -> Option<Value> {
    match value? {
        Value::Null => Some(Value::Null),
        Value::String(s)
            if s == "none"
                || (s.starts_with("data:image/") && code_points(s) <= MAX_ICON_LENGTH) =>
        {
            Some(json!(s))
        }
        _ => None,
    }
}

pub async fn set_icon(ctx: Ctx, call: Call) -> Answer {
    let Some((id, input)) = input(&call) else {
        return Answer::Original;
    };
    let Some(icon) = icon_input(input.get("icon")) else {
        return Answer::Original;
    };
    update_local(ctx, call, id, "icon", icon).await
}

/// `setColor`'s schema: `/^#[0-9a-fA-F]{6}$/` or `null`.
fn color_input(value: Option<&Value>) -> Option<Value> {
    match value? {
        Value::Null => Some(Value::Null),
        Value::String(s)
            if s.len() == 7
                && s.starts_with('#')
                && s.bytes().skip(1).all(|b| b.is_ascii_hexdigit()) =>
        {
            Some(json!(s))
        }
        _ => None,
    }
}

pub async fn set_color(ctx: Ctx, call: Call) -> Answer {
    let Some((id, input)) = input(&call) else {
        return Answer::Original;
    };
    let Some(color) = color_input(input.get("color")) else {
        return Answer::Original;
    };
    update_local(ctx, call, id, "color", color).await
}

pub async fn set_worktree_base_dir(ctx: Ctx, call: Call) -> Answer {
    let Some((id, input)) = input(&call) else {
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
    // Normalized before the project is looked up, as the original does.
    let Ok(base_dir) = normalize_worktree_base_dir(path, &home) else {
        let (shape, meta) = procedure_error("BAD_REQUEST", WORKTREE_LOCATION_ERROR, &call.path);
        return Answer::Error(shape, meta);
    };
    let out = json!({ "id": id, "worktreeBaseDir": base_dir });
    let written = write_db(&ctx, move |tx| {
        if live_row(tx, &id)?.is_none() {
            return Ok(Done::NotFound(NOT_SET_UP.to_owned()));
        }
        tx.execute(
            "update \"projects\" set \"worktree_base_dir\" = ?1 where \"projects\".\"id\" = ?2",
            params![base_dir, id],
        )?;
        Ok(Done::Value(out))
    })
    .await;
    answer(&call, written)
}

pub async fn set_naming_instructions(ctx: Ctx, call: Call) -> Answer {
    let Some((id, input)) = input(&call) else {
        return Answer::Original;
    };
    let instructions = match input.get("instructions") {
        Some(Value::Null) => None,
        Some(Value::String(s)) if code_points(s) <= MAX_NAMING_INSTRUCTIONS_LENGTH => {
            Some(js::trim(s).to_owned()).filter(|t| !t.is_empty())
        }
        _ => return Answer::Original,
    };
    let out = json!({ "namingInstructions": instructions });
    let written = set_column(
        &ctx,
        id,
        "\"naming_instructions\" = ?1",
        vec![instructions],
        NOT_SET_UP.to_owned(),
        out,
    )
    .await;
    answer(&call, written)
}

/// `normalizeSparseCheckoutPaths`, after the input schema: `None` where the original refuses
/// the input (its `BAD_REQUEST`s and zod's).
fn sparse_input(value: Option<&Value>) -> Option<Vec<String>> {
    let Value::Array(items) = value? else {
        return None;
    };
    if items.len() > MAX_SPARSE_INPUTS {
        return None;
    }
    let mut entries = Vec::with_capacity(items.len());
    for item in items {
        let s = item
            .as_str()
            .filter(|s| code_points(s) <= MAX_SPARSE_INPUT_LENGTH)?;
        entries.push(s);
    }
    let mut paths: Vec<String> = Vec::new();
    for entry in entries {
        if let Some(path) = super::project::classify_entry(entry).ok()?
            && !paths.contains(&path)
        {
            paths.push(path);
        }
    }
    (paths.len() <= MAX_SPARSE_CHECKOUT_PATHS).then_some(paths)
}

pub async fn set_sparse_checkout_paths(ctx: Ctx, call: Call) -> Answer {
    let Some((id, input)) = input(&call) else {
        return Answer::Original;
    };
    let Some(paths) = sparse_input(input.get("paths")) else {
        return Answer::Original;
    };
    // `serializeSparseCheckoutPaths`: JSON.stringify writes a string array as serde does.
    let stored = if paths.is_empty() {
        None
    } else {
        serde_json::to_string(&paths).ok()
    };
    let out = json!({ "sparseCheckoutPaths": paths });
    let written = set_column(
        &ctx,
        id,
        "\"sparse_checkout_paths\" = ?1",
        vec![stored],
        NOT_SET_UP.to_owned(),
        out,
    )
    .await;
    answer(&call, written)
}

pub async fn set_branch_prefix(ctx: Ctx, call: Call) -> Answer {
    let Some((id, input)) = input(&call) else {
        return Answer::Original;
    };
    let mode = match input.get("mode") {
        Some(Value::Null) => None,
        Some(Value::String(m)) if BRANCH_PREFIX_MODES.contains(&m.as_str()) => Some(m.clone()),
        _ => return Answer::Original,
    };
    let custom = match input.get("customPrefix") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => return Answer::Original,
    };
    let not_found = format!("Project not set up locally: {id}");
    let written = set_column(
        &ctx,
        id,
        "\"branch_prefix_mode\" = ?1, \"branch_prefix_custom\" = ?2",
        vec![mode, custom],
        not_found,
        json!({ "success": true }),
    )
    .await;
    answer(&call, written)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIVE: &str = "3b000000-0000-4000-8000-000000000001";
    const DELETED: &str = "3b000000-0000-4000-8000-000000000002";

    fn db() -> (tempfile::TempDir, Ctx) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("host.db");
        let created = rusqlite::Connection::open(&path).and_then(|c| {
            c.execute_batch(&format!(
                "pragma journal_mode = wal;
                 create table projects (id text primary key, repo_path text not null,
                     repo_provider text, repo_owner text, repo_name text, repo_url text,
                     remote_name text, worktree_base_dir text, branch_prefix_mode text,
                     branch_prefix_custom text, icon text, color text,
                     sparse_checkout_paths text, naming_instructions text,
                     name text not null default '', deleted_at integer,
                     deleted_by_user_id text, updated_at integer not null default 0,
                     created_at integer not null);
                 insert into projects (id, repo_path, created_at) values ('{LIVE}', '/r/live', 5);
                 insert into projects (id, repo_path, created_at, deleted_at)
                     values ('{DELETED}', '/r/gone', 5, 6);"
            ))
        });
        assert!(created.is_ok());
        let ctx = super::super::tests::ctx(&[
            ("HOST_DB_PATH", path.to_str().unwrap_or_default()),
            ("HOME", "/home/me"),
        ]);
        (dir, ctx)
    }

    fn call(path: &str, json: Value) -> Call {
        Call {
            path: path.to_owned(),
            input: Some(json!({ "json": json })),
        }
    }

    fn value(answer: Answer) -> Option<Value> {
        match answer {
            Answer::Value(out) => Some(out.json_value()),
            _ => None,
        }
    }

    fn column(ctx: &Ctx, id: &str, column: &str) -> Value {
        let path = ctx.db_path.clone().unwrap_or_default();
        rusqlite::Connection::open(path)
            .and_then(|c| {
                c.query_row(
                    &format!("select \"{column}\" from projects where id = ?1"),
                    [id],
                    |r| Ok(super::super::workspace::json_value(r.get_ref(0)?)),
                )
            })
            .unwrap_or(json!("unreadable"))
    }

    #[test]
    fn sparse_paths_are_normalized_or_refused_as_the_original_does() {
        let paths = |v: Value| sparse_input(Some(&v));
        assert_eq!(
            paths(json!(["./web/", " web ", "a\\b/", "", "."])),
            Some(vec!["web".to_owned(), "a/b".to_owned()])
        );
        assert_eq!(paths(json!(["../up"])), None);
        assert_eq!(paths(json!(["x/-flag"])), None);
        assert_eq!(paths(json!([5])), None);
        let many: Vec<String> = (0..201).map(|i| format!("d{i}")).collect();
        assert_eq!(paths(json!(many)), None);
        assert_eq!(
            paths(json!(vec!["same"; 1000])),
            Some(vec!["same".to_owned()])
        );
        assert_eq!(paths(json!(vec!["same"; 1001])), None);
    }

    #[test]
    fn icons_and_colors_follow_the_schema() {
        assert_eq!(icon_input(Some(&json!("none"))), Some(json!("none")));
        assert_eq!(icon_input(Some(&json!(null))), Some(Value::Null));
        assert_eq!(
            icon_input(Some(&json!("data:image/png;base64,AA"))),
            Some(json!("data:image/png;base64,AA"))
        );
        assert_eq!(icon_input(Some(&json!("https://x/icon.png"))), None);
        assert_eq!(icon_input(None), None);
        let big = format!("data:image/{}", "a".repeat(MAX_ICON_LENGTH));
        assert_eq!(icon_input(Some(&json!(big))), None);
        assert_eq!(color_input(Some(&json!("#a1B2c3"))), Some(json!("#a1B2c3")));
        assert_eq!(color_input(Some(&json!("#a1b2c"))), None);
        assert_eq!(color_input(Some(&json!("#a1b2c3\n"))), None);
        assert_eq!(color_input(Some(&json!("#gggggg"))), None);
    }

    #[test]
    fn the_snapshot_name_falls_back_to_the_folder_then_the_id() {
        let row = |name: &str, repo: &str| -> Row {
            serde_json::from_value(json!({
                "id": "p1", "name": name, "repoPath": repo, "createdAt": 5, "updatedAt": 0,
            }))
            .unwrap_or_default()
        };
        assert_eq!(snapshot(&row("Named", "/r/x"))["name"], "Named");
        assert_eq!(snapshot(&row("", "/r/x"))["name"], "x");
        assert_eq!(snapshot(&row("", "/"))["name"], "p1");
        assert_eq!(snapshot(&row("", "/r/x"))["updatedAt"], 5);
    }

    #[tokio::test]
    async fn column_writes_reach_live_projects_only() {
        let (_dir, ctx) = db();
        let set = |id: &str, text: &str| {
            call(
                "project.setNamingInstructions",
                json!({ "projectId": id, "instructions": text }),
            )
        };
        let done = set_naming_instructions(ctx.clone(), set(LIVE, "  ticket id first ")).await;
        assert_eq!(
            value(done),
            Some(json!({ "namingInstructions": "ticket id first" }))
        );
        assert_eq!(
            column(&ctx, LIVE, "naming_instructions"),
            json!("ticket id first")
        );
        assert_eq!(column(&ctx, LIVE, "updated_at"), json!(0));
        // zod 4.6 counts code points: 2000 of them pass, though they are 4000 UTF-16 units.
        let wide = "\u{1F600}".repeat(MAX_NAMING_INSTRUCTIONS_LENGTH);
        let long = set_naming_instructions(ctx.clone(), set(LIVE, &wide)).await;
        assert_eq!(value(long), Some(json!({ "namingInstructions": wide })));
        let blank = set_naming_instructions(ctx.clone(), set(LIVE, "   ")).await;
        assert_eq!(value(blank), Some(json!({ "namingInstructions": null })));
        assert_eq!(column(&ctx, LIVE, "naming_instructions"), Value::Null);
        let gone = set_naming_instructions(ctx.clone(), set(DELETED, "x")).await;
        assert!(matches!(gone, Answer::Error(..)));
        assert_eq!(column(&ctx, DELETED, "naming_instructions"), Value::Null);

        let prefix = call(
            "project.setBranchPrefix",
            json!({ "projectId": LIVE, "mode": "custom", "customPrefix": "me" }),
        );
        assert_eq!(
            value(set_branch_prefix(ctx.clone(), prefix).await),
            Some(json!({ "success": true }))
        );
        assert_eq!(column(&ctx, LIVE, "branch_prefix_custom"), json!("me"));

        let sparse = call(
            "project.setSparseCheckoutPaths",
            json!({ "projectId": LIVE, "paths": ["web/", "web", "api"] }),
        );
        assert_eq!(
            value(set_sparse_checkout_paths(ctx.clone(), sparse).await),
            Some(json!({ "sparseCheckoutPaths": ["web", "api"] }))
        );
        assert_eq!(
            column(&ctx, LIVE, "sparse_checkout_paths"),
            json!("[\"web\",\"api\"]")
        );

        let base = call(
            "project.setWorktreeBaseDir",
            json!({ "projectId": LIVE, "path": "~/trees" }),
        );
        assert_eq!(
            value(set_worktree_base_dir(ctx.clone(), base).await),
            Some(json!({ "id": LIVE, "worktreeBaseDir": "/home/me/trees" }))
        );
        let relative = call(
            "project.setWorktreeBaseDir",
            json!({ "projectId": DELETED, "path": "trees" }),
        );
        assert!(matches!(
            set_worktree_base_dir(ctx.clone(), relative).await,
            Answer::Error(..)
        ));
    }

    #[tokio::test]
    async fn event_writes_need_the_bridge() {
        let (_dir, ctx) = db();
        let rename = call(
            "project.update",
            json!({ "projectId": LIVE, "name": "New" }),
        );
        assert!(matches!(
            update(ctx.clone(), rename).await,
            Answer::Original
        ));
        assert_eq!(column(&ctx, LIVE, "name"), json!(""));
    }
}
