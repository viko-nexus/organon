//! A profile's provisioning, phase 13 step 6-3c-2c: agent-setup's `provisionClaudeProfile` and
//! `provisionCodexProfile` (provider-profiles.ts), with the ledger, links, copies and JSON key
//! merges of profile-sharing.ts and the managed hooks merge (managed-json-hooks.ts). The
//! original's boot provisioning writes the same files, so every file is written byte for byte
//! as it writes them.
//!
//! [`check`] reads everything first and refuses what the port does not do the same way, so the
//! caller can hand the call back before anything is written:
//! - a JSON file serde_json does not read (the original may read it), or text that is not UTF-8;
//! - a ledger surface that is not an object, a `__proto__` key in a shared JSON object;
//! - hook entries that make the original throw or that JavaScript reads through `Object`'s
//!   prototype (a `null` inner hook, a command that is not a string, an event named like an
//!   `Object.prototype` member);
//! - a Claude profile with its own `skills/`: the original then writes the bundled plugin into
//!   it, from the app's templates folder, which only host-service knows.
#![allow(dead_code)]

use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

use serde_json::{Map, Value, json};

use super::{canonical, join, sha256_hex};
use crate::{js, node_path};

/// A case the port does not do as the original does; nothing was written.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Differs;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Agent {
    Claude,
    Codex,
}

/// Where a provisioning reads from.
pub(super) struct Places<'a> {
    /// `os.homedir()`.
    pub home: &'a str,
    /// `resolveAppHomeDir()`, which names the managed hook scripts.
    pub app_home: &'a str,
    /// The default account's folder: `~/.claude`, or `resolveAmbientCodexHome()`.
    pub default_dir: &'a str,
}

const LEDGER_NAME: &str = ".organon-profile.json";
const CLAUDE_SHARED_DIRS: [&str; 5] = ["skills", "plugins", "agents", "commands", "output-styles"];
const CLAUDE_SHARED_FILES: [&str; 1] = ["CLAUDE.md"];
const CLAUDE_PRIVATE_SETTINGS_KEYS: [&str; 6] = [
    "hooks",
    "apiKeyHelper",
    "awsAuthRefresh",
    "awsCredentialExport",
    "forceLoginMethod",
    "forceLoginOrgUUID",
];
const CLAUDE_PRIVATE_ENV_KEYS: [&str; 3] = [
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "CLAUDE_CODE_OAUTH_TOKEN",
];
const CLAUDE_SHARED_STATE_KEYS: [&str; 2] = ["mcpServers", "theme"];
const CODEX_SHARED_DIRS: [&str; 1] = ["prompts"];
const CODEX_SHARED_FILES: [&str; 2] = ["config.toml", "AGENTS.md"];

/// `Object.prototype`'s members: `name in object` is true for them on any plain object.
const PROTOTYPE_NAMES: [&str; 12] = [
    "__proto__",
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
];

const CLAUDE_EVENTS: [(&str, Option<&str>); 10] = [
    ("SessionStart", None),
    ("SessionEnd", None),
    ("UserPromptSubmit", None),
    ("Stop", None),
    ("StopFailure", None),
    ("SubagentStart", None),
    ("SubagentStop", None),
    ("PostToolUse", Some("*")),
    ("PostToolUseFailure", Some("*")),
    ("PermissionRequest", Some("*")),
];
const CODEX_EVENTS: [(&str, Option<&str>); 9] = [
    ("SessionStart", None),
    ("SessionEnd", None),
    ("UserPromptSubmit", None),
    ("PreToolUse", Some("^request_user_input$")),
    ("PostToolUse", Some("*")),
    ("Stop", None),
    ("Interrupt", None),
    ("SubagentStart", None),
    ("SubagentStop", None),
];
const NOTIFY_RELATIVE: &str = "hooks/notify.sh";
const GUARD_RELATIVE: &str = "hooks/artifact-guard.sh";

// ---------------------------------------------------------------------------------------------
// Reading as the original reads
// ---------------------------------------------------------------------------------------------

/// `readFileSync(path, "utf-8")`: `None` when it cannot be read.
fn read_text(path: &str) -> Result<Option<String>, Differs> {
    match std::fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| Differs),
        Err(_) => Ok(None),
    }
}

/// `readJsonObject`: `None` when it cannot be read or is not an object.
fn read_json_object(path: &str) -> Result<Option<Map<String, Value>>, Differs> {
    let Some(text) = read_text(path)? else {
        return Ok(None);
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => Ok(Some(map)),
        Ok(_) => Ok(None),
        Err(_) => Err(Differs),
    }
}

