//! Claude Code role agents (terminal-agents/claude-roles/): the agent file
//! `<config>/agents/<name>.md` and the rules file `<config>/roles/<name>.settings.json` an Organon
//! role launches with, and `settings.claudeRoles` (trpc/router/settings/claude-roles.ts).
//!
//! The shipped defaults and the test vectors come from `claude_roles.json`, which
//! app-rs/scripts/claude-roles-vectors.ts writes from the TypeScript.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Answer, Ctx};
use crate::js;
use crate::node_path;
use crate::trpc::{Call, Output, procedure_error};

// ── Shipped defaults ─────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RoleDefault {
    description: String,
    color: String,
    skills: Vec<String>,
    memory: String,
    persona: String,
    file_text: String,
    settings_text: String,
}

#[derive(Debug, Deserialize)]
struct Data {
    names: Vec<String>,
    defaults: BTreeMap<String, RoleDefault>,
}

static DATA: LazyLock<Option<Data>> =
    LazyLock::new(|| serde_json::from_str(include_str!("claude_roles.json")).ok());

/// The shipped role `name`, when there is one (`isDefaultRole`).
fn shipped(name: &str) -> Option<&'static RoleDefault> {
    let data = DATA.as_ref()?;
    data.names
        .iter()
        .any(|n| n == name)
        .then(|| data.defaults.get(name))
        .flatten()
}

/// Whether the shipped defaults loaded; without them every role reads as having none.
pub(super) fn ready() -> bool {
    DATA.is_some()
}

// ── The agent file ───────────────────────────────────────────────────

/// `memory` scopes Claude Code reads (`CLAUDE_ROLE_MEMORY_SCOPES`).
const MEMORY_SCOPES: [&str; 3] = ["local", "project", "user"];
const SKILLS_START: &str = "<!-- organon:skills -->";
const SKILLS_END: &str = "<!-- /organon:skills -->";

/// One top-level frontmatter key with its continuation lines, kept verbatim.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub(super) struct Entry {
    key: Option<String>,
    lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub(super) struct Fields {
    persona: String,
    skills: Vec<String>,
    memory: Option<String>,
}

#[derive(Debug, PartialEq, Deserialize)]
struct Parsed {
    entries: Vec<Entry>,
    persona: String,
    skills: Vec<String>,
    memory: Option<String>,
}

/// JavaScript's `.` leaves out every line terminator, not only `\n`.
fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// JavaScript's `\s`: `trim`'s set.
fn is_js_space(c: char) -> bool {
    js::trim(c.encode_utf8(&mut [0; 4])).is_empty()
}

/// `KEY_LINE` (`/^([A-Za-z0-9_-]+):(.*)$/`): the key, when the line is a key line.
fn key_of(line: &str) -> Option<&str> {
    let (key, rest) = line.split_once(':')?;
    let plain = !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    (plain && !rest.contains(is_line_terminator)).then_some(key)
}

/// `parseEntries`.
fn parse_entries(lines: &[&str]) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for line in lines {
        if let Some(key) = key_of(line) {
            entries.push(Entry {
                key: Some(key.to_owned()),
                lines: vec![(*line).to_owned()],
            });
            continue;
        }
        match entries.last_mut() {
            Some(last) => last.lines.push((*line).to_owned()),
            None => entries.push(Entry {
                key: None,
                lines: vec![(*line).to_owned()],
            }),
        }
    }
    entries
}

/// `entryValue`: the first line after its first `:`, trimmed.
fn entry_value(entry: &Entry) -> &str {
    let first = entry.lines.first().map_or("", String::as_str);
    let after = first.find(':').map_or(first, |i| &first[i + 1..]);
    js::trim(after)
}

/// `unquote`.
fn unquote(value: &str) -> &str {
    let trimmed = js::trim(value);
    match trimmed.chars().next() {
        Some(q @ ('"' | '\'')) if trimmed.ends_with(q) => {
            let inner = &trimmed[1..];
            &inner[..inner.len().saturating_sub(1)]
        }
        _ => trimmed,
    }
}

