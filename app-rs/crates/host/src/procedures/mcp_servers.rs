//! `agentTooling.listMcpServers` (trpc/router/agent-tooling, phase 13 wave 6): every MCP server
//! set up for Claude Code or Codex that applies in a workspace's folder. It reads files only:
//! nothing is started or contacted.
//!
//! The original keeps an answer for 30 seconds; this one reads the files each time, so `refresh`
//! has nothing to do. Goes to the original: input its zod refuses, a login shell not read yet
//! (unless `ORGANON_NEXT_HOST_REST=1`, 6-5b, which waits for it), and
//! a JSON file this host cannot read as JavaScript might (it then answers for both cases).

use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use rusqlite::OptionalExtension;
use serde_json::{Map, Value, json};

use super::{Answer, Ctx, read_db};
use crate::node_path::{dirname, join};
use crate::trpc::{Call, Output};

const MAX_CONFIG_BYTES: u64 = 50 * 1024 * 1024;
/// The original read its shell at start; past this wait it answers, inside the call's 5 seconds.
const SHELL_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// JavaScript's `\s`, which takes U+FEFF and not U+0085.
const S: &str = r"[\s\x{feff}--\x{85}]";

/// A pattern whose `\s` is JavaScript's.
pub(super) fn regex(pattern: &str) -> Option<Regex> {
    Regex::new(&pattern.replace(r"\s", S)).ok()
}

struct Patterns {
    table: Regex,
    server: Regex,
    project: Regex,
    url: Regex,
    trust: Regex,
    disabled: Regex,
    gitdir: Regex,
}

