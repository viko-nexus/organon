//! `organon skills` (commands/skills/, lib/skill-library.ts) and the `listSkills` of
//! agent-setup it reads.

use std::path::{Component, Path, PathBuf};

use organon_host_client::CliError;
use organon_host_client::trpc::Client;
use regex::Regex;
use serde_json::{Value, json};

use super::panes::interpolate;
use super::target::{self, text};
use crate::output::{Outcome, table, truthy};
use crate::parse::Invocation;
use crate::spec::{Cmd, Opt};
use crate::{Env, Failure};

fn revision() -> Opt {
    Opt::number("revision")
        .int()
        .min(1.0)
        .desc("Revision (default: the latest)")
}

/// `agentOption`: the agent this chat runs as, unless another is named.
fn agent() -> Opt {
    Opt::string("agent")
        .env("ORGANON_AGENT_PROFILE_ID")
        .desc("Agent ID (default: the agent this chat runs as)")
}

pub fn specs() -> Vec<Cmd> {
    vec![
        Cmd::group(
            "library",
            "Skills kept on this machine for any agent, with every revision",
            vec![
                Cmd::command(
                    "add",
                    "Give an agent a skill of the library, or another revision of it",
                )
                .opt(Opt::string("name").required().desc("Skill name"))
                .opt(revision())
                .opt(agent()),
                Cmd::command(
                    "list",
                    "List the skills in the library, with the latest revision of each",
                ),
                Cmd::command(
                    "read",
                    "Read a skill of the library: its folder, instructions, files and revisions",
                )
                .opt(Opt::string("name").required().desc("Skill name"))
                .opt(revision()),
                Cmd::command(
                    "save",
                    "Save a folder with a SKILL.md as a new skill, or as the next revision of one, and give it to the agent",
                )
                .opt(Opt::string("path").required().desc("Folder with the SKILL.md"))
                .opt(
                    Opt::number("revise")
                        .int()
                        .min(1.0)
                        .desc("Revision this one is based on; leave out for a new skill"),
                )
                .opt(agent()),
            ],
        ),
        Cmd::command(
            "list",
            "List skills installed from plugins, with the path of each",
        )
        .opt(Opt::boolean("paths").desc("Print only the paths, one per line")),
    ]
}

/// `skillsRoot()`.
fn skills_root(env: &Env) -> PathBuf {
    Path::new(env.get("HOME").unwrap_or_default()).join(".agents/skills")
}

/// `readInstalledPlugins`: a missing ledger is empty, an unreadable one an error.
fn installed_plugins(env: &Env) -> Result<Vec<Value>, CliError> {
    let file = env.app_home().join("plugins/installed_plugins.json");
    let shown = file.display();
    let Ok(raw) = std::fs::read_to_string(&file) else {
        return Ok(Vec::new());
    };
    let ledger: Value = serde_json::from_str(&raw).map_err(|e| {
        CliError::new(
            format!("{shown} is not readable JSON, so it cannot be safely rewritten: {e}"),
            None,
        )
    })?;
    let Some(plugins) = ledger.get("plugins").and_then(Value::as_array) else {
        return Err(CliError::new(
            format!("{shown} has no plugins list, so it cannot be safely rewritten."),
            None,
        ));
    };
    if let Some(malformed) = plugins.iter().find(|p| !p["name"].is_string()) {
        return Err(CliError::new(
            format!(
                "{shown} has an entry with no name ({}), so it cannot be safely rewritten.",
                crate::output::stringify(malformed)
            ),
            None,
        ));
    }
    Ok(plugins.clone())
}