/// `/^\s*-\s*(.*)$/` on one continuation line.
fn list_item(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches(is_js_space).strip_prefix('-')?;
    let rest = rest.trim_start_matches(is_js_space);
    (!rest.contains(is_line_terminator)).then_some(rest)
}

/// `readSkills`.
fn read_skills(entry: Option<&Entry>) -> Vec<String> {
    let Some(entry) = entry else {
        return Vec::new();
    };
    let value = entry_value(entry);
    let items: Vec<&str> = if let Some(inner) = value.strip_prefix('[') {
        inner
            .strip_suffix(']')
            .unwrap_or(inner)
            .split(',')
            .collect()
    } else if !value.is_empty() {
        value.split(',').collect()
    } else {
        entry.lines[1..]
            .iter()
            .map(|line| list_item(line).unwrap_or(""))
            .collect()
    };
    items
        .into_iter()
        .map(unquote)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `readMemory`.
fn read_memory(entry: Option<&Entry>) -> Option<String> {
    let value = unquote(entry_value(entry?));
    MEMORY_SCOPES.contains(&value).then(|| value.to_owned())
}

/// `body.replace(SKILLS_BLOCK, "\n")`, where `SKILLS_BLOCK` is
/// `/\n*<!-- organon:skills -->[\s\S]*?<!-- \/organon:skills -->\n*/g`.
fn drop_skills_blocks(body: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    while let Some(found) = body[at..].find(SKILLS_START) {
        let start = at + found;
        let Some(end) = body[start + SKILLS_START.len()..].find(SKILLS_END) else {
            break;
        };
        let end = start + SKILLS_START.len() + end + SKILLS_END.len();
        let lead = body[at..start].len() - body[at..start].trim_end_matches('\n').len();
        let trail = body[end..].len() - body[end..].trim_start_matches('\n').len();
        out.push_str(&body[at..start - lead]);
        out.push('\n');
        at = end + trail;
    }
    out.push_str(&body[at..]);
    out
}

/// `parseRoleFile`.
fn parse_role_file(text: &str) -> Parsed {
    let normalized = text.replace("\r\n", "\n");
    let mut entries = Vec::new();
    let mut body = normalized.clone();
    if normalized.starts_with("---\n") {
        let lines: Vec<&str> = normalized.split('\n').collect();
        if let Some(end) = lines
            .iter()
            .skip(1)
            .position(|l| *l == "---")
            .map(|i| i + 1)
        {
            entries = parse_entries(&lines[1..end]);
            body = lines[end + 1..].join("\n");
        }
    }
    let by_key = |key: &str| entries.iter().find(|e| e.key.as_deref() == Some(key));
    let skills = read_skills(by_key("skills"));
    let memory = read_memory(by_key("memory"));
    Parsed {
        persona: js::trim(&drop_skills_blocks(&body)).to_owned(),
        skills,
        memory,
        entries,
    }
}

/// `skillsSection`.
fn skills_section(skills: &[String]) -> String {
    let names = skills
        .iter()
        .map(|s| format!("`{s}`"))
        .collect::<Vec<_>>()
        .join(", ");
    [
        SKILLS_START.to_owned(),
        "## Skills".into(),
        String::new(),
        format!(
            "At the start of a session, load each of these skills with the Skill tool: {names}. Follow a skill whenever the work in front of you is what it covers."
        ),
        SKILLS_END.to_owned(),
    ]
    .join("\n")
}

/// `renderRoleFile`: other frontmatter keys kept; `skills` and `memory` replaced in place or
/// appended.
fn render_role_file(entries: &[Entry], fields: &Fields) -> String {
    let skills_entry = (!fields.skills.is_empty()).then(|| Entry {
        key: Some("skills".into()),
        lines: std::iter::once("skills:".to_owned())
            .chain(fields.skills.iter().map(|s| format!("  - {s}")))
            .collect(),
    });
    let memory_entry = fields.memory.as_ref().map(|m| Entry {
        key: Some("memory".into()),
        lines: vec![format!("memory: {m}")],
    });
    let mut next: Vec<&Entry> = Vec::new();
    let (mut placed_skills, mut placed_memory) = (false, false);
    for entry in entries {
        match entry.key.as_deref() {
            Some("skills") => {
                if let (Some(s), false) = (&skills_entry, placed_skills) {
                    next.push(s);
                }
                placed_skills = true;
            }
            Some("memory") => {
                if let (Some(m), false) = (&memory_entry, placed_memory) {
                    next.push(m);
                }
                placed_memory = true;
            }
            _ => next.push(entry),
        }
    }
    if let (Some(s), false) = (&skills_entry, placed_skills) {
        next.push(s);
    }
    if let (Some(m), false) = (&memory_entry, placed_memory) {
        next.push(m);
    }
    let frontmatter = next
        .iter()
        .flat_map(|e| e.lines.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    let mut sections = vec![js::trim(&fields.persona).to_owned()];
    if !fields.skills.is_empty() {
        sections.push(skills_section(&fields.skills));
    }
    format!("---\n{frontmatter}\n---\n\n{}\n", sections.join("\n\n"))
}

/// `baseEntries`.
fn base_entries(name: &str, description: &str, color: Option<&str>) -> Vec<Entry> {
    let mut entries = vec![
        Entry {
            key: Some("name".into()),
            lines: vec![format!("name: {name}")],
        },
        Entry {
            key: Some("description".into()),
            lines: vec![format!("description: {description}")],
        },
    ];
    if let Some(color) = color.filter(|c| !c.is_empty()) {
        entries.push(Entry {
            key: Some("color".into()),
            lines: vec![format!("color: {color}")],
        });
    }
    entries
}

static NOT_LABEL: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N} ._-]").ok());

