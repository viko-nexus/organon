//! `sessions.installedAgents` (host-service/src/chat-agents/installedChatAgents.ts): the chat
//! presets whose CLI is on the login shell's `PATH`. Organon's own wrapper folders do not count:
//! they hold a wrapper for every agent that only forwards to the CLI. Behind
//! `ORGANON_NEXT_HOST_REST=1` (6-5c). And `sessions.capabilities`: whether `agent` runs as a chat.

use serde_json::json;

use super::{Answer, Caller, Ctx, agent_configs, sessions, write_db};
use crate::git_env::Env;
use crate::node_path::{dirname, normalize};
use crate::trpc::{Call, Output};

/// `sessions.capabilities`: the defaults seeded into an empty table, then whether
/// `chatLaunchTarget` finds a chat for `agent` with no attachment, and the chat runtime runs.
pub async fn capabilities(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    let Some(agent) = super::input::object(&call)
        .and_then(|input| input.get("agent")?.as_str().map(str::to_owned))
        .filter(|agent| !agent.is_empty())
    else {
        return Answer::Original;
    };
    let Some(chat) = write_db(&ctx, move |tx| launches_chat(tx, &agent)).await else {
        return Answer::Original;
    };
    Answer::Value(Output::json(
        json!({"supported": chat && caller.native.is_some()}),
    ))
}

pub(super) fn launches_chat(conn: &rusqlite::Connection, agent: &str) -> rusqlite::Result<bool> {
    agent_configs::seed_if_empty(conn)?;
    let config = crate::terminal_agents::persistence::resolve_agent_config(conn, agent)?;
    Ok(config.is_some_and(|config| {
        sessions::chat_harness(&sessions::chat_preset(&config.preset_id, &config.command)).is_some()
    }))
}

/// `chatPresetBinaries()` (acpCatalogue.ts): every chat preset with the CLI its harness launches,
/// in `ACP_HARNESS_BY_PRESET`'s order.
const CHAT_PRESET_BINARIES: [(&str, &str); 4] = [
    ("claude", "claude"),
    ("codex", "codex"),
    ("opencode", "opencode"),
    ("agy", "agy"),
];

pub async fn answer(ctx: Ctx) -> Answer {
    // The original waits for its terminal base env, the login shell's, read once at its start;
    // without one it answers from its process env with the macOS `PATH` repaired, as this does.
    let env = crate::git_env::tool_environment_once().await;
    answer_from(&ctx, &env)
}

fn answer_from(ctx: &Ctx, env: &Env) -> Answer {
    let Some(app_home) = ctx.app_home() else {
        return Answer::Original;
    };
    // `env.HOME || homedir()`.
    let Some(home) = env
        .get("HOME")
        .filter(|h| !h.is_empty())
        .or(ctx.home.as_ref())
    else {
        return Answer::Original;
    };
    let wrapper_dir = crate::node_path::join(&[&app_home, "bin"]);
    let presets = installed_presets(env, &wrapper_dir, home);
    Answer::Value(Output::json(json!({ "presetIds": presets })))
}

/// `installedChatPresets(env, wrapperDir)`.
fn installed_presets(env: &Env, wrapper_dir: &str, home: &str) -> Vec<&'static str> {
    let path = env
        .iter()
        .find(|(name, _)| name.to_uppercase() == "PATH")
        .map(|(_, value)| value.as_str())
        .unwrap_or_default();
    let home = normalize(home);
    let wrapper_dir = normalize(wrapper_dir);
    let path = path
        .split(':')
        .filter(|entry| {
            if entry.is_empty() {
                return false;
            }
            let directory = normalize(entry.trim_end_matches(['/', '\\']));
            if directory == wrapper_dir {
                return false;
            }
            let parent = dirname(&directory);
            !(basename(&directory) == "bin"
                && dirname(&parent) == home
                && is_organon_home(basename(&parent)))
        })
        .collect::<Vec<_>>()
        .join(":");
    CHAT_PRESET_BINARIES
        .iter()
        .filter(|(_, binary)| super::providers::find_on_path(binary, &path).is_some())
        .map(|(preset, _)| *preset)
        .collect()
}

