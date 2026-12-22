//! `config` (trpc/router/config/config.ts): the project's config files as they are on disk
//! (`getConfigContent`, `getConfigFiles`), what they configure (`shouldShowSetupCard`,
//! `getWorkspaceRunDefinition`, through runtime/setup/config.ts), and writing them
//! (`updateConfig`, `writeConfigFile`). Parsing is in `project_config`.
//!
//! The original's messages for a config it refuses (zod's, `JSON.parse`'s) and for a failed
//! write come from the original: such a call goes back to it before anything is written.

use std::path::Path;

use serde_json::{Map, Value, json};

use super::{Answer, Ctx, read_db};
use crate::js;
use crate::node_path;
use crate::project_config::{self as pc, Environment};
use crate::trpc::{Call, Output, procedure_error};

/// `PROJECT_CONFIG_DIR` (shared/project-config/constants.ts).
const CONFIG_DIR: &str = ".organon";

/// zod 4.6's `z.string().uuid()`: versions 1 to 8 with the RFC variant, or the nil and max
/// UUIDs.
pub(super) fn is_uuid(id: &str) -> bool {
    if id == "00000000-0000-0000-0000-000000000000" || id == "ffffffff-ffff-ffff-ffff-ffffffffffff"
    {
        return true;
    }
    let parts: Vec<&str> = id.split('-').collect();
    let hex = |p: &str| p.bytes().all(|b| b.is_ascii_hexdigit());
    parts.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&parts)
            .all(|(n, p)| p.len() == *n && hex(p))
        && matches!(parts[2].as_bytes()[0], b'1'..=b'8')
        && matches!(
            parts[3].as_bytes()[0],
            b'8' | b'9' | b'a' | b'b' | b'A' | b'B'
        )
}

/// The repository of a live project (`requireProject`), or `None`: the original's error to give,
/// for input zod refuses, a missing project, or one without a repository path.
async fn project_repo(ctx: &Ctx, call: &Call) -> Option<String> {
    let input = super::input::object(call)?;
    let id = input
        .get("projectId")?
        .as_str()
        .filter(|id| is_uuid(id))?
        .to_owned();
    project_repo_of(ctx, id).await
}