/// `plainLabel`: a label safe inside a plain YAML scalar.
fn plain_label(label: &str) -> Option<String> {
    let spaced = NOT_LABEL.as_ref()?.replace_all(label, " ");
    // After the line above the only whitespace left is the plain space.
    let mut out = String::new();
    for c in spaced.chars() {
        if !(c == ' ' && out.ends_with(' ')) {
            out.push(c);
        }
    }
    Some(js::trim(&out).to_owned())
}

// ── Files ────────────────────────────────────────────────────────────

/// `claudeConfigDir()`: `CLAUDE_CONFIG_DIR`, else `$HOME/.claude`.
/// Only an absolute one: a relative one resolves against each process's working folder.
pub(super) fn config_dir(ctx: &Ctx) -> Option<String> {
    ctx.claude_config_dir()
        .filter(|dir| node_path::is_absolute(dir))
}

fn agent_path(dir: &str, name: &str) -> String {
    node_path::join(&[dir, "agents", &format!("{name}.md")])
}

fn settings_path(dir: &str, name: &str) -> String {
    node_path::join(&[dir, "roles", &format!("{name}.settings.json")])
}

/// `readText`: `None` for a missing file, `Err` for any other failure (the original throws).
fn read_text(path: &str) -> Result<Option<String>, ()> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(()),
    }
}

/// `writeTextAtomic`: a temporary file beside it, mode 0644 under the umask, then a rename.
pub(super) fn write_text_atomic(path: &str, text: &str) -> Result<(), ()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let target = Path::new(path);
    let dir = target.parent().ok_or(())?;
    std::fs::create_dir_all(dir).map_err(|_| ())?;
    let name = target.file_name().ok_or(())?.to_string_lossy();
    let temp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o644)
        .open(&temp)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            // Flushed before the rename, so a power loss cannot leave an empty file in its place.
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&temp, target));
    if written.is_err() {
        // The original then leaves its own temporary file; this one would be one more.
        let _ = std::fs::remove_file(&temp);
    }
    written.map_err(|_| ())
}

fn new_role_settings_text() -> String {
    "{\n  \"permissions\": {}\n}\n".to_owned()
}

