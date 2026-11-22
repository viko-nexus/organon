//! `config.getConfigContent` and `config.getConfigFiles` (trpc/router/config/config.ts): the
//! project's config files as they are on disk. Parsing them (`shouldShowSetupCard`,
//! `getWorkspaceRunDefinition`) is not here yet.

use std::path::Path;

use serde_json::{Value, json};

use super::workspace::input_string;
use super::{Answer, Ctx, read_db};
use crate::trpc::{Call, Output};

/// `PROJECT_CONFIG_DIR` (shared/project-config/constants.ts).
const CONFIG_DIR: &str = ".organon";

/// The repository of a live project (`requireProject`), or `None`: the original's error to give.
async fn project_repo(ctx: &Ctx, call: &Call) -> Option<String> {
    let id = input_string(call, "projectId")?;
    read_db(ctx, move |conn| {
        conn.query_row(
            "select \"repo_path\" from \"projects\" where (\"projects\".\"id\" = ?1 and \"projects\".\"deleted_at\" is null) limit 1",
            [id],
            |r| r.get::<_, String>(0),
        )
        .map(Some)
        .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })
    })
    .await?
}

fn config_path(repo: &str, file: &str) -> String {
    crate::node_path::join(&[repo, CONFIG_DIR, file])
}

/// `existsSync` (follows symlinks) then `readFileSync(path, "utf-8")`.
enum Read {
    Absent,
    Text(String),
    Failed,
}

fn read(path: &str) -> Read {
    if std::fs::metadata(Path::new(path)).is_err() {
        return Read::Absent;
    }
    match std::fs::read(path) {
        Ok(bytes) => Read::Text(String::from_utf8_lossy(&bytes).into_owned()),
        Err(_) => Read::Failed,
    }
}

pub async fn get_config_content(ctx: Ctx, call: Call) -> Answer {
    let Some(repo) = project_repo(&ctx, &call).await else {
        return Answer::Original;
    };
    let answer = match read(&config_path(&repo, "config.json")) {
        Read::Text(content) => json!({ "content": content, "exists": true }),
        Read::Absent | Read::Failed => json!({ "content": null, "exists": false }),
    };
    Answer::Value(Output::json(answer))
}

pub async fn get_config_files(ctx: Ctx, call: Call) -> Answer {
    let Some(repo) = project_repo(&ctx, &call).await else {
        return Answer::Original;
    };
    let toml_path = config_path(&repo, "config.toml");
    let json_path = config_path(&repo, "config.json");
    let local_path = config_path(&repo, "config.local.toml");
    // `readIfExists` lets a read failure escape: that call is the original's.
    let text = |path: &str| match read(path) {
        Read::Absent => Ok(None),
        Read::Text(t) => Ok(Some(t)),
        Read::Failed => Err(()),
    };
    let Ok(toml) = text(&toml_path) else {
        return Answer::Original;
    };
    let json_content = match &toml {
        Some(_) => None,
        None => match text(&json_path) {
            Ok(content) => content,
            Err(()) => return Answer::Original,
        },
    };
    let Ok(local) = text(&local_path) else {
        return Answer::Original;
    };
    let shared = match (toml, json_content) {
        (Some(content), _) => json!({ "format": "toml", "path": toml_path, "content": content }),
        (None, Some(content)) => json!({ "format": "json", "path": json_path, "content": content }),
        (None, None) => Value::Null,
    };
    Answer::Value(Output::json(json!({
        "shared": shared,
        "local": { "path": local_path, "content": local },
        "tomlPath": toml_path,
    })))
}
