//! `tagFolders.list`, and its writes `upsert` and `delete` (wave 4) (trpc/router/tag-folders,
//! tag-folders/tag-folder-store.ts). A write sends `tag-folders:changed` through the bridge, with
//! what the writer sees, as the original's own write does.

use rusqlite::{OptionalExtension, params};
use serde_json::{Map, Value, json};

use super::workspace::json_value;
use super::{Answer, Caller, Ctx, read_db, write_db};
use crate::bridge::Message;
use crate::js;
use crate::trpc::{Call, Output, procedure_error};

pub(super) struct Folder {
    pub(super) scope: String,
    pub(super) tag: String,
    creator: Option<String>,
    pub(super) display_name: Value,
    pub(super) color: Value,
    pub(super) tab_order: Value,
}

fn read_all(conn: &rusqlite::Connection) -> rusqlite::Result<Vec<Folder>> {
    read(conn, "", [])
}

/// The rows in the order SQLite gives them for `filter`: which of two rows for one folder a
/// viewer with no identity sees depends on it, as in the original.
fn read<P: rusqlite::Params>(
    conn: &rusqlite::Connection,
    filter: &str,
    params: P,
) -> rusqlite::Result<Vec<Folder>> {
    conn.prepare(&format!(
        "select \"scope\", \"tag\", \"created_by_user_id\", \"display_name\", \"color\", \"tab_order\" from \"tag_folder_settings\"{filter}"
    ))?
    .query_map(params, |r| {
        let creator: String = r.get(2)?;
        Ok(Folder {
            scope: r.get(0)?,
            tag: r.get(1)?,
            creator: (!creator.is_empty()).then_some(creator),
            display_name: json_value(r.get_ref(3)?),
            color: json_value(r.get_ref(4)?),
            tab_order: json_value(r.get_ref(5)?),
        })
    })?
    .collect()
}

/// `getAllTagFolderSettings`: what `viewer` sees, by scope then tag.
pub(super) fn all_visible(
    conn: &rusqlite::Connection,
    viewer: Option<&str>,
) -> rusqlite::Result<Vec<Folder>> {
    Ok(visible(read_all(conn)?, viewer))
}

pub async fn list(ctx: Ctx, caller: Caller) -> Answer {
    let viewer = caller.user_id.clone();
    let Some(chosen) = read_db(&ctx, move |conn| all_visible(conn, viewer.as_deref())).await else {
        return Answer::Original;
    };
    let out: Vec<Value> = chosen
        .into_iter()
        .map(|f| {
            json!({
                "scope": f.scope,
                "tag": f.tag,
                "displayName": f.display_name,
                "color": f.color,
                "tabOrder": f.tab_order,
            })
        })
        .collect();
    Answer::Value(Output::json(Value::Array(out)))
}

fn visible(rows: Vec<Folder>, viewer: Option<&str>) -> Vec<Folder> {
    // visibleRows: one row per (scope, tag), the viewer's own winning over a creator-less one,
    // in first-seen order like a JavaScript Map.
    let mut keys: Vec<(String, String)> = Vec::new();
    let mut chosen: Vec<Folder> = Vec::new();
    for row in rows {
        let creator = row.creator.as_deref();
        if !(creator.is_none() || viewer.is_none() || creator == viewer) {
            continue;
        }
        let key = (row.scope.clone(), row.tag.clone());
        let own = creator.is_some() && creator == viewer;
        match keys.iter().position(|k| *k == key) {
            None => {
                keys.push(key);
                chosen.push(row);
            }
            Some(at) if own => chosen[at] = row,
            Some(_) => {}
        }
    }
    chosen.sort_by(|a, b| {
        js::locale_compare(&a.scope, &b.scope).then_with(|| js::locale_compare(&a.tag, &b.tag))
    });
    chosen
}

/// `workspaceTagInputSchema`: trimmed and lower case, 1 to 64 long, no control character.
/// `None` for the original: a refused tag, or one outside ASCII, whose JavaScript lower case
/// and length are not reproduced here.
pub(super) fn tag_input(value: &Value) -> Option<String> {
    let tag = value.as_str()?;
    if !tag.is_ascii() || tag.chars().any(|c| c.is_ascii_control()) {
        return None;
    }
    let tag = js::trim(tag).to_ascii_lowercase();
    (!tag.is_empty() && tag.len() <= 64).then_some(tag)
}