/// `ensureClaudeRoleFiles`: the files `claude --agent <name> --settings <rules>` needs, written
/// only when missing.
pub(super) fn ensure_role_files(dir: &str, name: &str, label: &str) -> Result<(), ()> {
    // `assertRoleName`: a key edited into the database by hand is the original's to refuse.
    if !is_role_name(name) {
        return Err(());
    }
    let agent = agent_path(dir, name);
    let rules = settings_path(dir, name);
    let default = shipped(name);
    if read_text(&agent)?.is_none() {
        let text = match default {
            Some(role) => role.file_text.clone(),
            None => {
                let label = plain_label(label).ok_or(())?;
                render_role_file(
                    &base_entries(
                        name,
                        &format!(
                            "Organon role agent \"{label}\". Started by the owner with `claude --agent {name}` from Organon; do not delegate to it from other sessions."
                        ),
                        None,
                    ),
                    &Fields {
                        persona: String::new(),
                        skills: Vec::new(),
                        memory: Some("local".into()),
                    },
                )
            }
        };
        write_text_atomic(&agent, &text)?;
    }
    if read_text(&rules)?.is_none() {
        let text = default.map_or_else(new_role_settings_text, |r| r.settings_text.clone());
        write_text_atomic(&rules, &text)?;
    }
    Ok(())
}

/// `readClaudeRole`.
fn read_role(dir: &str, name: &str) -> Result<Value, ()> {
    let path = agent_path(dir, name);
    let default = shipped(name);
    let rules_path = default.map(|_| settings_path(dir, name));
    let Some(text) = read_text(&path)? else {
        let (persona, skills, memory) = match default {
            Some(role) => (
                role.persona.clone(),
                role.skills.clone(),
                Some(role.memory.clone()),
            ),
            None => (String::new(), Vec::new(), None),
        };
        return Ok(json!({
            "name": name, "persona": persona, "skills": skills, "memory": memory,
            "exists": false, "hasDefault": default.is_some(), "customized": false,
            "agentPath": path, "settingsPath": rules_path,
        }));
    };
    let parsed = parse_role_file(&text);
    let customized = match (default, &rules_path) {
        (Some(role), Some(rules_path)) => {
            let rules = read_text(rules_path)?;
            text.replace("\r\n", "\n") != role.file_text
                || rules.as_deref() != Some(role.settings_text.as_str())
        }
        _ => false,
    };
    Ok(json!({
        "name": name, "persona": parsed.persona, "skills": parsed.skills,
        "memory": parsed.memory, "exists": true, "hasDefault": default.is_some(),
        "customized": customized, "agentPath": path, "settingsPath": rules_path,
    }))
}

/// `saveClaudeRole`: persona, skills and memory saved; other frontmatter keys kept.
fn save_role(dir: &str, name: &str, fields: &Fields) -> Result<Value, ()> {
    // The read after the write also reads a shipped role's rules file. Fail before writing,
    // so a call handed back finds the file as it was.
    if shipped(name).is_some() {
        read_text(&settings_path(dir, name))?;
    }
    let path = agent_path(dir, name);
    let entries = read_text(&path)?
        .map(|text| parse_role_file(&text).entries)
        .filter(|entries| !entries.is_empty())
        .unwrap_or_else(|| match shipped(name) {
            Some(role) => base_entries(name, &role.description, Some(&role.color)),
            None => base_entries(
                name,
                &format!(
                    "Organon role agent \"{name}\". Started by the owner with `claude --agent {name}` from Organon; do not delegate to it from other sessions."
                ),
                None,
            ),
        });
    write_text_atomic(&path, &render_role_file(&entries, fields))?;
    read_role(dir, name)
}

/// `resetClaudeRole`: the shipped agent and rules files back.
fn reset_role(dir: &str, name: &str) -> Result<Value, ()> {
    let role = shipped(name).ok_or(())?;
    write_text_atomic(&agent_path(dir, name), &role.file_text)?;
    write_text_atomic(&settings_path(dir, name), &role.settings_text)?;
    read_role(dir, name)
}

// ── Skills ───────────────────────────────────────────────────────────

/// `skillDirs`: the entries of `root` with a `SKILL.md`, in the order the folder lists them.
/// `Err` where the original throws: a `SKILL.md` that fails to read for any reason but its
/// absence (a plain file among the folders gives `ENOTDIR`).
fn skill_dirs(root: &str) -> Result<Vec<String>, ()> {
    let Ok(list) = std::fs::read_dir(root) else {
        return Ok(Vec::new());
    };
    let mut found = Vec::new();
    for entry in list {
        let entry = entry.map_err(|_| ())?;
        let name = entry.file_name().into_string().map_err(|_| ())?;
        if read_text(&node_path::join(&[root, &name, "SKILL.md"]))?.is_some() {
            found.push(name);
        }
    }
    Ok(found)
}

