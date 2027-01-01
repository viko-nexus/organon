//! `organon scripts` (commands/scripts, lib/terminal-scripts.ts): the terminal scripts in the
//! settings row's `terminal_presets` JSON, which the desktop app imports and deletes by their
//! `cli*` markers.

use organon_host_client::CliError;
use rusqlite::types::Value as Sql;
use serde_json::{Map, Value, json};

use super::settings;
use crate::output::{Outcome, table};
use crate::parse::Invocation;
use crate::spec::{Arg, Cmd, Opt};
use crate::{Env, Failure};

const EXECUTION_MODES: [&str; 4] = ["split-pane", "new-tab", "new-tab-split-pane", "sequential"];
const MARKERS: [&str; 3] = [
    "cliImportPending",
    "cliTargetOrganizationId",
    "cliDeletePending",
];

pub fn specs() -> Vec<Cmd> {
    let id = || Arg::positional("id", "Script id from `scripts list`").required();
    let mode = || {
        Opt::string("execution-mode")
            .one_of(&EXECUTION_MODES)
            .desc("How multiple commands open")
    };
    vec![
        Cmd::command("add", "Add a reusable terminal script")
            .opt(Opt::string("name").required().desc("Display name"))
            .opt(
                Opt::string("command")
                    .required()
                    .variadic()
                    .desc("Shell command; repeat to launch multiple commands"),
            )
            .opt(Opt::string("description").desc("Optional description"))
            .opt(Opt::string("cwd").desc("Working directory relative to the workspace"))
            .opt(
                Opt::string("project")
                    .variadic()
                    .desc("Limit to a project UUID; repeat for multiple projects"),
            )
            .opt(mode())
            .opt(Opt::boolean("hidden").desc("Create without showing it in the Scripts bar"))
            .opt(Opt::boolean("workspace-run").desc("Use as the project's Run action"))
            .opt(
                Opt::boolean("upsert")
                    .desc("Replace the script with this name instead of adding a duplicate"),
            ),
        Cmd::command("delete", "Delete a terminal script").arg(id()),
        Cmd::command("edit", "Edit a terminal script in place")
            .arg(id())
            .opt(Opt::string("name").desc("New display name"))
            .opt(
                Opt::string("command")
                    .variadic()
                    .desc("Replace the commands; repeat to launch multiple commands"),
            )
            .opt(Opt::string("description").desc("New description (empty string clears it)"))
            .opt(Opt::string("cwd").desc("Working directory relative to the workspace"))
            .opt(
                Opt::string("project")
                    .variadic()
                    .desc("Replace the project list with these UUIDs; repeatable"),
            )
            .opt(Opt::boolean("all-projects").desc("Make the script available in every project"))
            .opt(mode())
            .opt(
                Opt::boolean("hidden")
                    .desc("Hide from the Scripts bar (--no-hidden shows it again)"),
            )
            .opt(
                Opt::boolean("workspace-run")
                    .desc("Use as the project's Run action (--no-workspace-run stops)"),
            ),
        Cmd::command("list", "List terminal scripts on this machine"),
    ]
}

/// `requireOrganizationId`: `ORGANON_ORGANIZATION_ID`, else the stored one.
fn organization(env: &Env) -> Result<String, CliError> {
    if let Some(org) = env.trimmed("ORGANON_ORGANIZATION_ID") {
        return Ok(org.to_owned());
    }
    let config = crate::context::read_config(&crate::context::config_path(&env.app_home()))?;
    config
        .get("organizationId")
        .and_then(Value::as_str)
        .filter(|o| !o.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            CliError::new(
                "No active organization",
                Some("Run: organon organization switch <id-or-slug>"),
            )
        })
}

fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, n)| g.len() == n && g.chars().all(|c| c.is_ascii_hexdigit()))
}

/// `assertProjectIds`.
fn check_projects(projects: Option<&[&str]>) -> Result<(), CliError> {
    match projects.into_iter().flatten().find(|p| !is_uuid(p)) {
        Some(bad) => Err(CliError::new(
            format!("Invalid project UUID: {bad}"),
            Some("Pass the project UUID shown by `organon projects list`."),
        )),
        None => Ok(()),
    }
}

