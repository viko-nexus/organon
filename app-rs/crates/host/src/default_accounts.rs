//! The account a newly launched agent runs on (`resolveDefaultAccountTerminalEnv`,
//! trpc/router/usage/default-account.ts): the profile folders chosen in Usage, in the launch
//! environment. host-service writes the choice; this only reads it.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension};

use crate::git_env::Env;

/// `ORGANON_AMBIENT_CODEX_HOME` and the variables `ambientCodexHome` reads, from this host's env.
pub(crate) struct Ambient {
    pub(crate) home: Option<String>,
    pub(crate) codex_home: Option<String>,
    pub(crate) organon_codex_home: Option<String>,
    pub(crate) preserved: Option<String>,
}

impl Ambient {
    pub(crate) fn of_this_host() -> Self {
        let get = |key: &str| {
            std::env::var(key)
                .ok()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        Self {
            home: get("HOME"),
            codex_home: get("CODEX_HOME"),
            organon_codex_home: get("ORGANON_DEFAULT_CODEX_HOME"),
            preserved: get("ORGANON_AMBIENT_CODEX_HOME"),
        }
    }

    /// `ambientCodexHome`: the user's own Codex folder, not one Organon put in the environment.
    fn codex(&self) -> Option<String> {
        let real = |path: &str| std::fs::canonicalize(path).unwrap_or_else(|_| path.into());
        self.codex_home
            .clone()
            .filter(|own| {
                self.organon_codex_home
                    .as_deref()
                    .is_none_or(|organon| real(own) != real(organon))
            })
            .or_else(|| self.preserved.clone())
            .or_else(|| Some(format!("{}/.codex", self.home.as_deref()?)))
    }
}

/// `getDefaultAccountSelections` for one agent: the host-wide pointer file, which wins even when
/// empty, else the column older builds wrote.
fn selected(
    app_home: &Path,
    host: &Connection,
    pointer: &str,
    column: &str,
) -> Result<Option<PathBuf>> {
    let stored = match std::fs::read_to_string(app_home.join("state").join(pointer)) {
        Ok(stored) => Some(stored),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => host
            .query_row(
                &format!("select {column} from host_settings limit 1"),
                [],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()
            .context("Default account could not be read")?
            .flatten(),
        Err(error) => return Err(error).context("Default account could not be read"),
    };
    // A profile folder that is gone falls back to the system login instead of a signed-out agent.
    Ok(stored
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.exists()))
}

pub(crate) fn env(app_home: &Path, host: &Connection, ambient: &Ambient) -> Result<Env> {
    let mut env = Env::new();
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    if let Some(dir) = selected(
        app_home,
        host,
        "default-claude-config-dir",
        "default_claude_config_dir",
    )? {
        // The ORGANON_DEFAULT_* twin tells the agent wrapper that Organon set the value.
        let dir = text(dir);
        env.insert("CLAUDE_CONFIG_DIR".into(), dir.clone());
        env.insert("ORGANON_DEFAULT_CLAUDE_CONFIG_DIR".into(), dir);
    }
    let own = ambient.codex();
    if let Some(own) = &own {
        env.insert("ORGANON_AMBIENT_CODEX_HOME".into(), own.clone());
    }
    let codex = selected(app_home, host, "default-codex-home", "default_codex_home")?
        .map(text)
        .or(own);
    if let Some(dir) = codex {
        env.insert("CODEX_HOME".into(), dir.clone());
        env.insert("ORGANON_DEFAULT_CODEX_HOME".into(), dir);
    }
    Ok(env)
}

/// Puts one chat on a login of its own instead of the default: a profile folder, or empty for the
/// user's own login. A folder that is gone leaves the default.
pub(crate) fn choose(env: &mut Env, agent: &str, folder: &str) {
    let (key, twin, system) = match agent {
        "claude" => (
            "CLAUDE_CONFIG_DIR",
            "ORGANON_DEFAULT_CLAUDE_CONFIG_DIR",
            None,
        ),
        "codex" => (
            "CODEX_HOME",
            "ORGANON_DEFAULT_CODEX_HOME",
            env.get("ORGANON_AMBIENT_CODEX_HOME").cloned(),
        ),
        _ => return,
    };
    let dir = match folder {
        "" => system,
        dir if Path::new(dir).is_dir() => Some(dir.to_owned()),
        _ => return,
    };
    for name in [key, twin] {
        match &dir {
            Some(dir) => env.insert(name.into(), dir.clone()),
            None => env.remove(name),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_runs_on_the_chosen_profile_or_the_users_own_login() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        std::fs::create_dir_all(home.join("state")).unwrap();
        let (work, legacy) = (home.join("work"), home.join("legacy"));
        std::fs::create_dir(&work).unwrap();
        std::fs::create_dir(&legacy).unwrap();
        let host = Connection::open_in_memory().unwrap();
        host.execute_batch(
            "create table host_settings (id integer, default_claude_config_dir text, default_codex_home text);",
        )
        .unwrap();
        let ambient = Ambient {
            home: Some("/home/me".into()),
            codex_home: None,
            organon_codex_home: None,
            preserved: None,
        };
        let get = |key: &str| env(home, &host, &ambient).unwrap().get(key).cloned();
        assert_eq!(get("CLAUDE_CONFIG_DIR"), None);
        assert_eq!(get("CODEX_HOME").as_deref(), Some("/home/me/.codex"));
        host.execute(
            "insert into host_settings values (1, ?1, null)",
            [legacy.to_str().unwrap()],
        )
        .unwrap();
        assert_eq!(get("CLAUDE_CONFIG_DIR").as_deref(), legacy.to_str());
        // The pointer file wins, and one to a folder that is gone means the system login.
        let pointer = home.join("state/default-claude-config-dir");
        std::fs::write(&pointer, work.to_str().unwrap()).unwrap();
        assert_eq!(get("CLAUDE_CONFIG_DIR").as_deref(), work.to_str());
        assert_eq!(
            get("ORGANON_DEFAULT_CLAUDE_CONFIG_DIR").as_deref(),
            work.to_str()
        );
        std::fs::write(&pointer, "/gone").unwrap();
        assert_eq!(get("CLAUDE_CONFIG_DIR"), None);
        std::fs::write(
            home.join("state/default-codex-home"),
            work.to_str().unwrap(),
        )
        .unwrap();
        assert_eq!(get("CODEX_HOME").as_deref(), work.to_str());
        assert_eq!(
            get("ORGANON_AMBIENT_CODEX_HOME").as_deref(),
            Some("/home/me/.codex")
        );

        // One chat's own login, apart from the default.
        std::fs::write(&pointer, work.to_str().unwrap()).unwrap();
        let on = |agent: &str, folder: &str, key: &str| {
            let mut env = env(home, &host, &ambient).unwrap();
            choose(&mut env, agent, folder);
            env.get(key).cloned()
        };
        let legacy = legacy.to_str().unwrap();
        for key in ["CLAUDE_CONFIG_DIR", "ORGANON_DEFAULT_CLAUDE_CONFIG_DIR"] {
            assert_eq!(on("claude", legacy, key).as_deref(), Some(legacy));
            assert_eq!(on("claude", "", key), None);
        }
        assert_eq!(
            on("claude", "/gone", "CLAUDE_CONFIG_DIR").as_deref(),
            work.to_str()
        );
        assert_eq!(
            on("codex", "", "CODEX_HOME").as_deref(),
            Some("/home/me/.codex")
        );
    }
}