/// `readJson`: a file that cannot be read is `null`. A file serde cannot parse is `Err`:
/// `JSON.parse` takes some text serde refuses (an escaped lone surrogate, `1e400`, deep
/// nesting), so that one is left to the original.
fn read_json(path: &str) -> Result<Value, ()> {
    match read_text(path).ok().flatten() {
        None => Ok(Value::Null),
        Some(text) => serde_json::from_str(&text).map_err(|_| ()),
    }
}

/// `listClaudeSkills`: user skills, then the skills of enabled plugins, by `localeCompare`.
fn list_skills(dir: &str) -> Result<Value, ()> {
    let mut skills: Vec<(String, &str)> = skill_dirs(&node_path::join(&[dir, "skills"]))?
        .into_iter()
        .map(|name| (name, "user"))
        .collect();
    let settings = read_json(&node_path::join(&[dir, "settings.json"]))?;
    let installed = read_json(&node_path::join(&[
        dir,
        "plugins",
        "installed_plugins.json",
    ]))?;
    // `Object.entries` of anything but an object or nothing is the original's to answer.
    let plugins = match installed.get("plugins") {
        None | Some(Value::Null) => None,
        Some(Value::Object(map)) => Some(map),
        Some(_) => return Err(()),
    };
    if let Some(plugins) = plugins {
        for (id, installs) in js::property_order(plugins.clone()) {
            if settings["enabledPlugins"][&id] != json!(true) {
                continue;
            }
            // `installs[0]?.installPath`: an array's first item, or an object's key "0".
            let install = match &installs {
                Value::Array(items) => items.first().cloned(),
                Value::Object(map) => map.get("0").cloned(),
                // `null[0]` throws there.
                Value::Null => return Err(()),
                _ => None,
            };
            let path = match install.as_ref().and_then(|i| i.get("installPath")) {
                None | Some(Value::Null | Value::Bool(false)) => continue,
                // `0` is falsy too.
                Some(Value::Number(n)) if n.as_f64() == Some(0.0) => continue,
                Some(Value::String(p)) if p.is_empty() => continue,
                // A relative path resolves against the original's working folder.
                Some(Value::String(p)) if node_path::is_absolute(p) => p.clone(),
                Some(_) => return Err(()),
            };
            let plugin = id.split('@').next().unwrap_or_default().to_owned();
            for skill in skill_dirs(&node_path::join(&[&path, "skills"]))? {
                skills.push((format!("{plugin}:{skill}"), "plugin"));
            }
        }
    }
    skills.sort_by(|a, b| js::locale_compare(&a.0, &b.0));
    // Names `localeCompare` calls equal keep the folders' listing order there, which may differ.
    if skills
        .windows(2)
        .any(|w| w[0].0 != w[1].0 && js::locale_compare(&w[0].0, &w[1].0).is_eq())
    {
        return Err(());
    }
    Ok(Value::Array(
        skills
            .into_iter()
            .map(|(name, source)| json!({ "name": name, "source": source }))
            .collect(),
    ))
}

// ── settings.claudeRoles ─────────────────────────────────────────────

/// `ROLE_NAME_PATTERN`.
pub(super) fn is_role_name(name: &str) -> bool {
    super::agent_configs::is_role_key(name)
}

/// `SKILL_NAME_PATTERN` (`/^[A-Za-z0-9][A-Za-z0-9._:-]*$/`).
fn is_skill_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

fn name_input(call: &Call) -> Option<String> {
    let input = super::input::object(call)?;
    input
        .get("name")?
        .as_str()
        .filter(|n| is_role_name(n))
        .map(str::to_owned)
}

fn done(result: Result<Value, ()>) -> Answer {
    result.map_or(Answer::Original, |v| Answer::Value(Output::json(v)))
}

pub async fn get(ctx: Ctx, call: Call) -> Answer {
    let (Some(name), Some(dir), true) = (name_input(&call), config_dir(&ctx), ready()) else {
        return Answer::Original;
    };
    done(
        tokio::task::spawn_blocking(move || read_role(&dir, &name))
            .await
            .unwrap_or(Err(())),
    )
}