/// `listSkills`: the skill folders a plugin owns (the longest plugin name that prefixes them),
/// by folder name.
fn list_skills(env: &Env) -> Result<Vec<Value>, CliError> {
    let root = skills_root(env);
    let mut installed = installed_plugins(env)?;
    installed.sort_by_key(|p| {
        std::cmp::Reverse(crate::output::js_len(text(p, "name").unwrap_or_default()))
    });
    let description = Regex::new(r"(?m)^description:\s*(.+)$").unwrap();
    let mut entries = Vec::new();
    let mut directories: Vec<String> = std::fs::read_dir(&root)
        .map(|dir| {
            dir.flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    directories.sort();
    for directory in directories {
        let Some(owner) = installed
            .iter()
            .find(|p| directory.starts_with(&format!("{}-", text(p, "name").unwrap_or_default())))
        else {
            continue;
        };
        let name = text(owner, "name").unwrap_or_default();
        let dir = root.join(&directory);
        let Ok(contents) = std::fs::read_to_string(dir.join("SKILL.md")) else {
            continue;
        };
        let described = description
            .captures(&contents)
            .map(|c| c[1].trim().to_owned())
            .unwrap_or_default();
        entries.push(json!({
            "directory": directory,
            "plugin": name,
            "skill": directory[name.len() + 1..],
            "marketplace": owner.get("marketplace"),
            "path": dir.to_string_lossy(),
            "description": described,
        }));
    }
    entries.sort_by(|a, b| {
        super::projects::locale_compare(
            text(a, "directory").unwrap_or_default(),
            text(b, "directory").unwrap_or_default(),
        )
    });
    Ok(entries)
}

fn list(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let skills = list_skills(env)?;
    let data = if invocation.boolean("paths").unwrap_or(false) {
        Value::Array(skills.iter().map(|s| s["path"].clone()).collect())
    } else {
        Value::Array(skills)
    };
    let rows = data.as_array().map(Vec::as_slice).unwrap_or_default();
    if !rows.is_empty() && rows.iter().all(Value::is_string) {
        let text = rows
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        return Ok(Outcome::Display { data, text });
    }
    let text = table(
        &data,
        &["directory", "plugin", "path"],
        &["SKILL", "PLUGIN", "PATH"],
        &[30, 16, 54],
    );
    Ok(Outcome::Display { data, text })
}

/// `thisHost`: the library is a folder of this machine, so its commands take no --host.
async fn this_host(env: &Env, ctx: crate::context::Context) -> Result<Client, Failure> {
    let scope = target::scope(env, ctx)?;
    let host = scope.local_host_id.clone();
    Ok(scope.target(&host).await?.client)
}

/// `givenNote`.
fn given_note(given: &str) -> &'static str {
    if given == "on" {
        "New chats use it."
    } else {
        "It is switched off for this agent, so chats do not use it."
    }
}

/// `giveSkill`: "on", "off" (kept switched off) or "missing" (an update for an agent without
/// the skill).
async fn give_skill(
    host: &Client,
    agent: &str,
    slug: &Value,
    path: &Value,
    only_update: bool,
) -> Result<&'static str, Failure> {
    let input = json!({ "id": agent });
    let result = host
        .query("agentProfiles.listSkills", Some(&input), None)
        .await?
        .unwrap_or(Value::Null);
    let has: Vec<&Value> = result["skills"]
        .as_array()
        .map(|skills| {
            skills
                .iter()
                .filter(|s| s.get("slug") == Some(slug))
                .collect()
        })
        .unwrap_or_default();
    if has.is_empty() && only_update {
        return Ok("missing");
    }
    if has.iter().any(|s| s.get("revision") == Some(&Value::Null)) {
        return Err(CliError::new(
            format!(
                "It has another {}, changed by hand or not from the library",
                crate::output::js_string(slug)
            ),
            Some("The user can replace it in Settings, Agents, Skills"),
        )
        .into());
    }
    let input = json!({ "id": agent, "path": path });
    host.mutation("agentProfiles.installSkill", Some(&input), None)
        .await?;
    // An update leaves a skill that is switched off as it is.
    Ok(if has.iter().any(|s| !truthy(s.get("enabled"))) {
        "off"
    } else {
        "on"
    })
}

fn get_input(invocation: &Invocation<'_>) -> Value {
    let mut input = json!({ "slug": invocation.string("name") });
    if let Some(revision) = invocation.number("revision") {
        input["revision"] = crate::output::js_number(revision);
    }
    input
}

