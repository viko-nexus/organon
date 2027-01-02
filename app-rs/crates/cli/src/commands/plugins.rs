//! `organon plugins` (commands/plugins/, lib/plugins/). Authoring (`create`, `validate`,
//! `publish`) is file and git work in a marketplace checkout. The machine commands (`enable`,
//! `disable`, `uninstall`, `sync`) ask the desktop's local API (D-136), so agent-setup stays the
//! one writer of the agents' configs.

use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::time::Duration;

use organon_host_client::CliError;
use organon_host_client::trpc;
use regex::Regex;
use serde_json::{Map, Value, json};

use super::panes::interpolate;
use super::projects::locale_compare;
use super::target;
use crate::output::{Outcome, js_number, js_string, stringify_pretty, table, truthy};
use crate::parse::Invocation;
use crate::spec::{Arg, Cmd, Opt};
use crate::{Env, Failure};

const MARKETPLACE_FILE: &str = ".agent-marketplace.json";
/// `COMPANY.MARKETING_URL` with no `NEXT_PUBLIC_MARKETING_URL` set.
const MARKETING_URL: &str = "https://github.com/viko-nexus/organon";
const ORGANON_HOSTED_PLUGINS: &[&str] = &["gmail", "google-calendar", "slack", "ynab"];
const PLUGIN_CATEGORIES: &[&str] = &[
    "Productivity",
    "Communication",
    "Developer tools",
    "Design",
    "Data & APIs",
];
/// `CONNECTOR_SLUGS`, from the registry the TS CLI reads.
static CONNECTORS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../../app/packages/shared/src/connectors/connectors.json"
    ))
    .unwrap_or(Value::Null)
});
static NAME_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^[a-z0-9](?:[a-z0-9.-]*[a-z0-9])?$").unwrap());
static SAFE_SEGMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^[a-zA-Z0-9][a-zA-Z0-9._+-]*$").unwrap());
static SKILL_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?mR)^name:\s*(.+)$").unwrap());
static SKILL_DESCRIPTION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?mR)^description:\s*(.+)$").unwrap());

fn plugin_ref() -> Arg {
    Arg::positional("plugin", "Plugin name, or name@marketplace to disambiguate").required()
}

pub fn specs() -> Vec<Cmd> {
    let marketplace = |action: &'static str| {
        Opt::string("marketplace").desc(match action {
            "remove" => "Which marketplace's install to remove, when several offer this name",
            _ => "Which marketplace's install to change, when several offer this name",
        })
    };
    vec![
        Cmd::command("create", "Scaffold a new plugin and add it to the marketplace")
            .arg(
                Arg::positional(
                    "name",
                    "Plugin name: lowercase letters, digits, dots and hyphens",
                )
                .required(),
            )
            .opt(
                Opt::string("kind")
                    .required()
                    .one_of(&["url", "none"])
                    .desc("Where tools come from: url (remote MCP server), none (skills only)"),
            )
            .opt(Opt::string("url").desc("MCP server URL, required when --kind url"))
            .opt(Opt::boolean("skills").desc("Scaffold a skills/ folder with a starter skill"))
            .opt(
                Opt::string("connector")
                    .desc("Slug of the connector this plugin needs a connection to"),
            )
            .opt(
                Opt::string("display-name")
                    .desc("Name shown in the UI (default: derived from name)"),
            )
            .opt(Opt::string("description").desc("One-line description"))
            .opt(Opt::string("category").desc("Category shown in the UI")),
        Cmd::command("disable", "Disable an installed plugin without dropping it")
            .arg(plugin_ref())
            .opt(marketplace("change")),
        Cmd::command("enable", "Enable an installed plugin")
            .arg(plugin_ref())
            .opt(marketplace("change")),
        Cmd::command(
            "publish",
            "Cut a version of a plugin: build, record it in the marketplace and the generated bundle, and name the tag to publish it at",
        )
        .arg(
            Arg::positional(
                "names",
                "Plugin names to publish (default: every plugin in the marketplace)",
            )
            .variadic(),
        )
        .opt(Opt::string("bump").desc("Bump the version before publishing: major, minor, or patch"))
        .opt(Opt::boolean("force").desc("Overwrite an already-published version")),
        Cmd::command(
            "sync",
            "Reconcile installed plugins with the skill directories agents read and the MCP entries Claude and Codex read, adding, refreshing, and reaping both",
        ),
        Cmd::command("uninstall", "Uninstall a plugin and drop its skills")
            .alias("remove")
            .arg(plugin_ref())
            .opt(marketplace("remove")),
        Cmd::command(
            "validate",
            "Validate a plugin or a whole marketplace: manifest, release tag, and whether the built server matches its source",
        )
        .arg(Arg::positional(
            "path",
            "A plugin directory or a marketplace checkout (default: search upward from here)",
        ))
        .opt(Opt::boolean("strict").desc("Also require every plugin's current version to be released")),
    ]
}

pub async fn run(
    path: &[&str],
    invocation: &Invocation<'_>,
    env: &Env,
) -> Result<Outcome, Failure> {
    match path {
        ["create"] => Ok(create(invocation)?),
        ["validate"] => Ok(validate(invocation)?),
        ["publish"] => Ok(publish(invocation)?),
        ["enable"] => set_enabled(invocation, env, true).await,
        ["disable"] => set_enabled(invocation, env, false).await,
        ["uninstall"] => uninstall(invocation, env).await,
        ["sync"] => sync(invocation, env).await,
        _ => {
            Err(CliError::new(format!("Unknown command: plugins {}", path.join(" ")), None).into())
        }
    }
}