/// `path.basename` of a path with no trailing slash.
fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// `/^\.organon(?:-.*)?$/`: JavaScript's `.` takes no line terminator.
fn is_organon_home(name: &str) -> bool {
    name.strip_prefix(".organon").is_some_and(|rest| {
        rest.is_empty()
            || rest
                .strip_prefix('-')
                .is_some_and(|rest| !rest.contains(['\n', '\r', '\u{2028}', '\u{2029}']))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn tool(dir: &std::path::Path, name: &str) {
        std::fs::create_dir_all(dir).unwrap();
        let file = dir.join(name);
        std::fs::write(&file, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn env(path: &str) -> Env {
        [("PATH".to_owned(), path.to_owned())].into_iter().collect()
    }

    #[test]
    fn organon_wrappers_do_not_count_as_installed() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let (app_bin, dev_bin) = (home.join(".organon/bin"), home.join(".organon-dev/bin"));
        let custom_home = root.path().join("custom-app-home");
        let tools = root.path().join("tools");
        for dir in [&app_bin, &dev_bin, &custom_home.join("bin")] {
            for name in ["claude", "codex", "opencode", "agy"] {
                tool(dir, name);
            }
        }
        tool(&tools, "codex");
        tool(&tools, "agy");
        let plain = std::fs::File::create(tools.join("claude")).unwrap();
        drop(plain); // not executable
        let s = |p: &std::path::Path| p.to_str().unwrap().to_owned();
        let path = format!(
            "{}/:{}::{}//:{}",
            s(&app_bin),
            s(&dev_bin),
            s(&custom_home.join("bin")),
            s(&tools)
        );
        let wrapper = s(&custom_home.join("bin"));
        assert_eq!(
            installed_presets(&env(&path), &wrapper, &s(&home)),
            ["codex", "agy"]
        );
        // A folder named like Organon's but not right under the home counts.
        let elsewhere = root.path().join("x/.organon/bin");
        tool(&elsewhere, "opencode");
        let path = format!("{}:{}", s(&elsewhere), s(&tools));
        assert_eq!(
            installed_presets(&env(&path), &wrapper, &s(&home)),
            ["codex", "opencode", "agy"]
        );
    }

    #[test]
    fn the_path_variable_is_found_whatever_its_case() {
        let root = tempfile::tempdir().unwrap();
        tool(root.path(), "claude");
        let dir = root.path().to_str().unwrap().to_owned();
        let env: Env = [("Path".to_owned(), dir)].into_iter().collect();
        assert_eq!(
            installed_presets(&env, "/nowhere/bin", "/nowhere"),
            ["claude"]
        );
        assert!(installed_presets(&Env::new(), "/nowhere/bin", "/nowhere").is_empty());
    }

    #[test]
    fn an_environment_without_home_falls_back_to_the_host_home() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let dev_bin = home.join(".organon-dev/bin");
        tool(&dev_bin, "claude");
        let tools = root.path().join("tools");
        tool(&tools, "codex");
        let s = |p: &std::path::Path| p.to_str().unwrap().to_owned();
        let app_home = s(&root.path().join("app"));
        let ctx = Ctx::from_env(|name| match name {
            "HOME" => Some(s(&home)),
            "ORGANON_HOME_DIR" => Some(app_home.clone()),
            _ => None,
        });
        // The fallback env, as when the login shell was not read: no HOME of its own. Only the
        // host's home makes `.organon-dev/bin` Organon's.
        let env = env(&format!("{}:{}", s(&dev_bin), s(&tools)));
        match answer_from(&ctx, &env) {
            Answer::Value(Output::Value { json, .. }) => {
                assert_eq!(json, json!({ "presetIds": ["codex"] }));
            }
            _ => panic!("answered here"),
        }
    }

    #[test]
    fn organon_home_names_match_the_original_pattern() {
        assert!(is_organon_home(".organon"));
        assert!(is_organon_home(".organon-"));
        assert!(is_organon_home(".organon-dev"));
        assert!(!is_organon_home(".organonx"));
        for terminator in ["\n", "\r", "\u{2028}", "\u{2029}"] {
            assert!(!is_organon_home(&format!(".organon-a{terminator}b")));
        }
        assert!(!is_organon_home("organon"));
    }
}