async fn project_repo_of(ctx: &Ctx, id: String) -> Option<String> {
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
    .filter(|repo| !repo.is_empty())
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

// ── What the config holds ────────────────────────────────────────────

/// `existsSync`: anything there, symlinks followed.
fn exists(path: &str) -> bool {
    std::fs::metadata(path).is_ok()
}

/// `readJson` (runtime/setup/config.ts): `Ok(None)` for no file. A file that cannot be read or
/// that serde cannot parse is `Err`: `JSON.parse` takes some text serde refuses, so the call is
/// the original's.
fn read_json(path: &str) -> Result<Option<Value>, ()> {
    if !exists(path) {
        return Ok(None);
    }
    let bytes = std::fs::read(path).map_err(|_| ())?;
    serde_json::from_str(&String::from_utf8_lossy(&bytes))
        .map(Some)
        .map_err(|_| ())
}

/// `SetupConfig`: v1's `config.json`.
#[derive(Debug, Clone, Default)]
struct SetupConfig {
    setup: Option<Vec<String>>,
    teardown: Option<Vec<String>>,
    run: Option<Vec<String>>,
    start: Option<Vec<String>>,
    cwd: Option<String>,
}

const SCRIPT_KEYS: [&str; 4] = ["setup", "teardown", "run", "start"];

impl SetupConfig {
    fn get(&self, key: &str) -> Option<&Vec<String>> {
        match key {
            "setup" => self.setup.as_ref(),
            "teardown" => self.teardown.as_ref(),
            "run" => self.run.as_ref(),
            _ => self.start.as_ref(),
        }
    }

    fn set(&mut self, key: &str, value: Option<Vec<String>>) {
        match key {
            "setup" => self.setup = value,
            "teardown" => self.teardown = value,
            "run" => self.run = value,
            _ => self.start = value,
        }
    }

    fn json(&self) -> Value {
        let mut out = Map::new();
        for key in SCRIPT_KEYS {
            if let Some(list) = self.get(key) {
                out.insert(key.into(), json!(list));
            }
        }
        if let Some(cwd) = &self.cwd {
            out.insert("cwd".into(), json!(cwd));
        }
        Value::Object(out)
    }
}

fn string_list(v: &Value) -> Option<Vec<String>> {
    v.as_array()?
        .iter()
        .map(|i| i.as_str().map(str::to_owned))
        .collect()
}

/// `validateSetupConfig`: `None` for a file the original treats as absent.
fn setup_config(v: &Value) -> Option<SetupConfig> {
    let obj = v.as_object()?;
    let mut out = SetupConfig::default();
    if let Some(cwd) = obj.get("cwd") {
        let cwd = js::trim(cwd.as_str()?);
        if cwd.is_empty() {
            return None;
        }
        out.cwd = Some(cwd.to_owned());
    }
    for key in SCRIPT_KEYS {
        if let Some(value) = obj.get(key) {
            out.set(key, Some(string_list(value)?));
        }
    }
    Some(out)
}

enum Local {
    Replace(Vec<String>),
    Around {
        before: Option<Vec<String>>,
        after: Option<Vec<String>>,
    },
}

/// `readLocalConfigAt` on a parsed `config.local.json`.
fn local_config(v: &Value) -> Option<Vec<(&'static str, Local)>> {
    let obj = v.as_object()?;
    let mut out = Vec::new();
    for key in SCRIPT_KEYS {
        let Some(value) = obj.get(key) else { continue };
        if let Some(list) = string_list(value) {
            out.push((key, Local::Replace(list)));
            continue;
        }
        let merge = value.as_object()?;
        let side = |name: &str| -> Option<Option<Vec<String>>> {
            match merge.get(name) {
                None => Some(None),
                Some(v) => string_list(v).map(Some),
            }
        };
        out.push((
            key,
            Local::Around {
                before: side("before")?,
                after: side("after")?,
            },
        ));
    }
    Some(out)
}

/// `loadSetupConfig`: the repository's `config.json`, the workspace's (when `worktree` is in
/// scope), then the user override in the app folder, then the local overlay. `Err` hands the
/// call back.
fn load_setup_config(
    repo: &str,
    worktree: Option<&str>,
    project_id: &str,
    app_home: &str,
) -> Result<Option<SetupConfig>, ()> {
    let at = |path: &str| -> Result<Option<SetupConfig>, ()> {
        Ok(read_json(path)?.as_ref().and_then(setup_config))
    };
    let project = merge(
        at(&config_path(repo, "config.json"))?,
        match worktree {
            Some(worktree) => at(&config_path(worktree, "config.json"))?,
            None => None,
        },
    );
    let mut overrides = vec![node_path::join(&[
        app_home,
        "projects",
        repo,
        "config.json",
    ])];
    if !project_id.contains(['/', '\\']) {
        overrides.push(node_path::join(&[
            app_home,
            "projects",
            project_id,
            "config.json",
        ]));
    }
    let mut user = None;
    for path in overrides {
        user = at(&path)?;
        if user.is_some() {
            break;
        }
    }
    let Some(base) = merge(project, user) else {
        return Ok(None);
    };
    let local_at = |root: &str| -> Result<_, ()> {
        Ok(read_json(&config_path(root, "config.local.json"))?
            .as_ref()
            .and_then(local_config))
    };
    let local = match worktree {
        Some(worktree) => local_at(worktree)?,
        None => None,
    };
    let local = match local {
        Some(local) => Some(local),
        None => local_at(repo)?,
    };
    let Some(local) = local else {
        return Ok(Some(base));
    };
    // `applyLocalOverlay`.
    let mut out = base.clone();
    for (key, overlay) in local {
        let next = match overlay {
            Local::Replace(list) => list,
            Local::Around { before, after } => {
                let mut list = before.unwrap_or_default();
                list.extend(base.get(key).cloned().unwrap_or_default());
                list.extend(after.unwrap_or_default());
                list
            }
        };
        out.set(key, Some(next));
    }
    Ok(Some(out))
}

/// `mergeBaseConfigs`: a key the later one sets wins.
fn merge(base: Option<SetupConfig>, over: Option<SetupConfig>) -> Option<SetupConfig> {
    Some(match (base, over) {
        (None, None) => return None,
        (Some(b), None) => b,
        (None, Some(o)) => o,
        (Some(b), Some(o)) => SetupConfig {
            setup: o.setup.or(b.setup),
            teardown: o.teardown.or(b.teardown),
            run: o.run.or(b.run),
            start: o.start.or(b.start),
            cwd: o.cwd.or(b.cwd),
        },
    })
}

fn non_blank(list: Option<&Vec<String>>) -> bool {
    list.is_some_and(|l| l.iter().any(|s| !js::trim(s).is_empty()))
}

/// `hasConfiguredScripts`.
fn has_configured_scripts(config: Option<&SetupConfig>) -> bool {
    config.is_some_and(|c| SCRIPT_KEYS.iter().any(|k| non_blank(c.get(k))))
}

/// `shellSingleQuote`.
fn single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// `loadProjectConfig`; the workspace's files win over the main checkout's when `worktree` is in
/// scope. `Ok(None)`: nothing configured. `Err`: the original's call (a config it may read
/// differently, or refuse with its own messages).
fn load_project_config(
    repo: &str,
    worktree: Option<&str>,
    project_id: &str,
    app_home: &str,
    env: Environment,
) -> Result<Option<pc::Resolved>, ()> {
    let roots: Vec<&str> = worktree.into_iter().chain([repo]).collect();
    let toml_path = roots
        .iter()
        .map(|root| config_path(root, "config.toml"))
        .find(|path| exists(path));
    if let Some(toml_path) = toml_path {
        let read = |path: &str| -> Result<pc::ProjectConfig, ()> {
            let bytes = std::fs::read(path).map_err(|_| ())?;
            pc::parse_project_config(&String::from_utf8_lossy(&bytes)).ok_or(())
        };
        let base = read(&toml_path)?;
        let local_path = config_path(repo, "config.local.toml");
        let local = if env == Environment::Local && exists(&local_path) {
            Some(read(&local_path)?)
        } else {
            None
        };
        return Ok(Some(pc::resolve(&base, local.as_ref(), env)));
    }
    let mut v1 = load_setup_config(repo, worktree, project_id, app_home)?.unwrap_or_default();
    // `withScriptFallbacks`: a key with no commands runs `<config dir>/<key>.sh`, worktree first.
    let original = v1.clone();
    for key in SCRIPT_KEYS {
        if non_blank(original.get(key)) {
            continue;
        }
        let script = roots
            .iter()
            .map(|root| node_path::join(&[root, CONFIG_DIR, &format!("{key}.sh")]))
            .find(|script| exists(script));
        if let Some(script) = script {
            v1.set(key, Some(vec![format!("bash {}", single_quote(&script))]));
        }
    }
    if !has_configured_scripts(Some(&v1)) {
        return Ok(None);
    }
    Ok(Some(pc::resolve(&pc::from_v1_json(&v1.json()), None, env)))
}

/// `resolveTeardownCommand` (runtime/teardown/teardown.ts): the command and cwd of the
/// workspace's `[archive]` phase, `Ok(None)` when it has none. `Err`: a config the original may
/// read differently, or calls invalid (and skips); the caller hands the whole call back.
pub(super) fn teardown_command(
    repo: &str,
    worktree: &str,
    project_id: &str,
    app_home: &str,
) -> Result<Option<(String, Option<String>)>, ()> {
    // An empty path is no worktree, as the original's `args.worktreePath ?` reads it.
    let worktree = Some(worktree).filter(|w| !w.is_empty());
    let resolved = load_project_config(repo, worktree, project_id, app_home, Environment::Local)?;
    let Some(resolved) = resolved else {
        return Ok(None);
    };
    Ok(chain_phases(&[resolved.archive], worktree.unwrap_or(repo))?
        .map(|(command, cwd)| (format!("exec bash -c {}", single_quote(&command)), cwd)))
}

/// `resolveInitialCommand` (workspace-creation/shared/setup-terminal.ts): `[install]` then
/// `[setup]` for the setup terminal of a new workspace, and its cwd; `Ok(None)` when neither has
/// a command. `Err`: a config the original may read differently, or calls invalid (it then runs a
/// command printing zod's messages); the caller hands the whole call back.
#[allow(dead_code)] // workspace create (6-4e-4b) is its first caller.
pub(super) fn initial_command(
    repo: &str,
    worktree: Option<&str>,
    project_id: &str,
    app_home: &str,
) -> Result<Chained, ()> {
    // An empty path is no worktree, as the original's `args.worktreePath ?` reads it.
    let worktree = worktree.filter(|w| !w.is_empty());
    let resolved = load_project_config(repo, worktree, project_id, app_home, Environment::Local)?;
    let Some(resolved) = resolved else {
        return Ok(None);
    };
    chain_phases(
        &[resolved.install, resolved.setup],
        worktree.unwrap_or(repo),
    )
}

/// A command and its cwd, or nothing to run.
type Chained = Option<(String, Option<String>)>;

/// `chainPhases` (runtime/setup/config.ts): the phases' commands joined with ` && `, and their
/// cwd when they share one; else each command runs in its own `cd <root>/<cwd>`. `Err` for a
/// relative root, which the original resolves against its own working folder.
fn chain_phases(phases: &[pc::Phase], root: &str) -> Result<Chained, ()> {
    let active: Vec<&pc::Phase> = phases.iter().filter(|p| !p.commands.is_empty()).collect();
    let Some(first) = active.first() else {
        return Ok(None);
    };
    if active.iter().all(|p| p.cwd == first.cwd) {
        let command = active.iter().flat_map(|p| &p.commands).cloned();
        let command = command.collect::<Vec<_>>().join(" && ");
        return Ok(Some((
            command,
            first.cwd.clone().filter(|cwd| !cwd.is_empty()),
        )));
    }
    let mut commands = Vec::new();
    for phase in active {
        let dir = node_path::resolve(&[root, phase.cwd.as_deref().unwrap_or(".")]).ok_or(())?;
        let dir = single_quote(&dir);
        commands.extend(phase.commands.iter().map(|c| format!("(cd {dir} && {c})")));
    }
    Ok(Some((commands.join(" && "), None)))
}

fn answer(v: Value) -> Answer {
    Answer::Value(Output::json(v))
}

pub async fn should_show_setup_card(ctx: Ctx, call: Call) -> Answer {
    let (Some(repo), Some(app_home)) = (project_repo(&ctx, &call).await, ctx.app_home()) else {
        return Answer::Original;
    };
    let id = project_id(&call);
    let shown = tokio::task::spawn_blocking(move || -> Result<bool, ()> {
        if exists(&config_path(&repo, "config.toml")) {
            return Ok(false);
        }
        Ok(!has_configured_scripts(
            load_setup_config(&repo, None, &id, &app_home)?.as_ref(),
        ))
    })
    .await;
    match shown {
        Ok(Ok(shown)) => answer(json!(shown)),
        _ => Answer::Original,
    }
}

fn project_id(call: &Call) -> String {
    super::input::object(call)
        .and_then(|i| {
            i.get("projectId")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

pub async fn get_workspace_run_definition(ctx: Ctx, call: Call) -> Answer {
    let (Some(repo), Some(app_home)) = (project_repo(&ctx, &call).await, ctx.app_home()) else {
        return Answer::Original;
    };
    let id = project_id(&call);
    let env = Environment::Local;
    let found = tokio::task::spawn_blocking(move || {
        let resolved = load_project_config(&repo, None, &id, &app_home, env)?;
        let Some(terminal) = resolved.as_ref().and_then(pc::default_terminal) else {
            return Ok(Value::Null);
        };
        let mut out = json!({
            "source": "project-config",
            "projectId": id,
            "commands": terminal.commands,
        });
        if let Some(cwd) = terminal.cwd.as_ref().filter(|c| !c.is_empty()) {
            out["cwd"] = json!(cwd);
        }
        Ok::<Value, ()>(out)
    })
    .await;
    match found {
        Ok(Ok(v)) => answer(v),
        _ => Answer::Original,
    }
}

// ── Writing ──────────────────────────────────────────────────────────

pub async fn update_config(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = super::input::object(&call) else {
        return Answer::Original;
    };
    let mut scripts: Vec<(&str, Vec<String>)> = Vec::new();
    for key in ["setup", "teardown", "run"] {
        match input.get(key) {
            None => {}
            Some(v) => match string_list(v) {
                Some(list) => scripts.push((key, list)),
                None => return Answer::Original,
            },
        }
    }
    let Some(repo) = project_repo(&ctx, &call).await else {
        return Answer::Original;
    };
    let written = tokio::task::spawn_blocking(move || -> Result<(), ()> {
        let path = config_path(&repo, "config.json");
        std::fs::create_dir_all(node_path::dirname(&path)).map_err(|_| ())?;
        let mut merged = Map::new();
        if exists(&path) {
            // The original reads a file it cannot parse as `{}` and overwrites it. serde refuses
            // some text `JSON.parse` takes, so that file is the original's to judge.
            let bytes = std::fs::read(&path).map_err(|_| ())?;
            let parsed: Value =
                serde_json::from_str(&String::from_utf8_lossy(&bytes)).map_err(|_| ())?;
            if let Value::Object(map) = parsed {
                merged = js::property_order(map);
            }
        }
        for (key, list) in scripts {
            merged.insert(key.into(), json!(list));
        }
        std::fs::write(&path, js::stringify_pretty(&Value::Object(merged))).map_err(|_| ())
    })
    .await;
    match written {
        Ok(Ok(())) => answer(json!({ "success": true })),
        _ => Answer::Original,
    }
}

/// `excludeLocalConfig`: best effort, as there.
fn exclude_local_config(repo: &str) {
    let git_dir = node_path::join(&[repo, ".git"]);
    if !exists(&git_dir) {
        return;
    }
    let exclude = node_path::join(&[&git_dir, "info", "exclude"]);
    let entry = format!("/{CONFIG_DIR}/config.local.toml");
    let current = if exists(&exclude) {
        match std::fs::read(&exclude) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(_) => return,
        }
    } else {
        String::new()
    };
    if current.split('\n').any(|line| line == entry) {
        return;
    }
    if std::fs::create_dir_all(node_path::dirname(&exclude)).is_err() {
        return;
    }
    let separator = if current.is_empty() || current.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let _ = std::fs::write(&exclude, format!("{current}{separator}{entry}\n"));
}

pub async fn write_config_file(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = super::input::object(&call) else {
        return Answer::Original;
    };
    let file = input.get("file").and_then(Value::as_str);
    let format = input.get("format").and_then(Value::as_str);
    let content = input.get("content").and_then(Value::as_str);
    let (Some(file @ ("shared" | "local")), Some(format @ ("toml" | "json")), Some(content)) =
        (file, format, content)
    else {
        return Answer::Original;
    };
    if content.chars().count() > 200_000 {
        return Answer::Original;
    }
    let Some(repo) = project_repo(&ctx, &call).await else {
        return Answer::Original;
    };
    let bad_request = |message: &str| {
        let (shape, meta) = procedure_error("BAD_REQUEST", message, &call.path);
        Answer::Error(shape, meta)
    };
    if file == "local" && format != "toml" {
        return bad_request("config.local.toml must be TOML");
    }
    if format == "toml" {
        // Up to 200,000 characters: parsed off the async threads.
        let text = content.to_owned();
        let valid = tokio::task::spawn_blocking(move || pc::parse_project_config(&text).is_some())
            .await
            .unwrap_or(false);
        if !valid {
            return Answer::Original;
        }
    } else {
        match serde_json::from_str::<Value>(content) {
            Err(_) => return Answer::Original,
            Ok(Value::Object(_)) => {}
            Ok(_) => return bad_request("Invalid config: config.json must be a JSON object"),
        }
    }
    let path = match (file, format) {
        ("local", _) => config_path(&repo, "config.local.toml"),
        (_, "toml") => config_path(&repo, "config.toml"),
        _ => config_path(&repo, "config.json"),
    };
    let (content, local, target) = (content.to_owned(), file == "local", path.clone());
    let written = tokio::task::spawn_blocking(move || -> Result<(), ()> {
        std::fs::create_dir_all(node_path::dirname(&target)).map_err(|_| ())?;
        std::fs::write(&target, content).map_err(|_| ())?;
        if local {
            exclude_local_config(&repo);
        }
        Ok(())
    })
    .await;
    match written {
        Ok(Ok(())) => answer(json!({ "path": path })),
        _ => Answer::Original,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_ids_follow_zods_uuid_rule() {
        for ok in [
            "55555555-5555-4555-8555-555555555555",
            "00000000-0000-0000-0000-000000000000",
            "ffffffff-ffff-ffff-ffff-ffffffffffff",
            "ABCDEF01-2345-1789-B123-456789ABCDEF",
        ] {
            assert!(is_uuid(ok), "{ok}");
        }
        for bad in [
            "55555555-5555-0555-8555-555555555555",
            "55555555-5555-4555-c555-555555555555",
            "FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF",
            "5555555-5555-4555-8555-555555555555",
            "not a uuid",
        ] {
            assert!(!is_uuid(bad), "{bad}");
        }
    }

    #[test]
    fn single_quotes_are_escaped_for_the_shell() {
        assert_eq!(single_quote("/a/it's.sh"), "'/a/it'\\''s.sh'");
    }
}