static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    let text = |key: &str| regex(&format!(r#"^\s*{key}\s*=\s*(?:"([^"]*)"|'([^']*)')"#));
    Some(Patterns {
        table: regex(r"^\s*\[")?,
        server: regex(
            r#"^\s*\[\s*mcp_servers\.(?:"([^"]+)"|'([^']+)'|([A-Za-z0-9_-]+))\s*(\.[^\]]*)?\]"#,
        )?,
        project: regex(r#"^\s*\[\s*projects\.(?:"([^"]+)"|'([^']+)')\s*\]"#)?,
        url: text("url")?,
        trust: text("trust_level")?,
        disabled: regex(r"^\s*enabled\s*=\s*false(?-u:\b)")?,
        gitdir: regex(r"(?m)^gitdir:\s*(.+)$")?,
    })
});

/// The first group that matched, as the original's `match[1] ?? match[2]` picks it.
fn first_group(re: &Regex, line: &str, groups: std::ops::RangeInclusive<usize>) -> Option<String> {
    let found = re.captures(line)?;
    groups
        .filter_map(|group| found.get(group))
        .map(|text| text.as_str().to_owned())
        .next()
}

struct Found {
    name: String,
    agent: &'static str,
    scope: &'static str,
    transport: String,
    url: String,
    enabled: bool,
    config_path: String,
    untrusted: bool,
}

struct Paths {
    home: String,
    claude_state: String,
    codex_config: String,
}

fn read_text(path: &str) -> Option<String> {
    if std::fs::metadata(path).ok()?.len() > MAX_CONFIG_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// `Err` for text that is not JSON here: JavaScript reads a little more (a lone surrogate).
fn read_json(path: &str) -> Result<Map<String, Value>, ()> {
    match read_text(path).map(|text| serde_json::from_str(&text)) {
        None => Ok(Map::new()),
        Some(Ok(Value::Object(object))) => Ok(object),
        Some(Ok(_)) => Ok(Map::new()),
        Some(Err(_)) => Err(()),
    }
}

/// The folder and its parents up to the repository's top, and not the home folder itself.
fn project_dirs(worktree: &str, home: &str) -> Vec<String> {
    let mut dirs = Vec::new();
    let mut dir = worktree.to_owned();
    while dir != home {
        let top = Path::new(&join(&[&dir, ".git"])).exists();
        let parent = dirname(&dir);
        let last = top || parent == dir;
        dirs.push(std::mem::replace(&mut dir, parent));
        if last {
            break;
        }
    }
    dirs
}

fn strings(value: Option<&Value>) -> Vec<String> {
    let list = value.and_then(Value::as_array);
    list.into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

fn json_servers(
    servers: Option<&Value>,
    scope: &'static str,
    config_path: &str,
    disabled: &[String],
) -> Vec<Found> {
    let servers = servers.and_then(Value::as_object);
    servers
        .into_iter()
        .flatten()
        .filter_map(|(name, config)| {
            let config = config.as_object()?;
            let text = |key: &str| config.get(key).and_then(Value::as_str);
            let url = text("url").unwrap_or_default().to_owned();
            let fallback = if url.is_empty() { "stdio" } else { "http" };
            Some(Found {
                name: name.clone(),
                agent: "claude",
                scope,
                transport: text("type").unwrap_or(fallback).to_owned(),
                url,
                enabled: config.get("enabled") != Some(&json!(false))
                    && config.get("disabled") != Some(&json!(true))
                    && !disabled.contains(name),
                config_path: config_path.to_owned(),
                untrusted: false,
            })
        })
        .collect()
}

fn claude_servers(worktree: &str, paths: &Paths) -> Result<Vec<Found>, ()> {
    let state = read_json(&paths.claude_state)?;
    let empty = Map::new();
    let project = state
        .get("projects")
        .and_then(|projects| projects.get(worktree))
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let mut disabled = strings(project.get("disabledMcpServers"));
    let file = &paths.claude_state;
    let mut found = json_servers(state.get("mcpServers"), "user", file, &disabled);
    found.extend(json_servers(
        project.get("mcpServers"),
        "local",
        file,
        &disabled,
    ));
    disabled.extend(strings(project.get("disabledMcpjsonServers")));
    let mut seen = HashSet::new();
    for dir in project_dirs(worktree, &paths.home) {
        let file = join(&[&dir, ".mcp.json"]);
        let config = read_json(&file)?;
        let servers = json_servers(config.get("mcpServers"), "project", &file, &disabled);
        found.extend(servers.into_iter().filter(|s| seen.insert(s.name.clone())));
    }
    Ok(found)
}

fn codex_toml(re: &Patterns, content: &str, scope: &'static str, config_path: &str) -> Vec<Found> {
    let mut servers: Vec<Found> = Vec::new();
    let mut current: Option<usize> = None;
    for line in content.split('\n') {
        if re.table.is_match(line) {
            current = None;
            let table = re.server.captures(line);
            let Some(name) = first_group(&re.server, line, 1..=3) else {
                continue;
            };
            // A server's own sub-table, such as its `env`.
            if table.is_some_and(|table| table.get(4).is_some()) {
                continue;
            }
            current = servers.iter().position(|server| server.name == name);
            if current.is_none() {
                current = Some(servers.len());
                servers.push(Found {
                    name,
                    agent: "codex",
                    scope,
                    transport: "stdio".into(),
                    url: String::new(),
                    enabled: true,
                    config_path: config_path.to_owned(),
                    untrusted: false,
                });
            }
            continue;
        }
        let Some(server) = current.and_then(|index| servers.get_mut(index)) else {
            continue;
        };
        if let Some(url) = first_group(&re.url, line, 1..=2) {
            server.transport = "http".into();
            server.url = url;
        }
        if re.disabled.is_match(line) {
            server.enabled = false;
        }
    }
    servers
}

fn trusted_projects(re: &Patterns, content: &str) -> HashSet<String> {
    let mut trusted = HashSet::new();
    let mut project = None;
    for line in content.split('\n') {
        if re.table.is_match(line) {
            project = first_group(&re.project, line, 1..=2);
        } else if let Some(project) = &project
            && first_group(&re.trust, line, 1..=2).as_deref() == Some("trusted")
        {
            trusted.insert(project.clone());
        }
    }
    trusted
}

/// Codex trusts a git worktree through the repository it belongs to.
fn is_trusted(re: &Patterns, dir: &str, trusted: &HashSet<String>) -> bool {
    if trusted.contains(dir) {
        return true;
    }
    read_text(&join(&[dir, ".git"]))
        .and_then(|file| first_group(&re.gitdir, &file, 1..=1))
        .and_then(|git_dir| {
            let (repo, _) = crate::js::trim(&git_dir).split_once("/.git/worktrees/")?;
            Some(trusted.contains(repo))
        })
        .unwrap_or(false)
}

fn codex_servers(re: &Patterns, worktree: &str, paths: &Paths) -> Vec<Found> {
    let user = read_text(&paths.codex_config).unwrap_or_default();
    let mut found = codex_toml(re, &user, "user", &paths.codex_config);
    let trusted = trusted_projects(re, &user);
    let mut seen = HashSet::new();
    for dir in project_dirs(worktree, &paths.home) {
        let file = join(&[&dir, ".codex", "config.toml"]);
        let Some(content) = read_text(&file) else {
            continue;
        };
        let untrusted = !is_trusted(re, &dir, &trusted);
        for mut server in codex_toml(re, &content, "project", &file) {
            if seen.insert(server.name.clone()) {
                server.untrusted = untrusted;
                found.push(server);
            }
        }
    }
    found
}

/// `discoverMcpServers`.
fn discover(worktree: &str, agent: &str, paths: &Paths) -> Option<Vec<Value>> {
    let re = PATTERNS.as_ref()?;
    let mut found = claude_servers(worktree, paths).ok()?;
    found.extend(codex_servers(re, worktree, paths));
    let compare = crate::js::locale_compare;
    found.sort_by(|a, b| {
        compare(&a.name, &b.name)
            .then_with(|| compare(a.agent, b.agent))
            .then_with(|| compare(a.scope, b.scope))
            .then_with(|| compare(&a.config_path, &b.config_path))
    });
    let entries = found.into_iter().map(|server| {
        let state = match &server {
            s if s.agent != agent => "other-agent",
            s if s.untrusted => "untrusted",
            s if s.enabled => "available",
            _ => "disabled",
        };
        let mut entry = json!({
            "name": server.name,
            "agent": server.agent,
            "scope": server.scope,
            "transport": server.transport,
            "configPath": server.config_path,
            "state": state,
        });
        if !server.url.is_empty() {
            entry["url"] = json!(server.url);
        }
        entry
    });
    Some(entries.collect())
}

type Env = crate::git_env::Env;

/// The default accounts' folders and the login shell's environment the agent would start with.
/// With `ORGANON_NEXT_HOST_REST=1` (6-5b) it waits for the shell as the original does, inside the
/// call's time limit; a shell that could not be read leaves the original on its own environment,
/// and this host's is the same, both started by the desktop. Without it, a shell not read in
/// `SHELL_WAIT` and an account read that failed go to the original.
async fn agent_env(
    rest: bool,
    accounts: anyhow::Result<Env>,
    shell: tokio::task::JoinHandle<Option<Env>>,
    path: &str,
) -> Result<(Env, Env), Answer> {
    if !rest {
        let shell = tokio::time::timeout(SHELL_WAIT, shell).await;
        let (Ok(accounts), Ok(Ok(Some(shell)))) = (accounts, shell) else {
            return Err(Answer::Original);
        };
        return Ok((accounts, shell));
    }
    let accounts = accounts.map_err(|error| {
        let (shape, meta) =
            crate::trpc::procedure_error("INTERNAL_SERVER_ERROR", &error.to_string(), path);
        Answer::Error(shape, meta)
    })?;
    let shell = shell.await.ok().flatten();
    Ok((
        accounts,
        shell.unwrap_or_else(|| std::env::vars().collect()),
    ))
}

pub async fn list(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = super::input::object(&call) else {
        return Answer::Original;
    };
    let text = |key: &str| input.get(key).and_then(Value::as_str).map(str::to_owned);
    let (Some(workspace), Some(agent), None | Some(Value::Bool(_))) =
        (text("workspaceId"), text("agent"), input.get("refresh"))
    else {
        return Answer::Original;
    };
    let (Some(home), Some(app_home)) = (ctx.home.clone(), ctx.app_home()) else {
        return Answer::Original;
    };
    let asked = workspace.clone();
    let read = read_db(&ctx, move |conn| {
        let worktree = conn
            .query_row(
                "select worktree_path from workspaces where id = ?1",
                [&asked],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        // A config's own id, else the preset itself.
        let preset = conn
            .query_row(
                "select preset_id from host_agent_configs where id = ?1 and parent_id is null",
                [&agent],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .unwrap_or(agent);
        let accounts = crate::default_accounts::env(
            Path::new(&app_home),
            conn,
            &crate::default_accounts::Ambient::of_this_host(),
        );
        Ok((worktree, preset, accounts))
    })
    .await;
    let Some((worktree, preset, accounts)) = read else {
        return Answer::Original;
    };
    let Some(worktree) = worktree else {
        let message = format!("Workspace {workspace} not found on this host");
        return Answer::not_found(&message, &call.path);
    };
    if !matches!(preset.as_str(), "claude" | "codex") {
        return Answer::Value(Output::json(json!({ "servers": [], "supported": false })));
    }
    // The folders the agent would launch with, the default account's first.
    // Its own task, so that a shell still starting finishes for the next call.
    let shell = tokio::spawn(crate::git_env::shell_env());
    let (accounts, shell) = match agent_env(ctx.next_host_rest, accounts, shell, &call.path).await {
        Ok(both) => both,
        Err(answer) => return answer,
    };
    let folder = |key: &str| {
        let value = accounts.get(key).or_else(|| shell.get(key))?;
        let value = crate::js::trim(value);
        (!value.is_empty()).then(|| value.to_owned())
    };
    let paths = Paths {
        claude_state: join(&[
            folder("CLAUDE_CONFIG_DIR").as_deref().unwrap_or(&home),
            ".claude.json",
        ]),
        codex_config: join(&[
            &folder("CODEX_HOME").unwrap_or_else(|| join(&[&home, ".codex"])),
            "config.toml",
        ]),
        home,
    };
    let found = tokio::task::spawn_blocking(move || discover(&worktree, &preset, &paths)).await;
    match found {
        Ok(Some(servers)) => Answer::Value(Output::json(
            json!({ "servers": servers, "supported": true }),
        )),
        _ => Answer::Original,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell_after(wait: std::time::Duration) -> tokio::task::JoinHandle<Option<Env>> {
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            Some(Env::from([("CODEX_HOME".into(), "/shell/codex".into())]))
        })
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_shell_goes_to_the_original_unless_the_host_answers_the_rest() {
        let slow = SHELL_WAIT * 2;
        let path = "agentTooling.listMcpServers";
        let off = agent_env(false, Ok(Env::new()), shell_after(slow), path).await;
        assert!(matches!(off, Err(Answer::Original)));
        let (_, shell) = agent_env(true, Ok(Env::new()), shell_after(slow), path)
            .await
            .unwrap_or_else(|_| panic!("waits for the shell"));
        assert_eq!(
            shell.get("CODEX_HOME").map(String::as_str),
            Some("/shell/codex")
        );
        let unread = tokio::spawn(async { None });
        let (_, shell) = agent_env(true, Ok(Env::new()), unread, path)
            .await
            .unwrap_or_else(|_| panic!("its own environment"));
        assert_eq!(shell, std::env::vars().collect::<Env>());
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_read_that_failed_is_an_error_when_the_host_answers_the_rest() {
        let path = "agentTooling.listMcpServers";
        let failed = || Err(anyhow::anyhow!("no such table: host_settings"));
        let off = agent_env(false, failed(), shell_after(SHELL_WAIT / 2), path).await;
        assert!(matches!(off, Err(Answer::Original)));
        match agent_env(true, failed(), shell_after(SHELL_WAIT / 2), path).await {
            Err(Answer::Error(shape, _)) => {
                assert_eq!(shape["message"], "no such table: host_settings");
                assert_eq!(shape["data"]["code"], "INTERNAL_SERVER_ERROR");
            }
            _ => panic!("an error"),
        }
    }

    fn write(path: &Path, text: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(path.parent().unwrap_or(path))?;
        std::fs::write(path, text)
    }

    #[test]
    fn servers_are_found_as_discover_mcp_servers_finds_them() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path().to_string_lossy().into_owned();
        let repo = format!("{home}/code/repo");
        let worktree = format!("{repo}/packages/web");
        let at = |path: &str| dir.path().join(path);
        write(
            &at(".claude.json"),
            &json!({
                "mcpServers": { "mine": { "command": "x" }, "off": { "url": "https://off", "disabled": true }, "odd": 5 },
                "projects": { &worktree: {
                    "mcpServers": { "here": { "type": "sse", "url": "https://here" } },
                    "disabledMcpServers": ["here"], "disabledMcpjsonServers": ["shared"],
                } },
            })
            .to_string(),
        )?;
        write(
            &at("code/repo/.mcp.json"),
            r#"{"mcpServers":{"shared":{"command":"x"},"near":{"command":"far"}}}"#,
        )?;
        write(
            &at("code/repo/packages/web/.mcp.json"),
            r#"{"mcpServers":{"near":{"url":"https://near"}}}"#,
        )?;
        // Above the repository: not read.
        write(&at("code/.mcp.json"), r#"{"mcpServers":{"above":{}}}"#)?;
        write(&at("code/repo/.git"), "gitdir: /main/.git/worktrees/repo\n")?;
        write(
            &at(".codex/config.toml"),
            "\u{feff}[mcp_servers.docs]\r\nurl = 'https://docs'\r\n[mcp_servers.docs.env]\nurl = \"no\"\n[mcp_servers.\"two words\"]\nenabled = false\n[projects.\"/main\"]\ntrust_level = \"trusted\"\n",
        )?;
        write(
            &at("code/repo/.codex/config.toml"),
            "[mcp_servers.repo]\ncommand = 'x'\n",
        )?;
        write(
            &at("code/repo/packages/web/.codex/config.toml"),
            "[mcp_servers.web]\n",
        )?;
        let paths = Paths {
            claude_state: format!("{home}/.claude.json"),
            codex_config: format!("{home}/.codex/config.toml"),
            home,
        };
        let summary = |agent: &str| -> Vec<String> {
            let found = discover(&worktree, agent, &paths).unwrap_or_default();
            let text = |v: &Value, key: &str| v[key].as_str().unwrap_or("-").to_owned();
            found
                .iter()
                .map(|s| ["name", "scope", "transport", "url", "state"].map(|key| text(s, key)))
                .map(|fields| fields.join(" "))
                .collect()
        };
        assert_eq!(
            summary("claude"),
            [
                "docs user http https://docs other-agent",
                "here local sse https://here disabled",
                "mine user stdio - available",
                "near project http https://near available",
                "off user http https://off disabled",
                "repo project stdio - other-agent",
                "shared project stdio - disabled",
                "two words user stdio - other-agent",
                "web project stdio - other-agent",
            ]
        );
        // The worktree's repository is trusted; the folder inside it is not named.
        let codex = summary("codex");
        assert!(codex.contains(&"repo project stdio - available".to_owned()));
        assert!(codex.contains(&"web project stdio - untrusted".to_owned()));
        assert!(codex.contains(&"two words user stdio - disabled".to_owned()));
        write(&at("code/repo/.mcp.json"), "{oops")?;
        assert!(discover(&worktree, "claude", &paths).is_none());
        Ok(())
    }
}