/// `tagFolderScopeInputSchema`: the Sessions lane or a project id.
fn scope_input(value: &Value) -> Option<String> {
    let scope = value.as_str()?;
    (scope == "sessions" || super::config::is_uuid(scope)).then(|| scope.to_owned())
}

/// A nullish string field: absent keeps the stored value (`None`), `null` clears it.
fn text_field(
    input: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
) -> Option<Option<Value>> {
    match input.get(key) {
        None => Some(None),
        Some(Value::Null) => Some(Some(Value::Null)),
        Some(Value::String(text)) => {
            let length = text.chars().count();
            (min..=max)
                .contains(&length)
                .then(|| Some(Value::String(text.clone())))
        }
        Some(_) => None,
    }
}

/// `z.number().int().nullish()`, for integers JSON spells as such.
fn tab_order_field(input: &Map<String, Value>) -> Option<Option<Value>> {
    match input.get("tabOrder") {
        None => Some(None),
        Some(Value::Null) => Some(Some(Value::Null)),
        Some(Value::Number(n)) => n
            .as_i64()
            // zod's `int()` takes safe integers only.
            .filter(|n| n.unsigned_abs() <= 9_007_199_254_740_991)
            .map(|n| Some(json!(n))),
        Some(_) => None,
    }
}

/// `getTagFolderSettings`: one scope as `viewer` sees it, by tag.
pub(super) fn scope_settings(
    conn: &rusqlite::Connection,
    scope: &str,
    viewer: Option<&str>,
) -> rusqlite::Result<Value> {
    let rows = read(
        conn,
        " where \"tag_folder_settings\".\"scope\" = ?1",
        [scope],
    )?;
    Ok(Value::Array(
        visible(rows, viewer)
            .into_iter()
            .map(|f| {
                json!({
                    "tag": f.tag,
                    "displayName": f.display_name,
                    "color": f.color,
                    "tabOrder": f.tab_order,
                })
            })
            .collect(),
    ))
}