fn save_input(call: &Call) -> Option<(String, Fields)> {
    let input = super::input::object(call)?;
    let name = input
        .get("name")?
        .as_str()
        .filter(|n| is_role_name(n))?
        .to_owned();
    let persona = input.get("persona")?.as_str()?;
    if persona.chars().count() > 200_000 {
        return None;
    }
    let skills = input.get("skills")?.as_array()?;
    if skills.len() > 32 {
        return None;
    }
    let mut unique: Vec<String> = Vec::new();
    for skill in skills {
        let skill = skill.as_str().filter(|s| is_skill_name(s))?;
        if !unique.iter().any(|s| s == skill) {
            unique.push(skill.to_owned());
        }
    }
    let memory = match input.get("memory")? {
        Value::Null => None,
        Value::String(m) if MEMORY_SCOPES.contains(&m.as_str()) => Some(m.clone()),
        _ => return None,
    };
    Some((
        name,
        Fields {
            persona: persona.to_owned(),
            skills: unique,
            memory,
        },
    ))
}

pub async fn save(ctx: Ctx, call: Call) -> Answer {
    let (Some((name, fields)), Some(dir), true) = (save_input(&call), config_dir(&ctx), ready())
    else {
        return Answer::Original;
    };
    done(
        tokio::task::spawn_blocking(move || save_role(&dir, &name, &fields))
            .await
            .unwrap_or(Err(())),
    )
}

pub async fn reset(ctx: Ctx, call: Call) -> Answer {
    let (Some(name), Some(dir), true) = (name_input(&call), config_dir(&ctx), ready()) else {
        return Answer::Original;
    };
    if shipped(&name).is_none() {
        let message = format!("Role {name} has no default");
        let (shape, meta) = procedure_error("BAD_REQUEST", &message, &call.path);
        // The original reads the role first, which throws only when its file cannot be read.
        return match tokio::task::spawn_blocking(move || read_role(&dir, &name)).await {
            Ok(Ok(_)) => Answer::Error(shape, meta),
            _ => Answer::Original,
        };
    }
    done(
        tokio::task::spawn_blocking(move || {
            read_role(&dir, &name)?;
            reset_role(&dir, &name)
        })
        .await
        .unwrap_or(Err(())),
    )
}

