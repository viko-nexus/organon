//! `seedAgentFolderTrust` (workspace-creation/shared/seed-agent-trust.ts): a session folder this
//! host scaffolded is trusted in the launching agent's own trust store, so its first start skips
//! the "do you trust this folder?" dialog. Claude's `projects[<path>].hasTrustDialogAccepted`,
//! Codex's `trust_level = "trusted"` and Antigravity's `trustedWorkspaces`. Best-effort: a failed
//! seed only means the dialog shows once.

use std::path::Path;

use serde_json::{Map, Value, json};

use super::{Ctx, read_db};
use crate::terminal_agents::persistence::AgentConfig;

#[derive(Debug, PartialEq)]
enum Family {
    Claude,
    Codex,
    Agy,
}

/// `resolveTrustFamily`: from the preset, or the executable a custom agent runs.
fn family(config: &AgentConfig) -> Option<Family> {
    let token = crate::js::trim(&config.command)
        .split(crate::js::is_space)
        .next()
        .unwrap_or_default();
    let executable = token.rsplit(['\\', '/']).next().unwrap_or_default();
    let executable = executable.to_lowercase();
    let executable = executable.strip_suffix(".exe").unwrap_or(&executable);
    let is = |name: &str| config.preset_id == name || executable == name;
    if is("claude") {
        Some(Family::Claude)
    } else if is("codex") {
        Some(Family::Codex)
    } else if is("agy") {
        Some(Family::Agy)
    } else {
        None
    }
}

/// `seedAgentFolderTrust` for a session workspace's folder.
pub(super) async fn seed(ctx: &Ctx, folder: &str, config: &AgentConfig) {
    let Some(family) = family(config) else {
        return;
    };
    if ctx.home.is_none() {
        eprintln!("[agents.run] failed to pre-trust session folder '{folder}': no home folder");
        return;
    }
    // `{...resolveDefaultAccountEnv(db, family), ...config.env}`; a failed read seeds nothing.
    let accounts = match ctx.app_home() {
        Some(app_home) => {
            let ambient = ctx.ambient();
            let read = read_db(ctx, move |conn| {
                Ok(
                    crate::default_accounts::env(Path::new(&app_home), conn, &ambient)
                        .map_err(|error| format!("{error:#}")),
                )
            })
            .await
            .unwrap_or_else(|| Err("the host database is not readable".into()));
            match read {
                Ok(accounts) => accounts,
                Err(error) => {
                    eprintln!(
                        "[agents.run] failed to pre-trust session folder '{folder}': {error}"
                    );
                    return;
                }
            }
        }
        None => Default::default(),
    };
    let env = |key: &str| {
        config
            .env_value(key)
            .or_else(|| accounts.get(key).map(String::as_str))
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    };
    let home = ctx.home.clone().unwrap_or_default();
    let file = match family {
        Family::Agy => {
            crate::node_path::join(&[&home, ".gemini", "antigravity-cli", "settings.json"])
        }
        Family::Claude => match env("CLAUDE_CONFIG_DIR") {
            Some(dir) => crate::node_path::join(&[&dir, ".claude.json"]),
            None => crate::node_path::join(&[&home, ".claude.json"]),
        },
        Family::Codex => {
            let codex =
                env("CODEX_HOME").unwrap_or_else(|| crate::node_path::join(&[&home, ".codex"]));
            crate::node_path::join(&[&codex, "config.toml"])
        }
    };
    let folder = folder.to_owned();
    let seeded = tokio::task::spawn_blocking(move || {
        let normalized = std::fs::canonicalize(&folder)
            .map(|p| p.to_string_lossy().into_owned())
            .ok()
            .or_else(|| crate::node_path::resolve(&[&folder]))
            .unwrap_or(folder.clone());
        let file = Path::new(&file);
        match family {
            Family::Claude => seed_claude(file, &normalized),
            Family::Codex => seed_codex(file, &normalized),
            Family::Agy => seed_agy(file, &normalized),
        }
        .map_err(|error| (folder, error))
    })
    .await;
    if let Ok(Err((folder, error))) = seeded {
        eprintln!(
            "[agents.run] failed to pre-trust session folder '{folder}' for agent '{}': {error}",
            config.preset_id
        );
    }
}