/// `fs.existsSync`: follows links; any error is "no".
fn exists(path: &str) -> bool {
    std::fs::metadata(path).is_ok()
}

fn lstat(path: &str) -> Option<std::fs::Metadata> {
    std::fs::symlink_metadata(path).ok()
}

fn realpath(path: &str) -> Option<String> {
    std::fs::canonicalize(path)
        .ok()
        .and_then(|p| p.to_str().map(str::to_owned))
}

const ELOOP: i32 = 62;

/// `resolveWriteTarget`: a link's target, or the path itself when there is none.
fn write_target(path: &str) -> std::io::Result<String> {
    match std::fs::canonicalize(path) {
        Ok(real) => Ok(real.to_str().map_or_else(|| path.to_owned(), str::to_owned)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound || e.raw_os_error() == Some(ELOOP) => {
            Ok(path.to_owned())
        }
        Err(e) => Err(e),
    }
}

/// `writeFileIfChanged`: no write when the content is already there, else a temporary file
/// renamed over the target. `true` when it wrote.
fn write_file_if_changed(path: &str, content: &str, mode: u32) -> std::io::Result<bool> {
    let target = write_target(path)?;
    let chmod = |target: &str| {
        let _ = std::fs::set_permissions(target, std::fs::Permissions::from_mode(mode));
    };
    if exists(&target) && std::fs::read(&target)? == content.as_bytes() {
        chmod(&target);
        return Ok(false);
    }
    let temporary = format!("{target}.{}.tmp", std::process::id());
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(mode)
        .open(&temporary)
        .and_then(|mut file| std::io::Write::write_all(&mut file, content.as_bytes()))
        .and_then(|()| std::fs::rename(&temporary, &target));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&temporary);
        return Err(e);
    }
    chmod(&target);
    Ok(true)
}

fn mkdir_parent(path: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(node_path::dirname(path))
}

// ---------------------------------------------------------------------------------------------
// The ledger (profile-sharing.ts)
// ---------------------------------------------------------------------------------------------

/// `ProfileLedger`, with the stored `files` and `keys` kept as they were read.
struct Ledger {
    shared_from: String,
    files: Map<String, Value>,
    keys: Map<String, Value>,
}

fn read_ledger(profile: &str, shared_from: &str) -> Result<Ledger, Differs> {
    let stored = read_json_object(&join(&[profile, LEDGER_NAME]))?;
    let field = |name: &str| match stored.as_ref().and_then(|s| s.get(name)) {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    };
    Ok(Ledger {
        shared_from: shared_from.to_owned(),
        files: field("files"),
        keys: field("keys"),
    })
}

fn write_ledger(profile: &str, ledger: &Ledger) {
    let value = json!({
        "version": 1,
        "sharedFrom": ledger.shared_from,
        "files": ledger.files,
        "keys": ledger.keys,
    });
    let path = join(&[profile, LEDGER_NAME]);
    if let Err(e) = write_file_if_changed(&path, &js::stringify_pretty(&value), 0o644) {
        eprintln!("[agent-setup] Could not write the profile ledger in {profile}: {e}");
    }
}

/// `SurfaceOutcome`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    Linked,
    Synced,
    Merged,
    Unchanged,
    UserOwned,
    Absent,
}

impl Outcome {
    fn name(self) -> &'static str {
        match self {
            Self::Linked => "linked",
            Self::Synced => "synced",
            Self::Merged => "merged",
            Self::Unchanged => "unchanged",
            Self::UserOwned => "user-owned",
            Self::Absent => "absent",
        }
    }
}

/// What `linkSharedDir` will answer, read only.
fn link_outcome(source_dir: &str, target: &str) -> std::io::Result<Option<Outcome>> {
    let Some(source) = realpath(source_dir) else {
        return Ok(Some(Outcome::Absent));
    };
    Ok(match lstat(target) {
        Some(info) if info.file_type().is_symlink() => match realpath(target) {
            Some(current) if current == source => Some(Outcome::Unchanged),
            Some(_) => Some(Outcome::UserOwned),
            None => None,
        },
        Some(info) if !info.is_dir() => Some(Outcome::UserOwned),
        Some(_) => std::fs::read_dir(target)?
            .next()
            .is_some()
            .then_some(Outcome::UserOwned),
        None => None,
    })
}