/// `desktopSyncNote`.
fn sync_note(refreshed: bool) -> &'static str {
    if refreshed {
        settings::REFRESHED
    } else {
        "It will apply when the desktop app opens or refocuses with this organization active."
    }
}

fn normalize_name(name: &str) -> Result<String, CliError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(CliError::new(
            "Script name cannot be empty",
            Some("Pass --name <name>."),
        ));
    }
    Ok(trimmed.to_owned())
}

fn normalize_commands(commands: &[&str]) -> Result<Vec<String>, CliError> {
    let trimmed: Vec<String> = commands.iter().map(|c| c.trim().to_owned()).collect();
    if trimmed.is_empty() || trimmed.iter().any(String::is_empty) {
        return Err(CliError::new(
            "Script commands cannot be empty",
            Some("Pass one or more non-empty --command values."),
        ));
    }
    Ok(trimmed)
}

/// `normalizeProjectIds`: unique ids, `null` for none.
fn normalize_projects(projects: Option<&[&str]>) -> Value {
    let mut unique: Vec<&str> = Vec::new();
    for p in projects.into_iter().flatten() {
        if !unique.contains(p) {
            unique.push(p);
        }
    }
    if unique.is_empty() {
        Value::Null
    } else {
        json!(unique)
    }
}

/// `row.terminalPresets ?? []`: a column drizzle could not parse is refused, never overwritten.
fn scripts_of(row: Option<&Map<String, Value>>) -> Result<Vec<Value>, CliError> {
    let text = match row.and_then(|r| r.get("terminal_presets")) {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::String(text)) => text,
        Some(_) => return Err(unreadable()),
    };
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Null) => Ok(Vec::new()),
        Ok(Value::Array(scripts)) => Ok(scripts),
        _ => Err(unreadable()),
    }
}

fn unreadable() -> CliError {
    CliError::new(
        "The terminal scripts in the Organon local database are not a JSON array",
        Some(
            "Nothing was written. Fix or clear the settings row's terminal_presets column in local.db.",
        ),
    )
}

fn patch_of(scripts: &[Value]) -> Vec<(String, Sql)> {
    vec![(
        "terminal_presets".into(),
        Sql::Text(serde_json::to_string(scripts).unwrap_or_default()),
    )]
}

fn status(script: &Value) -> &'static str {
    if crate::output::truthy(script.get("cliDeletePending")) {
        "deleting"
    } else if crate::output::truthy(script.get("cliImportPending")) {
        "importing"
    } else {
        "ready"
    }
}

/// `toPublicTerminalScript`: the storage markers replaced by one status.
fn public(script: &Value) -> Value {
    let mut map = script.as_object().cloned().unwrap_or_default();
    for marker in MARKERS {
        map.shift_remove(marker);
    }
    map.insert("status".into(), json!(status(script)));
    Value::Object(map)
}

fn require<'a>(scripts: &'a [Value], id: &str) -> Result<(usize, &'a Value), CliError> {
    scripts
        .iter()
        .enumerate()
        .find(|(_, s)| s.get("id").and_then(Value::as_str) == Some(id))
        .ok_or_else(|| {
            CliError::new(
                format!("Terminal script {id} not found"),
                Some("Run `organon scripts list` to see script ids."),
            )
        })
}

/// `{ ...script, key: value }`, where `None` is `undefined` (left out of the JSON).
fn put(map: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    match value {
        Some(value) => {
            map.insert(key.into(), value);
        }
        None => {
            map.shift_remove(key);
        }
    }
}

/// `TerminalScriptPatch`: `None` leaves a field alone; `projects: Some(Null)` is every project.
#[derive(Default)]
struct Patch {
    name: Option<String>,
    description: Option<String>,
    cwd: Option<String>,
    commands: Option<Vec<String>>,
    projects: Option<Value>,
    pinned: Option<bool>,
    workspace_run: Option<bool>,
    mode: Option<String>,
}