/// The store's JSON object; `None` when there is none and its folder is missing too (the agent
/// was never set up, and its own onboarding asks).
fn read_object(file: &Path) -> Result<Option<Map<String, Value>>, String> {
    match std::fs::read_to_string(file) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(Value::Object(state)) => Ok(Some(state)),
            Ok(_) => Err("not a JSON object".into()),
            Err(e) => Err(e.to_string()),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Ok(file.parent().is_some_and(Path::exists).then(Map::new))
        }
        Err(e) => Err(e.to_string()),
    }
}

/// `seedClaudeFolderTrust`: `false` is Claude's scaffold value, not a decline, so it becomes true.
fn seed_claude(file: &Path, folder: &str) -> Result<(), String> {
    let Some(mut state) = read_object(file)? else {
        return Ok(());
    };
    let mut projects = match state.get("projects") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(projects)) => projects.clone(),
        Some(_) => return Err("projects is not an object".into()),
    };
    let mut entry = match projects.get(folder) {
        Some(Value::Object(entry)) if entry.get("hasTrustDialogAccepted") == Some(&json!(true)) => {
            return Ok(());
        }
        Some(Value::Object(entry)) => entry.clone(),
        _ => Map::new(),
    };
    entry.insert("hasTrustDialogAccepted".into(), json!(true));
    projects.insert(folder.into(), Value::Object(entry));
    state.insert("projects".into(), Value::Object(projects));
    write_atomically(file, &crate::js::stringify_pretty(&Value::Object(state)))
}

/// `seedAgyFolderTrust`.
fn seed_agy(file: &Path, folder: &str) -> Result<(), String> {
    let Some(mut settings) = read_object(file)? else {
        return Ok(());
    };
    let mut trusted = match settings.get("trustedWorkspaces") {
        Some(Value::Array(list)) => list.clone(),
        _ => Vec::new(),
    };
    if trusted.contains(&json!(folder)) {
        return Ok(());
    }
    trusted.push(json!(folder));
    settings.insert("trustedWorkspaces".into(), Value::Array(trusted));
    write_atomically(file, &crate::js::stringify_pretty(&Value::Object(settings)))
}

/// `codexProjectEntryExists`: any `projects` entry for the folder, in either TOML string style or
/// as a dotted key. A second table for the same path would make the whole file unreadable.
fn codex_entry_exists(content: &str, folder: &str) -> bool {
    static ENTRY: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"^\s*\[?\s*projects\s*\.\s*(?:"((?:[^"\\]|\\.)*)"|'([^']*)')\s*[\].]"#)
            .ok()
    });
    let Some(entry) = ENTRY.as_ref() else {
        return true;
    };
    content.split('\n').any(|line| {
        let line = line.strip_suffix('\r').unwrap_or(line);
        entry.captures(line).is_some_and(|found| {
            let key = match (found.get(1), found.get(2)) {
                (Some(double), _) => {
                    let mut key = String::new();
                    let mut chars = double.as_str().chars();
                    while let Some(c) = chars.next() {
                        match (c, chars.clone().next()) {
                            ('\\', Some(next @ ('"' | '\\'))) => {
                                key.push(next);
                                chars.next();
                            }
                            _ => key.push(c),
                        }
                    }
                    key
                }
                (None, Some(single)) => single.as_str().to_owned(),
                (None, None) => return false,
            };
            key == folder
        })
    })
}

/// `seedCodexFolderTrust`: an entry already there, even an explicit "untrusted", is left alone.
fn seed_codex(file: &Path, folder: &str) -> Result<(), String> {
    let content = match std::fs::read_to_string(file) {
        Ok(content) if codex_entry_exists(&content, folder) => return Ok(()),
        Ok(content) => content,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if !file.parent().is_some_and(Path::exists) {
                return Ok(());
            }
            String::new()
        }
        Err(e) => return Err(e.to_string()),
    };
    let escaped = folder.replace('\\', "\\\\").replace('"', "\\\"");
    let block = format!("[projects.\"{escaped}\"]\ntrust_level = \"trusted\"\n");
    let next = if content.is_empty() {
        block
    } else {
        format!("{}\n\n{block}", content.trim_end_matches('\n'))
    };
    write_atomically(file, &next)
}