/// `linkSharedDir`: a free path becomes a link to the default account's folder.
fn link_shared_dir(source_dir: &str, target: &str) -> std::io::Result<Outcome> {
    if let Some(outcome) = link_outcome(source_dir, target)? {
        return Ok(outcome);
    }
    let source = realpath(source_dir).ok_or_else(|| std::io::Error::other("gone"))?;
    match lstat(target) {
        Some(info) if info.file_type().is_symlink() => std::fs::remove_file(target)?,
        Some(_) => std::fs::remove_dir(target)?,
        None => {}
    }
    mkdir_parent(target)?;
    std::os::unix::fs::symlink(&source, target)?;
    Ok(Outcome::Linked)
}

/// `syncSharedFile`: the default account's copy, while the profile's is still the one written.
fn sync_shared_file(
    source: &str,
    target: &str,
    surface: &str,
    ledger: &mut Ledger,
) -> std::io::Result<Outcome> {
    let Ok(Some(content)) = read_text(source) else {
        return Ok(Outcome::Absent);
    };
    let hash = sha256_hex(&content);
    if exists(target) {
        let Ok(Some(current)) = read_text(target) else {
            return Ok(Outcome::UserOwned);
        };
        let current_hash = sha256_hex(&current);
        if current_hash == hash {
            ledger.files.insert(surface.into(), Value::String(hash));
            return Ok(Outcome::Unchanged);
        }
        if ledger.files.get(surface) != Some(&Value::String(current_hash)) {
            return Ok(Outcome::UserOwned);
        }
    }
    mkdir_parent(target)?;
    write_file_if_changed(target, &content, 0o644)?;
    ledger.files.insert(surface.into(), Value::String(hash));
    Ok(Outcome::Synced)
}

struct Merge<'a> {
    source: &'a str,
    target: &'a str,
    surface: &'a str,
    pick: fn(&Map<String, Value>) -> Map<String, Value>,
    force: Option<(&'a str, Value)>,
    require_existing_target: bool,
}

/// `mergeSharedJsonKeys`: per key, only a value still the one written is replaced.
fn merge_shared_json_keys(merge: &Merge<'_>, ledger: &mut Ledger) -> std::io::Result<Outcome> {
    let existing = read_json_object(merge.target).unwrap_or_default();
    if merge.require_existing_target && existing.is_none() {
        return Ok(Outcome::Absent);
    }
    if existing.is_none() && exists(merge.target) {
        eprintln!(
            "[agent-setup] Could not parse {}; skipping the shared-config merge",
            merge.target
        );
        return Ok(Outcome::UserOwned);
    }
    let source = read_json_object(merge.source).unwrap_or_default();
    let desired = source.as_ref().map(merge.pick).unwrap_or_default();
    if source.is_none() && merge.force.is_none() {
        return Ok(Outcome::Absent);
    }
    let mut target = existing.unwrap_or_default();
    let mut written = match ledger.keys.get(merge.surface) {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    };
    let mut changed = false;
    for (key, value) in js::property_order(desired) {
        let serialized = js::stringify(&value);
        let current = target.get(&key).map(js::stringify);
        if current.as_deref() == Some(serialized.as_str()) {
            written.insert(key, Value::String(serialized));
            continue;
        }
        if let Some(current) = current
            && written.get(&key) != Some(&Value::String(current))
        {
            continue;
        }
        target.insert(key.clone(), value);
        written.insert(key, Value::String(serialized));
        changed = true;
    }
    if let Some((key, value)) = &merge.force
        && target.get(*key).map(js::stringify) != Some(js::stringify(value))
    {
        target.insert((*key).to_owned(), value.clone());
        changed = true;
    }
    ledger
        .keys
        .insert(merge.surface.to_owned(), Value::Object(written));
    if !changed {
        return Ok(Outcome::Unchanged);
    }
    mkdir_parent(merge.target)?;
    write_file_if_changed(
        merge.target,
        &js::stringify_pretty(&Value::Object(target)),
        0o644,
    )?;
    Ok(Outcome::Merged)
}

fn pick_claude_settings(source: &Map<String, Value>) -> Map<String, Value> {
    let mut shared = Map::new();
    for (key, value) in js::property_order(source.clone()) {
        if CLAUDE_PRIVATE_SETTINGS_KEYS.contains(&key.as_str()) {
            continue;
        }
        if let ("env", Value::Object(env)) = (key.as_str(), &value) {
            let kept: Map<String, Value> = js::property_order(env.clone())
                .into_iter()
                .filter(|(name, _)| !CLAUDE_PRIVATE_ENV_KEYS.contains(&name.as_str()))
                .collect();
            shared.insert(key, Value::Object(kept));
            continue;
        }
        shared.insert(key, value);
    }
    shared
}