fn present(v: Option<&Value>) -> Option<&Value> {
    v.filter(|v| !v.is_null())
}

/// `updateTerminalScript`: re-flagged for import so the app updates its copy in place.
fn update(env: &Env, organization: &str, id: &str, patch: Patch) -> Result<Value, CliError> {
    let name = patch.name.as_deref().map(normalize_name).transpose()?;
    let commands = patch
        .commands
        .as_ref()
        .map(|c| normalize_commands(&c.iter().map(String::as_str).collect::<Vec<_>>()))
        .transpose()?;
    settings::update_row(env, |row| {
        let mut scripts = scripts_of(row)?;
        let (index, script) = require(&scripts, id)?;
        if crate::output::truthy(script.get("cliDeletePending")) {
            return Err(CliError::new(
                format!("Terminal script {id} is scheduled for deletion"),
                Some("Add it again with `organon scripts add`."),
            ));
        }
        let mut next = script.as_object().cloned().unwrap_or_default();
        let old = script.clone();
        put(
            &mut next,
            "name",
            name.map(Value::from).or_else(|| old.get("name").cloned()),
        );
        let description = match &patch.description {
            None => old.get("description").cloned(),
            Some(d) => Some(d.trim()).filter(|d| !d.is_empty()).map(Value::from),
        };
        put(&mut next, "description", description);
        put(
            &mut next,
            "cwd",
            match &patch.cwd {
                None => old.get("cwd").cloned(),
                Some(cwd) => Some(json!(cwd.trim())),
            },
        );
        put(
            &mut next,
            "commands",
            commands
                .map(Value::from)
                .or_else(|| old.get("commands").cloned()),
        );
        let projects = match &patch.projects {
            None => present(old.get("projectIds"))
                .cloned()
                .unwrap_or(Value::Null),
            Some(Value::Null) => Value::Null,
            Some(list) => {
                let ids: Vec<&str> = list
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                normalize_projects(Some(&ids))
            }
        };
        put(&mut next, "projectIds", Some(projects));
        let pinned = patch
            .pinned
            .map(Value::from)
            .or_else(|| present(old.get("pinnedToBar")).cloned());
        put(
            &mut next,
            "pinnedToBar",
            Some(pinned.unwrap_or(json!(true))),
        );
        let run = patch
            .workspace_run
            .map(Value::from)
            .or_else(|| present(old.get("useAsWorkspaceRun")).cloned());
        put(
            &mut next,
            "useAsWorkspaceRun",
            run.filter(|r| crate::output::truthy(Some(r))),
        );
        let mode = patch
            .mode
            .clone()
            .map(Value::from)
            .or_else(|| present(old.get("executionMode")).cloned());
        put(
            &mut next,
            "executionMode",
            Some(mode.unwrap_or(json!("new-tab"))),
        );
        put(&mut next, "cliImportPending", Some(json!(true)));
        put(
            &mut next,
            "cliTargetOrganizationId",
            Some(json!(organization)),
        );
        let updated = Value::Object(next);
        scripts[index] = updated.clone();
        Ok((patch_of(&scripts), updated))
    })
}