/// `atomicWrite`: a write beside the store and a rename, through a symlink to its target, keeping
/// the store's mode (a new one is owner-only).
fn write_atomically(file: &Path, content: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let target = match std::fs::canonicalize(file) {
        Ok(target) => target,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound || e.raw_os_error() == Some(62) => {
            file.to_path_buf()
        }
        Err(e) => return Err(e.to_string()),
    };
    let mode = std::fs::metadata(&target).map_or(0o600, |m| m.permissions().mode() & 0o777);
    let dir = target.parent().ok_or("no folder")?;
    let tmp = tempfile::Builder::new()
        .prefix(".organon-trust-")
        .tempdir_in(dir)
        .map_err(|e| e.to_string())?;
    let next = tmp.path().join("next");
    std::fs::write(&next, content).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&next, std::fs::Permissions::from_mode(mode))
        .map_err(|e| e.to_string())?;
    std::fs::rename(&next, &target).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(preset: &str, command: &str) -> AgentConfig {
        AgentConfig {
            id: "c".into(),
            preset_id: preset.into(),
            label: "L".into(),
            command: command.into(),
            args: Vec::new(),
            prompt_transport: "argv".into(),
            prompt_args: Vec::new(),
            resume_args: Vec::new(),
            fork_args: Vec::new(),
            env: Vec::new(),
        }
    }

    #[test]
    fn the_family_comes_from_the_preset_or_the_executable() {
        assert_eq!(family(&config("claude", "x")), Some(Family::Claude));
        assert_eq!(
            family(&config("custom-1", " /opt/Codex.EXE --x")),
            Some(Family::Codex)
        );
        assert_eq!(family(&config("agy", "agy")), Some(Family::Agy));
        assert_eq!(family(&config("opencode", "opencode")), None);
    }

    #[test]
    fn claude_trust_is_merged_and_false_becomes_true() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(".claude.json");
        std::fs::write(
            &file,
            r#"{"a":1,"projects":{"/s":{"x":2,"hasTrustDialogAccepted":false}}}"#,
        )
        .unwrap();
        seed_claude(&file, "/s").unwrap();
        seed_claude(&file, "/t").unwrap();
        let state: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(
            state,
            json!({"a":1,"projects":{"/s":{"x":2,"hasTrustDialogAccepted":true},
                "/t":{"hasTrustDialogAccepted":true}}})
        );
        assert!(seed_claude(&dir.path().join("bad.json"), "/s").is_ok());
        std::fs::write(dir.path().join("bad.json"), "{").unwrap();
        assert!(
            seed_claude(&dir.path().join("bad.json"), "/s").is_err(),
            "not clobbered"
        );
        assert!(seed_claude(&dir.path().join("none/.claude.json"), "/s").is_ok());
        assert!(
            !dir.path().join("none").exists(),
            "a login never set up is left alone"
        );
    }

    #[test]
    fn codex_trust_is_appended_once_and_an_explicit_entry_kept() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        std::fs::write(&file, "model = \"x\"\n\n\n").unwrap();
        seed_codex(&file, "/s \"q\"").unwrap();
        seed_codex(&file, "/s \"q\"").unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "model = \"x\"\n\n[projects.\"/s \\\"q\\\"\"]\ntrust_level = \"trusted\"\n"
        );
        std::fs::write(&file, "projects.'/u'.trust_level = \"untrusted\"\n").unwrap();
        seed_codex(&file, "/u").unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "projects.'/u'.trust_level = \"untrusted\"\n"
        );
    }

    #[test]
    fn agy_trust_is_listed_once_and_the_mode_kept() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        std::fs::write(&file, r#"{"theme":"dark"}"#).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
        seed_agy(&file, "/s").unwrap();
        seed_agy(&file, "/s").unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "{\n  \"theme\": \"dark\",\n  \"trustedWorkspaces\": [\n    \"/s\"\n  ]\n}"
        );
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640);
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(left.len(), 1, "no temporary folder is left");
    }
}