fn pick_claude_state(source: &Map<String, Value>) -> Map<String, Value> {
    CLAUDE_SHARED_STATE_KEYS
        .iter()
        .filter_map(|key| Some(((*key).to_owned(), source.get(*key)?.clone())))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// The managed hooks (managed-json-hooks.ts and the agent wrappers)
// ---------------------------------------------------------------------------------------------

/// `getManagedNotifyHookCommand(agent)`.
fn notify_command(agent: &str) -> String {
    format!(
        "[ -n \"$ORGANON_HOME_DIR\" ] && [ -x \"$ORGANON_HOME_DIR/{NOTIFY_RELATIVE}\" ] && ORGANON_HOOK_HARNESS={agent} \"$ORGANON_HOME_DIR/{NOTIFY_RELATIVE}\" || true"
    )
}

/// `getManagedArtifactGuardHookCommand()`.
fn guard_command() -> String {
    format!(
        "[ -n \"$ORGANON_HOME_DIR\" ] && [ -x \"$ORGANON_HOME_DIR/{GUARD_RELATIVE}\" ] && \"$ORGANON_HOME_DIR/{GUARD_RELATIVE}\" || true"
    )
}

/// `isOrganonManagedHookCommand`: a hook script under an Organon home of any install.
fn is_organon_hook_command(command: &str, script: &str) -> bool {
    static HOME: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        // JavaScript's `\s` spelled out: Rust's also takes U+0085, JavaScript's takes U+FEFF.
        regex::Regex::new(
            r#"/(?:\.organon(?:-[^/'"\\\t\n\x0B\x0C\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}]+)?|organon-dev-data)/"#,
        )
            .expect("a valid pattern")
    });
    let normalized = command.replace('\\', "/");
    normalized.contains(&format!("/hooks/{script}")) && HOME.is_match(&normalized)
}

/// Which commands the merge strips: Organon's own, from any install.
struct Managed {
    notify_path: String,
    guard_path: Option<String>,
}

impl Managed {
    fn owns(&self, command: &str) -> bool {
        let notify = command.contains(&self.notify_path)
            || command.contains(&format!("$ORGANON_HOME_DIR/{NOTIFY_RELATIVE}"))
            || is_organon_hook_command(command, "notify.sh");
        let guard = self.guard_path.as_ref().is_some_and(|path| {
            command.contains(path)
                || command.contains(&format!("$ORGANON_HOME_DIR/{GUARD_RELATIVE}"))
                || is_organon_hook_command(command, "artifact-guard.sh")
        });
        notify || guard
    }
}

fn desired_hooks(agent: Agent) -> Vec<(String, Vec<Value>)> {
    let (events, harness): (&[(&str, Option<&str>)], &str) = match agent {
        Agent::Claude => (&CLAUDE_EVENTS, "claude"),
        Agent::Codex => (&CODEX_EVENTS, "codex"),
    };
    let entry = |matcher: Option<&str>, command: String| {
        let mut entry = Map::new();
        if let Some(matcher) = matcher {
            entry.insert("matcher".into(), Value::String(matcher.into()));
        }
        entry.insert(
            "hooks".into(),
            json!([{ "type": "command", "command": command }]),
        );
        Value::Object(entry)
    };
    let mut desired: Vec<(String, Vec<Value>)> = events
        .iter()
        .map(|(event, matcher)| {
            (
                (*event).to_owned(),
                vec![entry(*matcher, notify_command(harness))],
            )
        })
        .collect();
    if agent == Agent::Claude {
        desired.push((
            "PreToolUse".into(),
            vec![entry(Some("Artifact"), guard_command())],
        ));
    }
    desired
}

/// Hook entries the original's merge would throw on, or read through `Object`'s prototype.
fn hooks_differ(root: &Map<String, Value>) -> bool {
    let Some(Value::Object(events)) = root.get("hooks") else {
        return false;
    };
    events.iter().any(|(event, value)| {
        PROTOTYPE_NAMES.contains(&event.as_str())
            || value.as_array().is_some_and(|entries| {
                entries.iter().any(|entry| {
                    entry
                        .get("hooks")
                        .and_then(Value::as_array)
                        .is_some_and(|hooks| {
                            hooks.iter().any(|hook| {
                                hook.is_null()
                                    || hook
                                        .get("command")
                                        .is_some_and(|c| !c.is_null() && !c.is_string())
                            })
                        })
                })
            })
    })
}