/// `hasTagFolderScope`: the Sessions lane, or a live project.
fn scope_exists(tx: &rusqlite::Transaction<'_>, scope: &str) -> rusqlite::Result<bool> {
    if scope == "sessions" {
        return Ok(true);
    }
    tx.query_row(
        "select \"id\" from \"projects\" where (\"projects\".\"id\" = ?1 and \"projects\".\"deleted_at\" is null) limit 1",
        [scope],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .map(|found| found.is_some())
}

/// What an upsert sets; a field left out keeps its stored value.
struct Patch {
    display_name: Option<Value>,
    color: Option<Value>,
    tab_order: Option<Value>,
}

/// Writes one folder's row, or deletes it when `patch` is `None`, and answers the scope as the
/// writer sees it; `Some(None)` (nothing written) for a scope that is not there, which the
/// original refuses with `NOT_FOUND`, and `None` for a database that failed.
async fn write(
    ctx: &Ctx,
    caller: &Caller,
    scope: String,
    tag: String,
    patch: Option<Patch>,
) -> Option<Option<Value>> {
    let viewer = caller.user_id.clone();
    let now = super::agent_configs::now_ms();
    write_db(ctx, move |tx| {
        if !scope_exists(tx, &scope)? {
            return Ok(None);
        }
        let creator = viewer.clone().unwrap_or_default();
        match patch {
            Some(Patch {
                display_name,
                color,
                tab_order,
            }) => {
                // The writer's own row, else a creator-less one, is what the writer was seeing.
                let mut select = tx.prepare(
                    "select \"created_by_user_id\", \"display_name\", \"color\", \"tab_order\" from \"tag_folder_settings\" where (\"tag_folder_settings\".\"scope\" = ?1 and \"tag_folder_settings\".\"tag\" = ?2 and \"tag_folder_settings\".\"created_by_user_id\" in (?3, ''))",
                )?;
                let candidates: Vec<(String, Value, Value, Value)> = select
                    .query_map(params![scope, tag, creator], |r| {
                        Ok((r.get(0)?, json_value(r.get_ref(1)?), json_value(r.get_ref(2)?), json_value(r.get_ref(3)?)))
                    })?
                    .collect::<rusqlite::Result<_>>()?;
                let existing = candidates
                    .iter()
                    .find(|c| c.0 == creator)
                    .or_else(|| candidates.first());
                let keep = |patch: Option<Value>, stored: Option<&Value>| {
                    patch.unwrap_or_else(|| stored.cloned().unwrap_or(Value::Null))
                };
                let display_name = keep(display_name, existing.map(|c| &c.1));
                let color = keep(color, existing.map(|c| &c.2));
                let tab_order = keep(tab_order, existing.map(|c| &c.3));
                tx.execute(
                    "delete from \"tag_folder_settings\" where (\"tag_folder_settings\".\"scope\" = ?1 and \"tag_folder_settings\".\"tag\" = ?2 and \"tag_folder_settings\".\"created_by_user_id\" in (?3, ''))",
                    params![scope, tag, creator],
                )?;
                tx.execute(
                    "insert into \"tag_folder_settings\" (\"scope\", \"tag\", \"created_by_user_id\", \"display_name\", \"color\", \"tab_order\", \"updated_at\") values (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        scope,
                        tag,
                        creator,
                        display_name.as_str(),
                        color.as_str(),
                        tab_order.as_i64(),
                        now
                    ],
                )?;
            }
            None => {
                match &viewer {
                    None => tx.execute(
                        "delete from \"tag_folder_settings\" where (\"tag_folder_settings\".\"scope\" = ?1 and \"tag_folder_settings\".\"tag\" = ?2)",
                        params![scope, tag],
                    )?,
                    Some(user) => tx.execute(
                        "delete from \"tag_folder_settings\" where (\"tag_folder_settings\".\"scope\" = ?1 and \"tag_folder_settings\".\"tag\" = ?2 and \"tag_folder_settings\".\"created_by_user_id\" in (?3, ''))",
                        params![scope, tag, user],
                    )?,
                };
            }
        }
        scope_settings(tx, &scope, viewer.as_deref()).map(Some)
    })
    .await
}

async fn answer_write(ctx: Ctx, call: Call, caller: Caller, upsert: bool) -> Answer {
    let Some(bridge) = ctx.bridge.clone() else {
        return Answer::Original;
    };
    let Some(input) = super::input::object(&call) else {
        return Answer::Original;
    };
    let (Some(scope), Some(tag)) = (
        input.get("scope").and_then(scope_input),
        input.get("tag").and_then(tag_input),
    ) else {
        return Answer::Original;
    };
    let Some(change) = patch(&input, upsert) else {
        return Answer::Original;
    };
    let Some(Some(settings)) = write(&ctx, &caller, scope.clone(), tag, change).await else {
        return Answer::Original;
    };
    publish(&bridge, &caller, &scope, None).await;
    Answer::Value(Output::json(json!({ "tagSettings": settings })))
}

/// The upsert's fields as zod reads them, or `Some(None)` for a delete.
fn patch(input: &Map<String, Value>, upsert: bool) -> Option<Option<Patch>> {
    if !upsert {
        return Some(None);
    }
    Some(Some(Patch {
        display_name: text_field(input, "displayName", 1, 200)?,
        color: text_field(input, "color", 0, 50)?,
        tab_order: tab_order_field(input)?,
    }))
}

/// `tag-folders:changed`, and `project:changed` for `project`.
async fn publish(
    bridge: &crate::bridge::Bridge,
    caller: &Caller,
    scope: &str,
    project: Option<&str>,
) {
    let mut messages = vec![Message::TagFolders {
        scope: scope.to_owned(),
        user_id: caller.user_id.clone(),
    }];
    messages.extend(project.map(|id| Message::Project {
        project_id: id.to_owned(),
        change: crate::bridge::Change::Updated,
    }));
    if let Err(error) = bridge.publish(&messages).await {
        eprintln!(
            "[front-door] tag folders of {scope} were not reported to the original: {error:#}"
        );
    }
}