pub async fn skills(ctx: Ctx) -> Answer {
    let Some(dir) = config_dir(&ctx) else {
        return Answer::Original;
    };
    done(
        tokio::task::spawn_blocking(move || list_skills(&dir))
            .await
            .unwrap_or(Err(())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct ParseVector {
        text: String,
        parsed: Parsed,
    }

    #[derive(Deserialize)]
    struct RenderVector {
        entries: Vec<Entry>,
        fields: Fields,
        text: String,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct NewRole {
        name: String,
        label: String,
        agent_text: String,
        settings_text: String,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Vectors {
        parse: Vec<ParseVector>,
        render: Vec<RenderVector>,
        new_roles: Vec<NewRole>,
    }

    fn vectors() -> Vectors {
        serde_json::from_str(include_str!("claude_roles.json")).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn role_files_parse_as_the_original_parses_them() {
        for v in vectors().parse {
            assert_eq!(parse_role_file(&v.text), v.parsed, "{:?}", v.text);
        }
    }

    #[test]
    fn role_files_render_as_the_original_renders_them() {
        let vectors = vectors().render;
        assert_eq!(vectors.len(), 44);
        for v in vectors {
            assert_eq!(render_role_file(&v.entries, &v.fields), v.text);
        }
    }

    #[test]
    fn the_shipped_files_render_from_their_defaults() {
        assert!(ready());
        for name in ["developer", "product", "analyst", "tester", "deployer"] {
            let role = shipped(name).unwrap_or_else(|| panic!("{name}"));
            let fields = Fields {
                persona: role.persona.clone(),
                skills: role.skills.clone(),
                memory: Some(role.memory.clone()),
            };
            let entries = base_entries(name, &role.description, Some(&role.color));
            assert_eq!(
                render_role_file(&entries, &fields),
                role.file_text,
                "{name}"
            );
        }
        assert!(shipped("nope").is_none());
    }

    #[test]
    fn new_role_files_are_written_as_the_original_writes_them() -> Result<(), ()> {
        let dir = tempfile::tempdir().map_err(|_| ())?;
        let dir = dir.path().to_string_lossy().into_owned();
        for role in vectors().new_roles {
            ensure_role_files(&dir, &role.name, &role.label)?;
            let agent = std::fs::read_to_string(agent_path(&dir, &role.name)).map_err(|_| ())?;
            let rules = std::fs::read_to_string(settings_path(&dir, &role.name)).map_err(|_| ())?;
            assert_eq!(agent, role.agent_text, "{}", role.label);
            assert_eq!(rules, role.settings_text);
        }
        // Existing files stay as they are.
        std::fs::write(agent_path(&dir, "new-role-0"), "mine").map_err(|_| ())?;
        ensure_role_files(&dir, "new-role-0", "Other")?;
        assert_eq!(
            std::fs::read_to_string(agent_path(&dir, "new-role-0"))
                .ok()
                .as_deref(),
            Some("mine")
        );
        Ok(())
    }

    #[test]
    fn a_plain_file_among_the_skills_fails_as_the_original_fails() -> Result<(), ()> {
        let dir = tempfile::tempdir().map_err(|_| ())?;
        let root = dir.path().join("skills");
        std::fs::create_dir_all(root.join("ok")).map_err(|_| ())?;
        std::fs::write(root.join("ok/SKILL.md"), "x").map_err(|_| ())?;
        std::fs::create_dir_all(root.join("empty")).map_err(|_| ())?;
        let root = root.to_string_lossy().into_owned();
        assert_eq!(skill_dirs(&root), Ok(vec!["ok".to_owned()]));
        std::fs::write(Path::new(&root).join(".DS_Store"), "x").map_err(|_| ())?;
        assert_eq!(skill_dirs(&root), Err(()));
        assert_eq!(skill_dirs("/no/such/dir"), Ok(vec![]));
        Ok(())
    }

    #[test]
    fn odd_plugin_files_go_to_the_original() -> Result<(), ()> {
        let dir = tempfile::tempdir().map_err(|_| ())?;
        let root = dir.path().to_string_lossy().into_owned();
        std::fs::create_dir_all(dir.path().join("plugins")).map_err(|_| ())?;
        std::fs::write(
            dir.path().join("settings.json"),
            r#"{"enabledPlugins":{"x@m":true}}"#,
        )
        .map_err(|_| ())?;
        let installed = dir.path().join("plugins/installed_plugins.json");
        for (text, ok) in [
            (r#"{"plugins":{"x@m":[]}}"#, true),
            (r#"{"plugins":{"x@m":null}}"#, false),
            (r#"{"plugins":["x"]}"#, false),
            (r#"{"plugins":{"x@m":[{"installPath":"rel/path"}]}}"#, false),
            (r#"{"plugins":{"x@m":[{"installPath":0}]}}"#, true),
            ("not json", false),
            (r#"{"plugins":{"x@m":[{"installPath":"\ud800"}]}}"#, false),
        ] {
            std::fs::write(&installed, text).map_err(|_| ())?;
            assert_eq!(list_skills(&root).is_ok(), ok, "{text}");
        }
        Ok(())
    }

    #[test]
    fn a_role_key_the_original_refuses_writes_nothing() -> Result<(), ()> {
        let dir = tempfile::tempdir().map_err(|_| ())?;
        let root = dir.path().to_string_lossy().into_owned();
        assert_eq!(ensure_role_files(&root, "../x", "X"), Err(()));
        assert_eq!(ensure_role_files(&root, "Ops", "X"), Err(()));
        assert!(
            std::fs::read_dir(dir.path())
                .map_err(|_| ())?
                .next()
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn labels_become_plain_yaml() {
        assert_eq!(plain_label("Ops: Lead #1").as_deref(), Some("Ops Lead 1"));
        assert_eq!(plain_label(" \u{a0}x\u{2028}y ").as_deref(), Some("x y"));
    }
}