/// `cleanNestedHookDefinition`.
fn clean_entry(entry: Value, managed: &Managed) -> Option<Value> {
    let Value::Object(mut definition) = entry else {
        return Some(entry);
    };
    let Some(Value::Array(hooks)) = definition.get("hooks") else {
        return Some(Value::Object(definition));
    };
    let total = hooks.len();
    let kept: Vec<Value> = hooks
        .iter()
        .filter(|hook| {
            !hook
                .get("command")
                .and_then(Value::as_str)
                .is_some_and(|c| managed.owns(c))
        })
        .cloned()
        .collect();
    if kept.len() == total {
        return Some(Value::Object(definition));
    }
    if kept.is_empty() {
        return None;
    }
    definition.insert("hooks".into(), Value::Array(kept));
    Some(Value::Object(definition))
}

/// `getManagedJsonHooksContent`, given what `readRootForMerge` read.
fn hooks_content(mut root: Map<String, Value>, agent: Agent, managed: &Managed) -> String {
    let desired = desired_hooks(agent);
    let mut events = match root.get("hooks") {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    };
    for name in js::property_order(events.clone()).keys() {
        let Some(Value::Array(entries)) = events.get(name).cloned() else {
            continue;
        };
        let kept: Vec<Value> = entries
            .into_iter()
            .filter_map(|entry| clean_entry(entry, managed))
            .collect();
        if kept.is_empty() && !desired.iter().any(|(event, _)| event == name) {
            events.shift_remove(name);
        } else {
            events.insert(name.clone(), Value::Array(kept));
        }
    }
    for (event, entries) in desired {
        let mut current = match events.get(&event) {
            Some(Value::Array(kept)) => kept.clone(),
            _ => Vec::new(),
        };
        current.extend(entries);
        events.insert(event, Value::Array(current));
    }
    root.insert("hooks".into(), Value::Object(events));
    js::stringify_pretty(&Value::Object(root))
}