/// `normalizeWorkspaceTag`: trimmed, lower case, 1 to 64 long. `Err` for a tag outside ASCII,
/// whose JavaScript lower case and length are not reproduced here.
fn legacy_tag(tag: &str) -> Result<Option<String>, ()> {
    if !tag.is_ascii() {
        return Err(());
    }
    let tag = js::trim(tag).to_ascii_lowercase();
    Ok((!tag.is_empty() && tag.len() <= 64).then_some(tag))
}

/// `project.setTagSetting` and `project.deleteTagSetting`, the deprecated forms of
/// `tagFolders.upsert` and `delete` on a project's scope, which also send `project:changed`.
async fn answer_legacy(ctx: Ctx, call: Call, caller: Caller, upsert: bool) -> Answer {
    let Some(bridge) = ctx.bridge.clone() else {
        return Answer::Original;
    };
    let Some(input) = super::input::object(&call) else {
        return Answer::Original;
    };
    let (Some(project), Some(raw_tag)) = (
        input
            .get("projectId")
            .and_then(Value::as_str)
            .filter(|id| super::config::is_uuid(id)),
        input
            .get("tag")
            .and_then(Value::as_str)
            .filter(|tag| !tag.is_empty()),
    ) else {
        return Answer::Original;
    };
    let (Ok(tag), Some(change)) = (legacy_tag(raw_tag), patch(&input, upsert)) else {
        return Answer::Original;
    };
    let project = project.to_owned();
    let not_found = || Answer::not_found("Project is not set up on this host", &call.path);
    let Some(tag) = tag else {
        // The project is looked up first, as the original does.
        let id = project.clone();
        return match read_db(&ctx, move |conn| {
            super::project_settings::live_row(conn, &id)
        })
        .await
        {
            None => Answer::Original,
            Some(None) => not_found(),
            Some(Some(_)) => {
                let (shape, meta) = procedure_error("BAD_REQUEST", "Invalid tag", &call.path);
                Answer::Error(shape, meta)
            }
        };
    };
    match write(&ctx, &caller, project.clone(), tag, change).await {
        None => Answer::Original,
        Some(None) => not_found(),
        Some(Some(settings)) => {
            publish(&bridge, &caller, &project, Some(&project)).await;
            Answer::Value(Output::json(json!({ "tagSettings": settings })))
        }
    }
}

pub async fn set_tag_setting(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    answer_legacy(ctx, call, caller, true).await
}

pub async fn delete_tag_setting(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    answer_legacy(ctx, call, caller, false).await
}

pub async fn upsert(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    answer_write(ctx, call, caller, true).await
}

pub async fn delete(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    answer_write(ctx, call, caller, false).await
}

#[cfg(test)]
mod write_tests {
    use super::*;
    use crate::procedures::project_create::tests::{call, host, sent, value};

    fn code(answer: &Answer) -> Option<&str> {
        match answer {
            Answer::Error(shape, _) => shape["data"]["code"].as_str(),
            _ => None,
        }
    }