// ---- The machine commands, through the desktop.

/// `resolvePluginRef`: `name@marketplace` or `--marketplace`, not two that differ.
fn plugin_name(invocation: &Invocation<'_>) -> Result<(String, Option<String>), CliError> {
    let reference = invocation.arg("plugin").unwrap_or_default();
    let parsed = match reference.rfind('@') {
        Some(at) if at > 0 => (&reference[..at], Some(&reference[at + 1..])),
        _ => (reference, None),
    };
    let option = invocation.string("marketplace");
    if let (Some(named), Some(option)) = (parsed.1, option)
        && !named.is_empty()
        && !option.is_empty()
        && named != option
    {
        return Err(CliError::new(
            format!(
                "\"{reference}\" names marketplace \"{named}\" but --marketplace says \"{option}\". Pass one or the other."
            ),
            None,
        ));
    }
    let marketplace = option.or(parsed.1).map(str::to_owned);
    Ok((parsed.0.to_owned(), marketplace))
}

/// One plugin change on the desktop. A desktop that is not running, or too old to serve the
/// procedure, is named; a plugin error gets the hint the TS CLI gave it (`withPluginHints`).
async fn desktop(
    invocation: &Invocation<'_>,
    env: &Env,
    command: &str,
    path: &str,
    input: Option<Value>,
) -> Result<Value, Failure> {
    let ctx = target::context(env, invocation).await?;
    // agent-setup's sync can take a while; the desktop queues it behind its own changes.
    let answer = ctx
        .api
        .mutation(path, input.as_ref(), Some(Duration::from_secs(120)))
        .await;
    answer
        .map(|data| data.unwrap_or(Value::Null))
        .map_err(|error| desktop_failure(command, error))
}