/// `ensureClaudeManagedHooksAt` / `ensureCodexManagedHooksAt`.
fn ensure_managed_hooks(file: &str, agent: Agent, app_home: &str) -> std::io::Result<()> {
    let root = if exists(file) {
        match read_json_object(file) {
            Ok(Some(root)) => root,
            _ => {
                eprintln!("[agent-setup] Could not parse existing {file}; skipping hook merge");
                return Ok(());
            }
        }
    } else {
        Map::new()
    };
    let managed = Managed {
        notify_path: join(&[app_home, NOTIFY_RELATIVE]),
        guard_path: (agent == Agent::Claude).then(|| join(&[app_home, GUARD_RELATIVE])),
    };
    let content = hooks_content(root, agent, &managed);
    mkdir_parent(file)?;
    write_file_if_changed(file, &content, 0o644)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The profile (provider-profiles.ts)
// ---------------------------------------------------------------------------------------------

/// `isProtectedTarget`.
fn is_protected(target: &str, places: &Places<'_>) -> bool {
    let resolved = canonical(target);
    [
        places.home.to_owned(),
        places.default_dir.to_owned(),
        join(&[places.home, ".config"]),
        join(&[places.home, ".config", "claude"]),
    ]
    .iter()
    .any(|dir| resolved.is_some() && canonical(dir) == resolved)
}

fn no_proto(map: &Map<String, Value>) -> bool {
    !map.contains_key("__proto__")
}

/// Reads everything [`provision`] will read, and refuses what it would not do as the
/// original does. Writes nothing.
pub(super) fn check(agent: Agent, profile: &str, places: &Places<'_>) -> Result<(), Differs> {
    if ![profile, places.home, places.app_home, places.default_dir]
        .iter()
        .all(|p| node_path::is_absolute(p))
    {
        return Err(Differs);
    }
    let target = node_path::resolve(&[profile]).ok_or(Differs)?;
    if is_protected(&target, places) {
        return Ok(());
    }
    let ledger_file = read_json_object(&join(&[&target, LEDGER_NAME]))?;
    let surfaces: &[&str] = match agent {
        Agent::Claude => &["settings.json", ".claude.json"],
        Agent::Codex => &[],
    };
    if let Some(Value::Object(keys)) = ledger_file.as_ref().and_then(|l| l.get("keys"))
        && surfaces
            .iter()
            .any(|s| keys.get(*s).is_some_and(|v| !v.is_null() && !v.is_object()))
    {
        return Err(Differs);
    }
    let default_dir = places.default_dir;
    let files: &[&str] = match agent {
        Agent::Claude => &CLAUDE_SHARED_FILES,
        Agent::Codex => &CODEX_SHARED_FILES,
    };
    for name in files {
        read_text(&join(&[default_dir, name]))?;
        read_text(&join(&[&target, name]))?;
    }
    match agent {
        Agent::Claude => {
            let skills = link_outcome(&join(&[default_dir, "skills"]), &join(&[&target, "skills"]))
                .map_err(|_| Differs)?;
            if skills == Some(Outcome::UserOwned) {
                return Err(Differs);
            }
            if let Some(settings) = read_json_object(&join(&[default_dir, "settings.json"]))? {
                let env_ok = match settings.get("env") {
                    Some(Value::Object(env)) => no_proto(env),
                    _ => true,
                };
                if !no_proto(&settings) || !env_ok {
                    return Err(Differs);
                }
            }
            if read_json_object(&join(&[&target, "settings.json"]))?
                .as_ref()
                .is_some_and(hooks_differ)
            {
                return Err(Differs);
            }
            read_json_object(&join(&[places.home, ".claude.json"]))?;
            read_json_object(&join(&[&target, ".claude.json"]))?;
        }
        Agent::Codex => {
            if read_json_object(&join(&[&target, "hooks.json"]))?
                .as_ref()
                .is_some_and(hooks_differ)
            {
                return Err(Differs);
            }
        }
    }
    Ok(())
}

/// `provisionClaudeProfile` / `provisionCodexProfile`, after [`check`]. An error stops it where
/// the original's would throw.
pub(super) fn provision(
    agent: Agent,
    profile: &str,
    places: &Places<'_>,
) -> std::io::Result<Vec<(String, Outcome)>> {
    let target = node_path::resolve(&[profile]).ok_or_else(|| std::io::Error::other("relative"))?;
    let mut surfaces = Vec::new();
    if is_protected(&target, places) {
        return Ok(surfaces);
    }
    let default_dir = places.default_dir;
    std::fs::create_dir_all(&target)?;
    let mut ledger =
        read_ledger(&target, default_dir).map_err(|_| std::io::Error::other("ledger"))?;
    let (dirs, files): (&[&str], &[&str]) = match agent {
        Agent::Claude => (&CLAUDE_SHARED_DIRS, &CLAUDE_SHARED_FILES),
        Agent::Codex => (&CODEX_SHARED_DIRS, &CODEX_SHARED_FILES),
    };
    for name in dirs {
        let outcome = link_shared_dir(&join(&[default_dir, name]), &join(&[&target, name]))?;
        surfaces.push((format!("{name}/"), outcome));
    }
    for name in files {
        let outcome = sync_shared_file(
            &join(&[default_dir, name]),
            &join(&[&target, name]),
            name,
            &mut ledger,
        )?;
        surfaces.push(((*name).to_owned(), outcome));
    }
    let hooks_file = match agent {
        Agent::Claude => {
            let settings = join(&[&target, "settings.json"]);
            let outcome = merge_shared_json_keys(
                &Merge {
                    source: &join(&[default_dir, "settings.json"]),
                    target: &settings,
                    surface: "settings.json",
                    pick: pick_claude_settings,
                    force: None,
                    require_existing_target: false,
                },
                &mut ledger,
            )?;
            surfaces.push(("settings.json".into(), outcome));
            let outcome = merge_shared_json_keys(
                &Merge {
                    source: &join(&[places.home, ".claude.json"]),
                    target: &join(&[&target, ".claude.json"]),
                    surface: ".claude.json",
                    pick: pick_claude_state,
                    force: Some(("hasCompletedOnboarding", Value::Bool(true))),
                    require_existing_target: true,
                },
                &mut ledger,
            )?;
            surfaces.push((".claude.json".into(), outcome));
            settings
        }
        Agent::Codex => join(&[&target, "hooks.json"]),
    };
    write_ledger(&target, &ledger);
    ensure_managed_hooks(&hooks_file, agent, places.app_home)?;
    let summary: Vec<String> = surfaces
        .iter()
        .map(|(surface, outcome)| format!("{surface}={}", outcome.name()))
        .collect();
    let provider = match agent {
        Agent::Claude => "Claude",
        Agent::Codex => "Codex",
    };
    eprintln!(
        "[agent-setup] Provisioned {provider} account {target}: {}",
        summary.join(" ")
    );
    Ok(surfaces)
}

#[cfg(test)]
mod tests;