    #[tokio::test]
    async fn a_projects_tag_setting_is_written_and_refused_as_the_original_does()
    -> anyhow::Result<()> {
        let (db_dir, ctx, seen) = host().await?;
        let conn = rusqlite::Connection::open(ctx.db_path.clone().unwrap_or_default())?;
        let live = "11111111-1111-4111-8111-111111111111";
        let gone = "22222222-2222-4222-8222-222222222222";
        conn.execute_batch(&format!(
            "create table tag_folder_settings (scope text not null, tag text not null,
                created_by_user_id text not null default '', display_name text, color text,
                tab_order integer, updated_at integer not null,
                primary key (scope, tag, created_by_user_id));
             insert into projects (id, repo_path, created_at) values ('{live}', '/r', 1);
             insert into projects (id, repo_path, created_at, deleted_at) values ('{gone}', '/g', 1, 2);"
        ))?;
        let me = Caller::default();
        let set = |input: Value| {
            set_tag_setting(
                ctx.clone(),
                call("project.setTagSetting", input),
                me.clone(),
            )
        };
        let upserted =
            value(set(json!({ "projectId": live, "tag": " Bugs ", "color": "#f00" })).await);
        assert_eq!(
            upserted,
            Some(json!({ "tagSettings": [
                { "tag": "bugs", "displayName": null, "color": "#f00", "tabOrder": null },
            ] }))
        );
        let deleted = delete_tag_setting(
            ctx.clone(),
            call(
                "project.deleteTagSetting",
                json!({ "projectId": live, "tag": "bugs" }),
            ),
            me.clone(),
        )
        .await;
        assert_eq!(value(deleted), Some(json!({ "tagSettings": [] })));
        let both = json!([
            { "kind": "tagFolders", "scope": live, "userId": null },
            { "kind": "project", "projectId": live, "change": "updated" },
        ]);
        assert_eq!(sent(&seen), [both.clone(), both]);
        // The project is looked up before the tag; a deleted one is not set up here.
        assert_eq!(
            code(&set(json!({ "projectId": live, "tag": "  " })).await),
            Some("BAD_REQUEST")
        );
        for input in [
            json!({ "projectId": gone, "tag": "bugs" }),
            json!({ "projectId": gone, "tag": "  " }),
        ] {
            assert_eq!(code(&set(input).await), Some("NOT_FOUND"));
        }
        assert_eq!(sent(&seen).len(), 2);
        drop(db_dir);
        Ok(())
    }

    #[tokio::test]
    async fn a_folder_is_upserted_and_deleted_as_the_writer_sees_it() -> anyhow::Result<()> {
        let (db_dir, ctx, seen) = host().await?;
        let conn = rusqlite::Connection::open(ctx.db_path.clone().unwrap_or_default())?;
        conn.execute_batch(
            "create table tag_folder_settings (scope text not null, tag text not null,
                created_by_user_id text not null default '', display_name text, color text,
                tab_order integer, updated_at integer not null,
                primary key (scope, tag, created_by_user_id));
             insert into tag_folder_settings values
                ('sessions', 'a', '', 'Old', '#111', 3, 1),
                ('sessions', 'b', 'u2', 'Theirs', null, null, 1);",
        )?;
        let me = Caller {
            user_id: Some("u1".into()),
            ..Caller::default()
        };
        let upserted = value(
            upsert(
                ctx.clone(),
                call(
                    "tagFolders.upsert",
                    json!({ "scope": "sessions", "tag": " A ", "displayName": "Mine" }),
                ),
                me.clone(),
            )
            .await,
        );
        // The creator-less row is claimed: its colour and order are kept, the name is new.
        assert_eq!(
            upserted,
            Some(json!({ "tagSettings": [
                { "tag": "a", "displayName": "Mine", "color": "#111", "tabOrder": 3 },
            ] }))
        );
        let rows: Vec<(String, String)> = conn
            .prepare("select tag, created_by_user_id from tag_folder_settings order by tag")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        assert_eq!(rows, [("a".into(), "u1".into()), ("b".into(), "u2".into())]);
        let deleted = value(
            delete(
                ctx.clone(),
                call(
                    "tagFolders.delete",
                    json!({ "scope": "sessions", "tag": "a" }),
                ),
                me,
            )
            .await,
        );
        assert_eq!(deleted, Some(json!({ "tagSettings": [] })));
        let unsafe_order =
            json!({ "scope": "sessions", "tag": "a", "tabOrder": 9_007_199_254_740_993_i64 });
        assert!(matches!(
            upsert(
                ctx.clone(),
                call("tagFolders.upsert", unsafe_order),
                Caller::default()
            )
            .await,
            Answer::Original
        ));
        assert_eq!(
            sent(&seen),
            [
                json!([{ "kind": "tagFolders", "scope": "sessions", "userId": "u1" }]),
                json!([{ "kind": "tagFolders", "scope": "sessions", "userId": "u1" }]),
            ]
        );
        // A project that is not here, a tag outside ASCII, a name too long: the original's.
        for input in [
            json!({ "scope": "11111111-1111-4111-8111-111111111111", "tag": "a" }),
            json!({ "scope": "sessions", "tag": "é" }),
            json!({ "scope": "sessions", "tag": "a", "displayName": "" }),
            json!({ "scope": "elsewhere", "tag": "a" }),
        ] {
            assert!(matches!(
                upsert(
                    ctx.clone(),
                    call("tagFolders.upsert", input),
                    Caller::default()
                )
                .await,
                Answer::Original
            ));
        }
        drop(db_dir);
        Ok(())
    }
}