fn random_uuid() -> Result<String, CliError> {
    use std::io::Read;
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(|e| CliError::new(e.to_string(), None))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

/// The scripts the user still sees: delete tombstones left out.
fn live(scripts: Vec<Value>) -> Vec<Value> {
    scripts
        .into_iter()
        .filter(|s| !crate::output::truthy(s.get("cliDeletePending")))
        .collect()
}

pub async fn add(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let organization = organization(env)?;
    let projects = invocation.strings("project");
    check_projects(projects.as_deref())?;
    let name = invocation.string("name").unwrap_or_default();
    let commands = invocation.strings("command").unwrap_or_default();
    let workspace_run = invocation.boolean("workspace-run");
    let mode = invocation
        .string("execution-mode")
        .unwrap_or("new-tab")
        .to_owned();
    let pinned = invocation.boolean("hidden") != Some(true);
    let existing = if invocation.boolean("upsert") == Some(true) {
        // `findTerminalScriptByName`: an ambiguous name is refused, not guessed.
        let target = normalize_name(name)?;
        let matches: Vec<Value> = live(scripts_of(settings::read_row(env)?.as_ref())?)
            .into_iter()
            .filter(|s| s.get("name").and_then(Value::as_str) == Some(target.as_str()))
            .collect();
        if matches.len() > 1 {
            let ids: Vec<String> = matches
                .iter()
                .map(|s| crate::output::js_text(s.get("id")))
                .collect();
            return Err(CliError::new(
                format!(
                    "{} scripts are named {target}: {}",
                    matches.len(),
                    ids.join(", ")
                ),
                Some("Delete the extras with `organon scripts delete <id>`, then retry."),
            )
            .into());
        }
        matches.into_iter().next()
    } else {
        None
    };
    let script = match &existing {
        Some(existing) => update(
            env,
            &organization,
            existing
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            Patch {
                name: Some(name.to_owned()),
                description: Some(
                    invocation
                        .string("description")
                        .unwrap_or_default()
                        .to_owned(),
                ),
                cwd: Some(invocation.string("cwd").unwrap_or_default().to_owned()),
                commands: Some(commands.iter().map(|c| (*c).to_owned()).collect()),
                projects: Some(projects.as_ref().map_or(Value::Null, |p| json!(p))),
                pinned: Some(pinned),
                workspace_run: Some(workspace_run.unwrap_or(false)),
                mode: Some(mode),
            },
        )?,
        None => {
            let mut script = Map::new();
            script.insert("id".into(), json!(random_uuid()?));
            script.insert("name".into(), json!(normalize_name(name)?));
            let commands = normalize_commands(&commands)?;
            let description = invocation
                .string("description")
                .map(str::trim)
                .filter(|d| !d.is_empty());
            put(&mut script, "description", description.map(Value::from));
            script.insert(
                "cwd".into(),
                json!(invocation.string("cwd").map(str::trim).unwrap_or_default()),
            );
            script.insert("commands".into(), json!(commands));
            script.insert("projectIds".into(), normalize_projects(projects.as_deref()));
            script.insert("pinnedToBar".into(), json!(pinned));
            put(
                &mut script,
                "useAsWorkspaceRun",
                workspace_run.filter(|r| *r).map(Value::from),
            );
            script.insert("executionMode".into(), json!(mode));
            script.insert("cliImportPending".into(), json!(true));
            script.insert("cliTargetOrganizationId".into(), json!(organization));
            let script = Value::Object(script);
            settings::update_row(env, |row| {
                let mut scripts = scripts_of(row)?;
                scripts.push(script.clone());
                Ok((patch_of(&scripts), script))
            })?
        }
    };
    let refreshed = settings::notify(env).await;
    let run_note = if workspace_run == Some(true) {
        " Run precedence is: matching project script, project lifecycle Run command, then global script; the first matching script wins."
    } else {
        ""
    };
    Ok(Outcome::Data {
        message: Some(format!(
            "{} terminal script {} ({}). {}{run_note}",
            if existing.is_some() {
                "Updated"
            } else {
                "Added"
            },
            crate::output::js_text(script.get("name")),
            crate::output::js_text(script.get("id")),
            sync_note(refreshed),
        )),
        data: Some(public(&script)),
    })
}

pub async fn edit(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let organization = organization(env)?;
    let id = invocation.arg("id").unwrap_or_default();
    let projects = invocation.strings("project").filter(|p| !p.is_empty());
    let all = invocation.boolean("all-projects") == Some(true);
    if projects.is_some() && all {
        return Err(CliError::new(
            "Cannot combine --project and --all-projects",
            Some("Pass one or the other"),
        )
        .into());
    }
    check_projects(invocation.strings("project").as_deref())?;
    let patch = Patch {
        name: invocation.string("name").map(str::to_owned),
        commands: invocation
            .strings("command")
            .map(|c| c.iter().map(|c| (*c).to_owned()).collect()),
        description: invocation.string("description").map(str::to_owned),
        cwd: invocation.string("cwd").map(str::to_owned),
        projects: if all {
            Some(Value::Null)
        } else {
            projects.map(|p| json!(p))
        },
        mode: invocation.string("execution-mode").map(str::to_owned),
        pinned: invocation.boolean("hidden").map(|h| !h),
        workspace_run: invocation.boolean("workspace-run"),
    };
    let empty = patch.name.is_none()
        && patch.commands.is_none()
        && patch.description.is_none()
        && patch.cwd.is_none()
        && patch.projects.is_none()
        && patch.mode.is_none()
        && patch.pinned.is_none()
        && patch.workspace_run.is_none();
    if empty {
        return Err(CliError::new(
            "No fields to update",
            Some("Pass --name, --command, --description, --cwd, --project, --all-projects, --execution-mode, --hidden, or --workspace-run"),
        )
        .into());
    }
    let script = update(env, &organization, id, patch)?;
    let refreshed = settings::notify(env).await;
    Ok(Outcome::Data {
        message: Some(format!(
            "Updated terminal script {} ({}). {}",
            crate::output::js_text(script.get("name")),
            crate::output::js_text(script.get("id")),
            sync_note(refreshed)
        )),
        data: Some(public(&script)),
    })
}

/// `deleteTerminalScript`: the row stays as a tombstone until the app has deleted its copy.
pub async fn delete(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let organization = organization(env)?;
    let id = invocation.arg("id").unwrap_or_default();
    let script = settings::update_row(env, |row| {
        let mut scripts = scripts_of(row)?;
        let (index, script) = require(&scripts, id)?;
        if crate::output::truthy(script.get("cliDeletePending")) {
            let script = script.clone();
            return Ok((patch_of(&scripts), script));
        }
        let mut tombstone = script.as_object().cloned().unwrap_or_default();
        tombstone.shift_remove("cliImportPending");
        tombstone.shift_remove("cliTargetOrganizationId");
        tombstone.insert("cliDeletePending".into(), json!(true));
        tombstone.insert("cliTargetOrganizationId".into(), json!(organization));
        let tombstone = Value::Object(tombstone);
        scripts[index] = tombstone.clone();
        Ok((patch_of(&scripts), tombstone))
    })?;
    let refreshed = settings::notify(env).await;
    Ok(Outcome::Data {
        message: Some(format!(
            "Deleted terminal script {} ({}). {}",
            crate::output::js_text(script.get("name")),
            crate::output::js_text(script.get("id")),
            sync_note(refreshed)
        )),
        data: Some(public(&script)),
    })
}

pub fn list(env: &Env) -> Result<Outcome, Failure> {
    let data = Value::Array(
        scripts_of(settings::read_row(env)?.as_ref())?
            .iter()
            .map(public)
            .collect(),
    );
    let rows: Vec<Value> = data
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            let commands: Vec<String> = s["commands"]
                .as_array()
                .into_iter()
                .flatten()
                .map(crate::output::js_string)
                .collect();
            let projects = match s.get("projectIds") {
                Some(Value::Array(ids)) => format!(
                    "{} project{}",
                    ids.len(),
                    if ids.len() == 1 { "" } else { "s" }
                ),
                _ => "all".into(),
            };
            json!({
                "id": s.get("id"), "name": s.get("name"), "commands": commands.join(" ; "),
                "projects": projects,
                "pinned": if s.get("pinnedToBar") == Some(&json!(false)) { "no" } else { "yes" },
                "status": s.get("status"),
            })
        })
        .collect();
    let text = table(
        &Value::Array(rows),
        &["id", "name", "commands", "projects", "pinned", "status"],
        &["ID", "NAME", "COMMANDS", "PROJECTS", "PINNED", "STATUS"],
        &[36, 24, 60, 10, 6, 9],
    );
    Ok(Outcome::Display { data, text })
}