/// `path.resolve`: absolute, with `.` and `..` worked out.
pub(super) fn resolve_path(path: &str) -> PathBuf {
    let joined = std::env::current_dir().unwrap_or_default().join(path);
    let mut out = PathBuf::new();
    for part in joined.components() {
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

pub async fn run(
    path: &[&str],
    invocation: &Invocation<'_>,
    env: &Env,
) -> Result<Outcome, Failure> {
    if path == ["list"] {
        return list(invocation, env);
    }
    let ctx = target::context(env, invocation).await?;
    let agent = invocation.string("agent").filter(|a| !a.is_empty());
    match path {
        ["library", "add"] => {
            let Some(agent) = agent else {
                return Err(CliError::new(
                    "No agent",
                    Some("This chat runs without one: pass --agent"),
                )
                .into());
            };
            let host = this_host(env, ctx).await?;
            let skill = host
                .query("skillLibrary.get", Some(&get_input(invocation)), None)
                .await?
                .unwrap_or(Value::Null);
            let (slug, revision) = (&skill["slug"], &skill["revision"]);
            let given = give_skill(&host, agent, slug, &skill["path"], false).await?;
            Ok(Outcome::Data {
                data: Some(
                    json!({ "slug": slug, "revision": revision, "agent": agent, "enabled": given == "on" }),
                ),
                message: Some(format!(
                    "Agent {agent} has {}, revision {}. {}",
                    interpolate(skill.get("slug")),
                    interpolate(skill.get("revision")),
                    given_note(given)
                )),
            })
        }
        ["library", "list"] => {
            let host = this_host(env, ctx).await?;
            let result = host
                .query("skillLibrary.list", None, None)
                .await?
                .unwrap_or(Value::Null);
            let data = result.get("skills").cloned().unwrap_or(Value::Null);
            let text = table(
                &data,
                &["slug", "revision", "description"],
                &["SKILL", "REVISION", "DESCRIPTION"],
                &[30, 8, 80],
            );
            Ok(Outcome::Display { data, text })
        }
        ["library", "read"] => {
            let host = this_host(env, ctx).await?;
            let skill = host
                .query("skillLibrary.get", Some(&get_input(invocation)), None)
                .await?
                .unwrap_or(Value::Null);
            let show = |key: &str| interpolate(skill.get(key));
            let message = format!(
                "{}, revision {}: {}\n{}\n\n{}",
                show("slug"),
                show("revision"),
                show("description"),
                show("path"),
                show("instructions")
            );
            Ok(Outcome::Data {
                data: Some(skill),
                message: Some(message),
            })
        }
        ["library", "save"] => {
            let host = this_host(env, ctx).await?;
            let revise = invocation.number("revise");
            let input = json!({
                "path": resolve_path(invocation.string("path").unwrap_or_default()).to_string_lossy(),
                "expectedRevision": crate::output::js_number(revise.unwrap_or(0.0)),
            });
            let saved_skill = host
                .mutation("skillLibrary.saveFolder", Some(&input), None)
                .await?
                .unwrap_or(Value::Null);
            let (slug, revision, path) = (
                &saved_skill["slug"],
                &saved_skill["revision"],
                &saved_skill["path"],
            );
            let (slug_text, revision_text) = (
                interpolate(saved_skill.get("slug")),
                interpolate(saved_skill.get("revision")),
            );
            let saved = format!("Saved {slug_text} as revision {revision_text}");
            let done = |given: &str, note: String| Outcome::Data {
                data: Some(json!({
                    "slug": slug,
                    "revision": revision,
                    "path": path,
                    "installed": given != "missing",
                    "enabled": given == "on",
                })),
                message: Some(format!("{saved}{note}")),
            };
            let Some(agent) = agent else {
                return Ok(done(
                    "missing",
                    ". No agent has it yet: this chat runs without one.".into(),
                ));
            };
            // A revision reaches only an agent that has the skill already.
            let only_update = revise.is_some_and(|r| r != 0.0);
            match give_skill(&host, agent, slug, path, only_update).await {
                Ok("missing") => Ok(done("missing", format!(". Agent {agent} does not have this skill."))),
                Ok(given) => Ok(done(
                    given,
                    format!(" and gave it to agent {agent}. {}", given_note(given)),
                )),
                Err(error) => Err(CliError::new(
                    format!(
                        "{saved}, but agent {agent} did not get it: {}",
                        target::message(&error)
                    ),
                    Some(&format!(
                        "Do not save it again. Once that is solved, run: organon skills library add --name {slug_text} --revision {revision_text} --agent {agent}"
                    )),
                )
                .into()),
            }
        }
        _ => Err(CliError::new(format!("Not ported yet: skills {}", path.join(" ")), None).into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_resolve_as_node_resolves_them() {
        let cwd = std::env::current_dir().unwrap();
        assert_eq!(resolve_path("/a/b/../c/./d/"), PathBuf::from("/a/c/d"));
        assert_eq!(resolve_path("x/.."), cwd);
    }
}