fn desktop_failure(command: &str, error: trpc::Error) -> Failure {
    match error {
        // Sent, so the desktop may still make the change: a retry now would queue it twice.
        trpc::Error::Timeout(_) => CliError::new(
            format!("The Organon desktop app is still working on `organon plugins {command}`"),
            Some("Wait, then check with `organon skills list` before you run it again"),
        )
        .into(),
        trpc::Error::Transport(_) => CliError::new(
            format!("`organon plugins {command}` needs the Organon desktop app running"),
            Some("Open Organon, then run it again"),
        )
        .into(),
        error if error.code() == Some("NOT_FOUND") => CliError::new(
            format!("This Organon app cannot run `organon plugins {command}` yet"),
            Some("Update Organon, then run it again"),
        )
        .into(),
        trpc::Error::Trpc { message, data, .. } if data.get("pluginError").is_some() => {
            let plugin = &data["pluginError"];
            let ambiguous = (plugin["code"] == "ambiguous").then(|| {
                format!(
                    "Name one with --marketplace <name>, or {}@<marketplace>.",
                    interpolate(plugin.get("plugin"))
                )
            });
            let hint = [
                plugin
                    .get("suggestion")
                    .filter(|s| truthy(Some(s)))
                    .map(js_string),
                ambiguous,
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
            CliError::new(message, (!hint.is_empty()).then_some(hint.as_str())).into()
        }
        error => error.into(),
    }
}

async fn set_enabled(
    invocation: &Invocation<'_>,
    env: &Env,
    enabled: bool,
) -> Result<Outcome, Failure> {
    let (name, marketplace) = plugin_name(invocation)?;
    let mut input = json!({ "name": name, "enabled": enabled });
    if let Some(marketplace) = marketplace {
        input["marketplace"] = json!(marketplace);
    }
    let command = if enabled { "enable" } else { "disable" };
    let updated = desktop(invocation, env, command, "plugins.setEnabled", Some(input)).await?;
    let message = format!(
        "{} {}.",
        interpolate(updated.get("name")),
        if enabled { "enabled" } else { "disabled" }
    );
    Ok(Outcome::Data {
        data: Some(json!({
            "name": updated.get("name"),
            "marketplace": updated.get("marketplace"),
            "enabled": updated.get("enabled"),
        })),
        message: Some(message),
    })
}

async fn uninstall(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let (name, marketplace) = plugin_name(invocation)?;
    let mut input = json!({ "name": name });
    if let Some(marketplace) = marketplace {
        input["marketplace"] = json!(marketplace);
    }
    let removed = desktop(
        invocation,
        env,
        "uninstall",
        "plugins.uninstall",
        Some(input),
    )
    .await?;
    let message = format!(
        "Removed {}@{} ({}).",
        interpolate(removed.get("name")),
        interpolate(removed.get("version")),
        interpolate(removed.get("marketplace"))
    );
    Ok(Outcome::Data {
        data: Some(
            json!({ "name": removed.get("name"), "marketplace": removed.get("marketplace") }),
        ),
        message: Some(message),
    })
}

async fn sync(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let result = desktop(invocation, env, "sync", "plugins.sync", None).await?;
    let entries: Vec<Value> = result["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| json!({ "directory": e.get("directory"), "plugin": e.get("plugin"), "path": e.get("path") }))
        .collect();
    let data = Value::Array(entries);
    let text = table(
        &data,
        &["directory", "plugin", "path"],
        &["SKILL", "PLUGIN", "PATH"],
        &[30, 16, 54],
    );
    Ok(Outcome::Display { data, text })
}

// ---- The marketplace (lib/plugins/marketplace.ts).

struct Marketplace {
    root: PathBuf,
    file: PathBuf,
    value: Value,
}

struct Plugin {
    dir: PathBuf,
    manifest: Value,
    has_skills: bool,
    has_remote_server: bool,
}

fn show(path: &Path) -> String {
    path.display().to_string()
}

/// `path.resolve(base, relative)`: lexical, no links followed.
fn resolve(base: &Path, relative: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for part in base.join(relative).components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

fn cwd() -> PathBuf {
    std::env::current_dir().unwrap_or_default()
}

fn read_json(file: &Path) -> Result<Value, CliError> {
    std::fs::read_to_string(file)
        .map_err(|e| e.to_string())
        .and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string()))
        .map_err(|e| CliError::new(format!("Could not parse {}: {e}", show(file)), None))
}

/// `JSON.stringify(value, null, "\t")`: the two-space form with tabs (no string holds a raw
/// newline, so every line starts with indentation only).
fn stringify_tabs(value: &Value) -> String {
    stringify_pretty(value)
        .lines()
        .map(|line| {
            let body = line.trim_start_matches(' ');
            format!("{}{body}", "\t".repeat((line.len() - body.len()) / 2))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `writeJson`.
fn write_json(file: &Path, value: &Value) -> Result<(), CliError> {
    std::fs::write(file, format!("{}\n", stringify_tabs(value)))
        .map_err(|e| CliError::new(e.to_string(), None))
}

/// `findMarketplace`: the nearest marketplace file at or above `from`.
fn find_marketplace(from: &Path) -> Result<Marketplace, CliError> {
    let mut dir = from.to_path_buf();
    loop {
        let candidate = dir.join(MARKETPLACE_FILE);
        if candidate.exists() {
            let value = read_json(&candidate)?;
            return Ok(Marketplace {
                root: dir,
                file: candidate,
                value,
            });
        }
        if !dir.pop() {
            return Err(CliError::new(
                format!(
                    "No {MARKETPLACE_FILE} found in {} or any parent directory.",
                    show(from)
                ),
                None,
            ));
        }
    }
}

impl Marketplace {
    fn entries(&self) -> &[Value] {
        self.value["plugins"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    fn entry_of(&self, name: &Value) -> Option<usize> {
        self.entries()
            .iter()
            .position(|e| strict_eq(e.get("name"), Some(name)))
    }

    fn write(&self) -> Result<(), CliError> {
        write_json(&self.file, &self.value)
    }

    /// `resolvePlugin`.
    fn plugin(&self, index: usize) -> Result<Plugin, CliError> {
        let entry = &self.entries()[index];
        let name = interpolate(entry.get("name"));
        let Some(source) = entry.get("source").and_then(Value::as_str) else {
            return Err(CliError::new(
                format!(
                    "Plugin \"{name}\" uses a non-string source; only \"./path\" sources are supported."
                ),
                None,
            ));
        };
        let dir = resolve(&self.root, source);
        let real = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let inside = |dir: &Path, root: &Path| {
            show(dir).starts_with(&format!("{}{}", show(root), std::path::MAIN_SEPARATOR))
        };
        if !inside(&dir, &self.root) || !inside(&real(&dir), &real(&self.root)) {
            return Err(CliError::new(
                format!("Plugin \"{name}\" resolves outside the marketplace root."),
                None,
            ));
        }
        let manifest_path = dir.join("plugin.json");
        if !manifest_path.exists() {
            return Err(CliError::new(
                format!("Plugin \"{name}\" has no plugin.json at {}.", show(&dir)),
                None,
            ));
        }
        let manifest = read_json(&manifest_path)?;
        if !strict_eq(manifest.get("name"), entry.get("name")) {
            return Err(CliError::new(
                format!(
                    "Plugin \"{name}\" declares name \"{}\" in plugin.json; they must match.",
                    interpolate(manifest.get("name"))
                ),
                None,
            ));
        }
        Ok(Plugin {
            has_skills: dir.join("skills").exists(),
            has_remote_server: truthy(manifest.pointer("/extensions/organon/mcp")),
            dir,
            manifest,
        })
    }

    /// `resolvePlugins`: the named ones (all when none are), in the marketplace's order.
    fn plugins(&self, names: &[String]) -> Result<Vec<Plugin>, CliError> {
        let known: Vec<String> = self
            .entries()
            .iter()
            .map(|e| interpolate(e.get("name")))
            .collect();
        for name in names {
            if !known.contains(name) {
                let mut sorted = known.clone();
                sorted.sort();
                sorted.dedup();
                return Err(CliError::new(
                    format!("Unknown plugin \"{name}\". Known: {}", sorted.join(", ")),
                    None,
                ));
            }
        }
        (0..self.entries().len())
            .filter(|&i| names.is_empty() || names.contains(&known[i]))
            .map(|i| self.plugin(i))
            .collect()
    }
}

/// `===` of two JSON values (objects and arrays are never equal).
fn strict_eq(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(Value::Array(_) | Value::Object(_)), _)
        | (_, Some(Value::Array(_) | Value::Object(_))) => false,
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

// ---- `create` (lib/plugins/scaffold.ts).

fn title_case(name: &str) -> String {
    name.split(['-', '.'])
        .map(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        })
        .collect::<Vec<String>>()
        .join(" ")
}

fn skill_template(name: &str, display: &str) -> String {
    format!(
        "---
name: {name}-workflow
description: Describe exactly when an agent should reach for this skill, in the words a user would actually say. Replace this before publishing — the description is the only thing an agent sees when deciding whether to load the skill.
---

# {display} workflow

Replace this with the workflow an agent should follow. A good skill encodes
judgment the tools do not: what order to do things in, what to check before
acting, and what to do when the obvious answer is wrong.

## Steps

1. State what to gather first, and why that ordering matters.
2. State the decision the agent has to make, and the rule for making it.
3. State how to report the result.

## Anti-patterns

- List what people get wrong here, so the agent can avoid it.
"
    )
}

fn io(error: std::io::Error) -> CliError {
    CliError::new(error.to_string(), None)
}

fn create(invocation: &Invocation<'_>) -> Result<Outcome, CliError> {
    let mut market = find_marketplace(&cwd())?;
    let name = invocation.arg("name").unwrap_or_default();
    let kind = invocation.string("kind").unwrap_or_default();
    if !NAME_PATTERN.is_match(name) || name.contains("--") || name.contains("..") || name.len() > 64
    {
        return Err(CliError::new(
            format!(
                "\"{name}\" is not a valid plugin name: lowercase letters, digits, dots and hyphens, no leading or trailing punctuation, no \"--\" or \"..\"."
            ),
            None,
        ));
    }
    if market.entry_of(&json!(name)).is_some() {
        return Err(CliError::new(
            format!("\"{name}\" is already in this marketplace."),
            None,
        ));
    }
    let url = invocation.string("url").filter(|u| !u.is_empty());
    let skills = invocation.boolean("skills").unwrap_or(false);
    if kind == "url" && url.is_none() {
        return Err(CliError::new("A url-based plugin needs --url.", None));
    }
    if kind == "none" && !skills {
        return Err(CliError::new(
            "A plugin with no server and no skills would do nothing; pass --skills or choose another kind.",
            None,
        ));
    }
    let relative = format!("plugins/{name}");
    let dir = market.root.join(&relative);
    if dir.exists() {
        return Err(CliError::new(format!("{relative} already exists."), None));
    }
    std::fs::create_dir_all(&dir).map_err(io)?;

    let display = invocation
        .string("display-name")
        .map_or_else(|| title_case(name), str::to_owned);
    let description = invocation
        .string("description")
        .map_or_else(|| format!("{display} plugin."), str::to_owned);
    let category = invocation.string("category").unwrap_or("Developer tools");
    let mut extension =
        json!({ "interface": { "displayName": display, "category": category, "icon": name } });
    if let Some(connector) = invocation.string("connector").filter(|c| !c.is_empty()) {
        extension["connector"] = json!({ "slug": connector });
        if kind == "url" {
            extension["bind"] =
                json!({ "headers": { "Authorization": "Bearer ${config.access_token}" } });
        }
    }
    if kind == "url" {
        extension["mcp"] = json!({ "type": "streamable-http", "url": url });
    }
    let author = match market.value.pointer("/owner/name") {
        None | Some(Value::Null) => json!("Organon"),
        Some(owner) => owner.clone(),
    };
    let manifest = json!({
        "$schema": format!("{MARKETING_URL}/schemas/plugin/1.0.0.json"),
        "name": name,
        "version": "0.1.0",
        "description": description,
        "author": { "name": author },
        "license": "MIT",
        "extensions": { "organon": extension },
    });
    write_json(&dir.join("plugin.json"), &manifest)?;
    let mut files = vec!["plugin.json".to_owned()];
    if skills {
        let skill = format!("skills/{name}-workflow/SKILL.md");
        let path = dir.join(&skill);
        std::fs::create_dir_all(path.parent().unwrap_or(&dir)).map_err(io)?;
        std::fs::write(&path, skill_template(name, &display)).map_err(io)?;
        files.push(skill);
    }
    let category = if category == "Developer tools" {
        "development".to_owned()
    } else {
        category.to_lowercase()
    };
    let Some(list) = market.value["plugins"].as_array_mut() else {
        return Err(CliError::new(
            format!("{} has no plugins list.", show(&market.file)),
            None,
        ));
    };
    list.push(json!({
        "name": name,
        "description": description,
        "author": { "name": author },
        "category": category,
        "source": format!("./plugins/{name}"),
    }));
    market.write()?;

    let data = Value::Array(
        files
            .iter()
            .map(|f| json!({ "file": format!("{relative}/{f}") }))
            .collect(),
    );
    let text = table(&data, &["file"], &["CREATED"], &[60]);
    Ok(Outcome::Display { data, text })
}

// ---- `validate` and `publish` (lib/plugins/publish.ts).

/// `releaseTag`.
fn release_tag(name: &Value, version: &Value) -> Result<String, CliError> {
    let safe = |value: &Value, label: &str| match value.as_str() {
        Some(text) if SAFE_SEGMENT.is_match(text) && !text.contains("..") => Ok(text.to_owned()),
        _ => Err(CliError::new(
            format!(
                "Refusing to use {label} \"{}\": it must be alphanumeric with dots, dashes, pluses, or underscores, and cannot contain \"..\".",
                js_string(value)
            ),
            None,
        )),
    };
    Ok(format!(
        "{}@{}",
        safe(name, "plugin name")?,
        safe(version, "version")?
    ))
}

fn git(root: &Path, args: &[&str]) -> std::io::Result<std::process::Output> {
    Command::new("git").arg("-C").arg(root).args(args).output()
}

/// `tagExists`: absent only when git says so; any other failure is an error, not "unreleased".
fn tag_exists(root: &Path, tag: &str) -> Result<bool, CliError> {
    let reference = format!("refs/tags/{tag}");
    let failed = |detail: String| {
        CliError::new(
            format!("Could not read the tags in {}: {detail}", show(root)),
            None,
        )
    };
    let output = git(root, &["rev-parse", "-q", "--verify", &reference])
        .map_err(|e| failed(e.to_string()))?;
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) if stderr.is_empty() => Ok(false),
        code => Err(failed(if stderr.is_empty() {
            format!(
                "git exited with {}",
                code.map_or("a signal".into(), |c| c.to_string())
            )
        } else {
            stderr
        })),
    }
}

/// `changedSinceTag`: tracked changes and untracked files under `dir`; `None` when git fails.
fn changed_since_tag(root: &Path, tag: &str, dir: &str) -> Option<Vec<String>> {
    let stdout = |args: &[&str]| {
        git(root, args)
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let tracked = stdout(&["diff", "--name-only", tag, "--", dir])?;
    let untracked =
        stdout(&["ls-files", "--others", "--exclude-standard", "--", dir]).unwrap_or_default();
    let mut lines: Vec<String> = tracked
        .lines()
        .chain(untracked.lines())
        .map(|l| l.trim().to_owned())
        .filter(|l| !l.is_empty())
        .collect();
    lines.sort();
    lines.dedup();
    Some(lines)
}

/// `treeFiles`: every file below `dir`, dot names skipped, sorted.
fn tree_files(dir: &Path, prefix: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let relative = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            files.extend(tree_files(&entry.path(), &relative));
        } else {
            files.push(relative);
        }
    }
    files.sort();
    files
}

/// `checkPlugin`.
fn check_plugin(
    market: &Marketplace,
    plugin: &Plugin,
    strict: bool,
) -> Result<Vec<(String, String)>, CliError> {
    let name_value = plugin.manifest.get("name").cloned().unwrap_or(Value::Null);
    let name = interpolate(plugin.manifest.get("name"));
    let mut issues = Vec::new();
    let Some(version) = plugin.manifest.get("version").filter(|v| truthy(Some(v))) else {
        issues.push((name, "plugin.json has no version".to_owned()));
        return Ok(issues);
    };
    if let Some(index) = market.entry_of(&name_value) {
        let recorded = market.entries()[index].get("version");
        if !strict_eq(recorded, Some(version)) {
            let recorded = match recorded {
                None | Some(Value::Null) => "no version".to_owned(),
                Some(v) => js_string(v),
            };
            issues.push((
                name.clone(),
                format!(
                    "marketplace records {recorded} but plugin.json says {}; publish to reconcile",
                    js_string(version)
                ),
            ));
        }
    }
    let tag = release_tag(&name_value, version)?;
    let released = tag_exists(&market.root, &tag)?;
    if strict && !released {
        issues.push((
            name.clone(),
            format!("{} has no {tag} tag yet", js_string(version)),
        ));
    }
    if released {
        let dir = plugin
            .dir
            .strip_prefix(&market.root)
            .map(show)
            .unwrap_or_default();
        if let Some(changed) = changed_since_tag(&market.root, &tag, &dir)
            && !changed.is_empty()
        {
            let more = if changed.len() > 4 { ", …" } else { "" };
            issues.push((
                name.clone(),
                format!(
                    "{tag} does not match the working tree ({}{more}); bump the version and publish",
                    changed[..changed.len().min(4)].join(", ")
                ),
            ));
        }
    }
    if !plugin.has_remote_server
        && !plugin.has_skills
        && !ORGANON_HOSTED_PLUGINS.contains(&name.as_str())
    {
        issues.push((
            name.clone(),
            "plugin has no skills and no mcp server".to_owned(),
        ));
    }
    let manifest_issues = manifest_issues(&plugin.manifest);
    if !manifest_issues.is_empty() {
        issues.extend(
            manifest_issues
                .into_iter()
                .map(|issue| (name.clone(), issue)),
        );
        return Ok(issues);
    }
    if let Some(slug) = plugin
        .manifest
        .pointer("/extensions/organon/connector/slug")
        .filter(|s| truthy(Some(s)))
    {
        let slugs: Vec<&String> = CONNECTORS["connectors"]
            .as_object()
            .map(|m| m.keys().collect())
            .unwrap_or_default();
        if !slug.as_str().is_some_and(|s| slugs.iter().any(|k| *k == s)) {
            issues.push((
                name,
                format!(
                    "names connector \"{}\", which is not in the registry ({})",
                    js_string(slug),
                    slugs
                        .iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        }
    }
    Ok(issues)
}

/// The issues zod 4 reports for `pluginManifestSchema` (shared/plugins/manifest-schema.ts), as
/// `path: message`.
fn manifest_issues(manifest: &Value) -> Vec<String> {
    let mut check = Schema::default();
    if let Some(m) = check.object(&[], Some(manifest), false) {
        check.string(&["$schema"], m.get("$schema"), true);
        if check.string(&["name"], m.get("name"), false)
            && let Some(name) = m["name"].as_str()
            && (!NAME_PATTERN.is_match(name) || name.contains("--") || name.contains(".."))
        {
            check.issue(
                &["name"],
                "lowercase letters, digits, dots and dashes; no leading, trailing or doubled separators",
            );
        }
        check.string(&["version"], m.get("version"), false);
        check.string(&["description"], m.get("description"), true);
        if let Some(author) = check.object(&["author"], m.get("author"), true) {
            check.string(&["author", "name"], author.get("name"), true);
            check.url(&["author", "url"], author.get("url"), true);
        }
        check.url(&["homepage"], m.get("homepage"), true);
        check.string(&["repository"], m.get("repository"), true);
        check.string(&["license"], m.get("license"), true);
        if let Some(keywords) = m.get("keywords") {
            match keywords.as_array() {
                Some(list) => {
                    for (i, keyword) in list.iter().enumerate() {
                        check.string(&["keywords", &i.to_string()], Some(keyword), false);
                    }
                }
                None => check.mismatch(&["keywords"], "array", Some(keywords)),
            }
        }
        if let Some(extensions) = check.object(&["extensions"], m.get("extensions"), true) {
            let at = ["extensions", "organon"];
            if let Some(organon) = check.object(&at, extensions.get("organon"), false) {
                if let Some(face) = check.object(
                    &["extensions", "organon", "interface"],
                    organon.get("interface"),
                    true,
                ) {
                    let at = ["extensions", "organon", "interface"];
                    check.string(
                        &[at[0], at[1], at[2], "displayName"],
                        face.get("displayName"),
                        false,
                    );
                    if let Some(category) = face.get("category")
                        && !category
                            .as_str()
                            .is_some_and(|c| PLUGIN_CATEGORIES.contains(&c))
                    {
                        let options = PLUGIN_CATEGORIES
                            .iter()
                            .map(|c| format!("\"{c}\""))
                            .collect::<Vec<_>>()
                            .join("|");
                        check.issue(
                            &[at[0], at[1], at[2], "category"],
                            &format!("Invalid option: expected one of {options}"),
                        );
                    }
                    check.string(&[at[0], at[1], at[2], "icon"], face.get("icon"), true);
                }
                if let Some(connector) = check.object(
                    &["extensions", "organon", "connector"],
                    organon.get("connector"),
                    true,
                ) {
                    check.string(
                        &["extensions", "organon", "connector", "slug"],
                        connector.get("slug"),
                        false,
                    );
                }
                if let Some(bind) = check.object(
                    &["extensions", "organon", "bind"],
                    organon.get("bind"),
                    true,
                ) {
                    check.record(
                        &["extensions", "organon", "bind", "headers"],
                        bind.get("headers"),
                    );
                    check.record(&["extensions", "organon", "bind", "env"], bind.get("env"));
                }
                if let Some(mcp) =
                    check.object(&["extensions", "organon", "mcp"], organon.get("mcp"), true)
                {
                    if mcp.get("type").and_then(Value::as_str) != Some("streamable-http") {
                        check.issue(
                            &["extensions", "organon", "mcp", "type"],
                            "Invalid input: expected \"streamable-http\"",
                        );
                    }
                    check.url(
                        &["extensions", "organon", "mcp", "url"],
                        mcp.get("url"),
                        false,
                    );
                    check.record(
                        &["extensions", "organon", "mcp", "headers"],
                        mcp.get("headers"),
                    );
                }
            }
        }
    }
    check.issues
}

#[derive(Default)]
struct Schema {
    issues: Vec<String>,
}

impl Schema {
    fn issue(&mut self, path: &[&str], message: &str) {
        let path = if path.is_empty() {
            "manifest".to_owned()
        } else {
            path.join(".")
        };
        self.issues.push(format!("{path}: {message}"));
    }

    fn mismatch(&mut self, path: &[&str], expected: &str, value: Option<&Value>) {
        let received = match value {
            None => "undefined",
            Some(Value::Null) => "null",
            Some(Value::Bool(_)) => "boolean",
            Some(Value::Number(_)) => "number",
            Some(Value::String(_)) => "string",
            Some(Value::Array(_)) => "array",
            Some(Value::Object(_)) => "object",
        };
        self.issue(
            path,
            &format!("Invalid input: expected {expected}, received {received}"),
        );
    }

    fn object<'v>(
        &mut self,
        path: &[&str],
        value: Option<&'v Value>,
        optional: bool,
    ) -> Option<&'v Map<String, Value>> {
        match value {
            None if optional => None,
            Some(Value::Object(map)) => Some(map),
            other => {
                self.mismatch(path, "object", other);
                None
            }
        }
    }

    /// Whether it is a string (or an optional one left out).
    fn string(&mut self, path: &[&str], value: Option<&Value>, optional: bool) -> bool {
        match value {
            None if optional => false,
            Some(Value::String(_)) => true,
            other => {
                self.mismatch(path, "string", other);
                false
            }
        }
    }

    /// `z.url()`: a string the WHATWG URL parser accepts.
    fn url(&mut self, path: &[&str], value: Option<&Value>, optional: bool) {
        if self.string(path, value, optional)
            && value
                .and_then(Value::as_str)
                .is_some_and(|u| reqwest::Url::parse(u).is_err())
        {
            self.issue(path, "Invalid URL");
        }
    }

    /// An optional `z.record(z.string(), z.string())`.
    fn record(&mut self, path: &[&str], value: Option<&Value>) {
        if let Some(map) = self.object(path, value, true) {
            for (key, value) in map {
                let mut at = path.to_vec();
                at.push(key);
                self.string(&at, Some(value), false);
            }
        }
    }
}

/// `publishedSkills`: each skill folder's name and description, by folder name.
fn published_skills(plugin_dir: &Path) -> Vec<Value> {
    let Ok(entries) = std::fs::read_dir(plugin_dir.join("skills")) else {
        return Vec::new();
    };
    let mut dirs: Vec<(String, PathBuf, bool)> = entries
        .flatten()
        .map(|e| {
            (
                e.file_name().to_string_lossy().into_owned(),
                e.path(),
                e.file_type().is_ok_and(|t| t.is_dir()),
            )
        })
        .collect();
    dirs.sort_by(|a, b| locale_compare(&a.0, &b.0));
    dirs.into_iter()
        .filter(|(_, _, is_dir)| *is_dir)
        .filter_map(|(name, path, _)| {
            let contents = std::fs::read_to_string(path.join("SKILL.md")).ok()?;
            let field = |re: &Regex| re.captures(&contents).map(|c| c[1].trim().to_owned());
            Some(json!({
                "name": field(&SKILL_NAME).unwrap_or(name),
                "description": field(&SKILL_DESCRIPTION).unwrap_or_default(),
            }))
        })
        .collect()
}

const GENERATED_HEADER: &str = "// Generated by `organon plugins publish`. Do not edit.
//
// The first-party marketplace's published manifests, bundled so the API can
// resolve a plugin without fetching anything. This is deliberately not
// client-supplied: a manifest drives token_url and the proxy target, so
// trusting one from a request would be an exfiltration path.
";

/// `renderGeneratedManifests`: the bundle file and its contents, for a marketplace that has one.
fn render_generated(market: &Marketplace) -> Result<Option<(PathBuf, String)>, CliError> {
    let target = market
        .root
        .join("packages/shared/src/plugins/manifests.generated.ts");
    if !target.parent().is_some_and(Path::exists) {
        return Ok(None);
    }
    let mut entries = Vec::new();
    for entry in market.entries() {
        let (true, Some(source)) = (
            truthy(entry.get("version")),
            entry.get("source").and_then(Value::as_str),
        ) else {
            continue;
        };
        let dir = resolve(&market.root, source);
        let manifest_path = dir.join("plugin.json");
        if !manifest_path.exists() {
            continue;
        }
        let mut manifest = read_json(&manifest_path)?;
        if let Some(map) = manifest.as_object_mut() {
            map.insert("skills".into(), Value::Array(published_skills(&dir)));
        }
        entries.push(format!(
            "\t{}: {} as const,",
            crate::output::stringify(entry.get("name").unwrap_or(&Value::Null)),
            stringify_tabs(&manifest)
                .split('\n')
                .collect::<Vec<_>>()
                .join("\n\t")
        ));
    }
    let contents = format!(
        "{GENERATED_HEADER}
/** What every bundled manifest has, so an empty bundle still types as manifests, not `never`. */
export interface FirstPartyManifest {{
\treadonly name: string;
\treadonly version: string;
\treadonly [key: string]: unknown;
}}

export const FIRST_PARTY_MANIFESTS: Record<string, FirstPartyManifest> = {{
{}
}};

export function firstPartyManifest(name: string): FirstPartyManifest | null {{
\treturn Object.hasOwn(FIRST_PARTY_MANIFESTS, name)
\t\t? (FIRST_PARTY_MANIFESTS[name] ?? null)
\t\t: null;
}}
",
        entries.join("\n")
    );
    Ok(Some((target, contents)))
}

fn write_generated(market: &Marketplace) -> Result<(), CliError> {
    if let Some((target, contents)) = render_generated(market)? {
        std::fs::write(target, contents).map_err(io)?;
    }
    Ok(())
}

fn problems(issues: &[(String, String)]) -> CliError {
    let plural = if issues.len() == 1 { "" } else { "s" };
    let lines: Vec<String> = issues
        .iter()
        .map(|(name, problem)| format!("  {name}: {problem}"))
        .collect();
    CliError::new(
        format!(
            "{} problem{plural} found:\n{}",
            issues.len(),
            lines.join("\n")
        ),
        None,
    )
}

fn validate(invocation: &Invocation<'_>) -> Result<Outcome, CliError> {
    let cwd = cwd();
    let from = invocation.arg("path").map(|p| resolve(&cwd, p));
    if let Some(from) = &from
        && !from.exists()
    {
        return Err(CliError::new(format!("No such path: {}", show(from)), None));
    }
    let market = find_marketplace(from.as_ref().unwrap_or(&cwd))?;
    let pointed = from.as_ref().filter(|f| f.join("plugin.json").exists());
    let single = pointed.and_then(|from| {
        market.entries().iter().position(|e| {
            e.get("source")
                .and_then(Value::as_str)
                .is_some_and(|s| resolve(&market.root, s) == *from)
        })
    });
    if let (Some(from), None) = (pointed, single) {
        return Err(CliError::new(
            format!(
                "{} has a plugin.json but is not listed in {}.",
                show(from),
                show(&market.file)
            ),
            None,
        ));
    }
    let names: Vec<String> = single
        .map(|i| interpolate(market.entries()[i].get("name")))
        .into_iter()
        .collect();
    let plugins = market.plugins(&names)?;
    let strict = invocation.boolean("strict").unwrap_or(false);
    let mut issues = Vec::new();
    for plugin in &plugins {
        issues.extend(check_plugin(&market, plugin, strict)?);
    }
    if single.is_none()
        && let Some((target, contents)) = render_generated(&market)?
    {
        let current = std::fs::read_to_string(&target).ok();
        if current.as_deref() != Some(contents.as_str()) {
            let problem = if current.is_none() {
                "bundled manifests are missing; run `organon plugins publish`"
            } else {
                "bundled manifests are stale; run `organon plugins publish` to regenerate"
            };
            let file = target.file_name().map(|f| f.to_string_lossy().into_owned());
            issues.push((file.unwrap_or_default(), problem.to_owned()));
        }
    }
    if !issues.is_empty() {
        return Err(problems(&issues));
    }
    let data = json!([]);
    let text = table(
        &data,
        &["name", "problem"],
        &["PLUGIN", "PROBLEM"],
        &[20, 80],
    );
    Ok(Outcome::Display { data, text })
}

/// `Number(text)` for a version part.
fn js_to_number(text: &str) -> f64 {
    static DECIMAL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$").unwrap());
    let text = text.trim();
    let radix = |prefix: &[&str], radix| {
        prefix
            .iter()
            .find_map(|p| text.strip_prefix(p))
            .map(|digits| u64::from_str_radix(digits, radix).map_or(f64::NAN, |n| n as f64))
    };
    match text {
        "" => 0.0,
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ => radix(&["0x", "0X"], 16)
            .or_else(|| radix(&["0o", "0O"], 8))
            .or_else(|| radix(&["0b", "0B"], 2))
            .unwrap_or_else(|| {
                if DECIMAL.is_match(text) {
                    text.parse().unwrap_or(f64::NAN)
                } else {
                    f64::NAN
                }
            }),
    }
}

fn number_text(n: f64) -> String {
    if n.is_finite() {
        js_string(&js_number(n))
    } else if n > 0.0 {
        "Infinity".into()
    } else {
        "-Infinity".into()
    }
}

/// `bumpVersion`.
fn bump_version(version: &Value, level: &str) -> Result<String, CliError> {
    let not_semver = || {
        CliError::new(
            format!("Version \"{}\" is not semver.", js_string(version)),
            None,
        )
    };
    // Not in TS: a version that is not a string fails there with a TypeError.
    let text = version.as_str().ok_or_else(not_semver)?;
    let parts: Vec<f64> = text.split('.').map(js_to_number).collect();
    let part = |i: usize| parts.get(i).copied().unwrap_or(0.0);
    let (major, minor, patch) = (part(0), part(1), part(2));
    if major.is_nan() || minor.is_nan() || patch.is_nan() {
        return Err(not_semver());
    }
    Ok(match level {
        "major" => format!("{}.0.0", number_text(major + 1.0)),
        "minor" => format!("{}.{}.0", number_text(major), number_text(minor + 1.0)),
        _ => format!(
            "{}.{}.{}",
            number_text(major),
            number_text(minor),
            number_text(patch + 1.0)
        ),
    })
}

fn publish(invocation: &Invocation<'_>) -> Result<Outcome, CliError> {
    let bump = invocation.string("bump").filter(|b| !b.is_empty());
    if let Some(bump) = bump
        && !["major", "minor", "patch"].contains(&bump)
    {
        return Err(CliError::new(
            format!("--bump must be major, minor, or patch (got \"{bump}\")."),
            None,
        ));
    }
    let mut market = find_marketplace(&cwd())?;
    let names: Vec<String> = invocation
        .args
        .get("names")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(js_string)
        .collect();
    let mut plugins = market.plugins(&names)?;
    if let Some(bump) = bump {
        for plugin in &mut plugins {
            let next = bump_version(plugin.manifest.get("version").unwrap_or(&Value::Null), bump)?;
            plugin.manifest["version"] = json!(next);
            write_json(&plugin.dir.join("plugin.json"), &plugin.manifest)?;
        }
    }
    let force = invocation.boolean("force").unwrap_or(false);
    let mut results = Vec::new();
    for plugin in &plugins {
        let name = plugin.manifest.get("name").cloned().unwrap_or(Value::Null);
        let Some(version) = plugin.manifest.get("version").filter(|v| truthy(Some(v))) else {
            return Err(CliError::new(
                format!("Plugin \"{}\" has no version.", js_string(&name)),
                None,
            ));
        };
        let Some(index) = market.entry_of(&name) else {
            return Err(CliError::new(
                format!("\"{}\" is not listed in the marketplace.", js_string(&name)),
                None,
            ));
        };
        let tag = release_tag(&name, version)?;
        if tag_exists(&market.root, &tag)? && !force {
            return Err(CliError::new(
                format!(
                    "Version {0} of \"{1}\" is already tagged as {tag}. Bump the version (--bump patch) or pass --force to re-stamp it.",
                    js_string(version),
                    js_string(&name)
                ),
                None,
            ));
        }
        market.value["plugins"][index]["version"] = version.clone();
        market.write()?;
        write_generated(&market)?;
        results.push(json!({
            "name": name,
            "version": version,
            "files": tree_files(&plugin.dir.join("skills"), "").len() + 1,
            "tag": tag,
        }));
    }
    write_generated(&market)?;
    let data = Value::Array(results);
    let text = table(
        &data,
        &["name", "version", "files", "tag"],
        &["PLUGIN", "VERSION", "FILES", "TAG"],
        &[20, 12, 8, 44],
    );
    Ok(Outcome::Display { data, text })
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use super::*;

    #[test]
    fn a_desktop_that_did_not_answer_in_time_is_not_called_closed() {
        let said = |error| crate::format_error(&desktop_failure("sync", error));
        assert_eq!(
            said(trpc::Error::Timeout("timed out".into())),
            (
                "The Organon desktop app is still working on `organon plugins sync`".into(),
                Some("Wait, then check with `organon skills list` before you run it again".into())
            )
        );
        assert_eq!(
            said(trpc::Error::Transport("refused".into())).0,
            "`organon plugins sync` needs the Organon desktop app running"
        );
    }

    #[test]
    fn versions_bump_as_number_parses_them() {
        assert_eq!(bump_version(&json!("1.2.3"), "patch").unwrap(), "1.2.4");
        assert_eq!(bump_version(&json!("1.2"), "minor").unwrap(), "1.3.0");
        assert_eq!(bump_version(&json!(" 1 .0x10"), "patch").unwrap(), "1.16.1");
        assert_eq!(bump_version(&json!(""), "major").unwrap(), "1.0.0");
        assert!(bump_version(&json!("1.x"), "patch").is_err());
        assert!(bump_version(&json!(3), "patch").is_err());
        assert_eq!(js_to_number("1e3"), 1000.0);
        assert!(js_to_number("inf").is_nan());
        assert_eq!(title_case("team.notes-x"), "Team Notes X");
        assert_eq!(locale_compare("a", "B"), Ordering::Less);
    }
}
