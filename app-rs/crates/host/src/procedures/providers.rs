//! `providers.diagnostics`: is a provider's CLI on the login shell's `PATH`, which version is it,
//! and does chat accept it (phase 19 step 7, after OpenBot's Runtime and Diagnostics card). Only
//! this host answers it; host-service declares it for the typed client. `providers.liveOptions`:
//! the options an agent last reported on a configuration (phase 23 step 1).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};

use super::{Answer, Ctx};
use crate::git_env::Env;
use crate::trpc::{Call, Output};

const VERSION_TIMEOUT: Duration = Duration::from_secs(10);

/// A provider's CLI and the floor chat gates it on. Floors and upgrade commands copy
/// host-service's `ACP_HARNESSES` (chat-agents/acpCatalogue.ts); keep them in step.
struct Cli {
    binary: &'static str,
    min_version: Option<&'static str>,
    upgrade: Option<&'static str>,
}

fn cli(provider: &str) -> Option<Cli> {
    let (binary, min_version, upgrade) = match provider {
        "claude" => (
            "claude",
            Some("2.1.226"),
            Some("npm i -g @anthropic-ai/claude-code@latest"),
        ),
        "codex" => (
            "codex",
            Some("0.160.0"),
            Some("npm i -g @openai/codex@latest"),
        ),
        "opencode" => (
            "opencode",
            Some("1.15.5"),
            Some("npm i -g opencode-ai@latest"),
        ),
        "agy" => ("agy", Some("1.5.13"), Some("agy update")),
        // Not chat agents: no floor to check against.
        "pi" => ("pi", None, None),
        "grok" => ("grok", None, None),
        _ => return None,
    };
    Some(Cli {
        binary,
        min_version,
        upgrade,
    })
}

/// `resolveAgentCli` (agentCli.ts): Organon's wrapper in `<app home>/bin` first, else the first
/// `binary` on `PATH`, refused below the floor chat gates it on.
// shortcut: the version is probed at every launch; Node caches it for a while, add one if it shows.
// shortcut: the probe sees the login shell's env, not the launch's terminal and config vars that
// Node also probes with; match them if a wrapper's `--version` ever depends on those.
pub(crate) async fn resolve_agent_cli(
    preset: &str,
    app_home: Option<&str>,
    env: &Env,
) -> anyhow::Result<PathBuf> {
    use anyhow::Context as _;
    let cli = cli(preset).context("Unknown agent")?;
    let command = app_home
        .map(|home| Path::new(home).join("bin").join(cli.binary))
        .filter(|wrapper| is_executable(wrapper))
        .or_else(|| find_on_path(cli.binary, env.get("PATH")?))
        .with_context(|| format!("{} is not installed", cli.binary))?;
    let found = version(&command, env).await;
    let supported = match (found.as_deref(), cli.min_version) {
        (None, _) => false,
        (Some(_), None) => true,
        (Some(found), Some(min)) => meets_floor(found, min),
    };
    anyhow::ensure!(
        supported,
        "{} {} is below the version chat needs",
        cli.binary,
        found.as_deref().unwrap_or("of unknown version")
    );
    Ok(command)
}

/// `findOnPath`: the first executable file named `binary` on `PATH`.
/// Chat runs Organon's wrapper first when it exists; the wrapper hands off to this same first
/// binary on `PATH`, so the version matches and only the path shown can differ.
pub(super) fn find_on_path(binary: &str, path: &str) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join(binary))
        .find(|file| is_executable(file))
}

fn is_executable(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(file).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// `parseVersion`: the first `x.y.z` (with an optional pre-release) in the output.
fn parse_version(output: &str) -> Option<String> {
    regex::Regex::new(r"\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?")
        .ok()?
        .find(output)
        .map(|m| m.as_str().to_owned())
}

/// `meetsFloor`: semver's `coerce` keeps major.minor.patch and drops the pre-release.
fn meets_floor(found: &str, min: &str) -> bool {
    let triple = |v: &str| -> Option<[u64; 3]> {
        let mut parts = v.split(['.', '-']).map(|p| p.parse::<u64>());
        Some([
            parts.next()?.ok()?,
            parts.next()?.ok()?,
            parts.next()?.ok()?,
        ])
    };
    match (triple(found), triple(min)) {
        (Some(f), Some(m)) => f >= m,
        _ => true,
    }
}

async fn version(command: &Path, env: &Env) -> Option<String> {
    let mut child = tokio::process::Command::new(command);
    child
        .arg("--version")
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    for key in crate::git_binary::PRIVATE_ENV {
        child.env_remove(key);
    }
    let output = tokio::time::timeout(VERSION_TIMEOUT, child.output())
        .await
        .ok()?
        .ok()?;
    // Node's `execFile` rejects a non-zero exit, which reads as no version.
    if !output.status.success() {
        return None;
    }
    parse_version(&String::from_utf8_lossy(&output.stdout))
        .or_else(|| parse_version(&String::from_utf8_lossy(&output.stderr)))
}

fn report(cli: &Cli, path: Option<&Path>, found: Option<&str>) -> Value {
    json!({
        "binary": cli.binary,
        "path": path.map(|p| p.to_string_lossy()),
        "version": found,
        "minVersion": cli.min_version,
        "upgrade": cli.upgrade,
        "supported": match (found, cli.min_version) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some(f), Some(m)) => meets_floor(f, m),
        },
    })
}

pub async fn diagnostics(call: Call) -> Answer {
    let Some(cli) = super::input::object(&call)
        .as_ref()
        .and_then(|input| input.get("provider")?.as_str().and_then(cli))
    else {
        return Answer::Original;
    };
    // No login shell environment read yet: the original declares this and refuses.
    let Some(env) = crate::git_env::shell_env().await else {
        return Answer::Original;
    };
    let path = env
        .get("PATH")
        .and_then(|path| find_on_path(cli.binary, path));
    let found = match &path {
        Some(path) => version(path, &env).await,
        None => None,
    };
    Answer::Value(Output::json(report(
        &cli,
        path.as_deref(),
        found.as_deref(),
    )))
}

/// `providers.liveOptions`: the select options (model, effort, Fast and so on) an agent last
/// reported in a chat on `agentConfigId`, optionally on one pinned `account`; `null` before its
/// first live start, so the picker keeps to the catalog. It starts no agent.
/// The newest live options of a configuration, on that pinned login or else on none, read from
/// `chat.db`: `{ configOptions, updatedAt }`, or `None` when no such chat reported any.
pub(crate) async fn read_live_options(
    ctx: &Ctx,
    config: String,
    account: Option<String>,
) -> Option<Value> {
    // A chat on the default configuration stores none, so that configuration also reads them.
    let id = config.clone();
    let default_harness = super::read_db(ctx, move |conn| {
        let Some(preset) = super::agent_configs::preset_of(conn, &id)? else {
            return Ok(None);
        };
        let default = super::agent_configs::default_chat_config(conn, &preset)?;
        Ok(super::sessions::chat_harness(&preset).filter(|_| default.as_deref() == Some(&id)))
    })
    .await
    .flatten();
    // Behind the flag, `account` is the login a chat ran on, pinned or not.
    let by_login = ctx.next_live_launch_options;
    crate::chat_db::read_chat_db(ctx.db_path.as_deref(), move |conn| {
        crate::chat_db::last_live_options(
            conn,
            &config,
            default_harness,
            account.as_deref(),
            by_login,
        )
    })
    .await
    .flatten()
}

pub async fn live_options(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = super::input::object(&call) else {
        return Answer::Original;
    };
    let config = input
        .get("agentConfigId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    let account = match input.get("account") {
        None => None,
        Some(Value::String(login)) => Some(login.clone()),
        Some(_) => return Answer::Original,
    };
    let known = input
        .keys()
        .all(|key| key == "agentConfigId" || key == "account");
    let (true, Some(config)) = (known, config) else {
        return Answer::Original;
    };
    let found = read_live_options(&ctx, config, account).await;
    Answer::Value(Output::json(found.unwrap_or(Value::Null)))
}

#[cfg(test)]
mod tests {

    #[tokio::test]
    async fn an_agent_runs_from_the_wrapper_first_then_path_at_its_floor() {
        let dir = tempfile::tempdir().unwrap();
        let (home, bin) = (dir.path().join("home"), dir.path().join("bin"));
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        let write = |file: &Path, version: &str| {
            std::fs::write(file, format!("#!/bin/sh\necho 'agy version {version}'\n")).unwrap();
            std::fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o755))
                .unwrap();
        };
        let env: Env = [("PATH".to_owned(), bin.display().to_string())].into();
        let home = home.to_str().unwrap();
        assert!(resolve_agent_cli("agy", Some(home), &env).await.is_err());
        write(&bin.join("agy"), "1.5.12");
        assert!(resolve_agent_cli("agy", Some(home), &env).await.is_err());
        // A probe that fails, even after printing a version, is no version.
        std::fs::write(
            bin.join("agy"),
            "#!/bin/sh\necho 'agy version 1.9.0'\nexit 1\n",
        )
        .unwrap();
        assert!(resolve_agent_cli("agy", Some(home), &env).await.is_err());
        write(&bin.join("agy"), "1.5.13");
        assert_eq!(
            resolve_agent_cli("agy", Some(home), &env).await.unwrap(),
            bin.join("agy")
        );
        write(&Path::new(home).join("bin/agy"), "1.6.0");
        assert_eq!(
            resolve_agent_cli("agy", Some(home), &env).await.unwrap(),
            Path::new(home).join("bin/agy")
        );
    }

    use super::*;

    #[tokio::test]
    async fn live_options_read_chat_db_and_leave_odd_input_to_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let host = dir.path().join("host.db");
        let chat = rusqlite::Connection::open(dir.path().join("chat.db")).unwrap();
        chat.execute_batch(
            "create table chat_journal (session_id text, epoch text, seq integer, ts integer, event_json text);
             create table chat_sessions_local (session_id text, scope_id text, harness text, harness_session_id text, agent_config_id text, epoch text, status text, title text, queued_count integer, updated_at integer, closed_at integer, closed_by_user integer);
             insert into chat_sessions_local values ('s','w','claude-acp',null,'cfg','e','idle',null,0,7,null,0);
             insert into chat_journal values ('s','e',1,1,'{\"type\":\"session\",\"session\":{\"configOptions\":[{\"id\":\"model\",\"options\":[]}]}}');",
        )
        .unwrap();
        let ctx = super::super::tests::ctx(&[("HOST_DB_PATH", host.to_str().unwrap())]);
        let ask = |input: Value| {
            let call = Call {
                path: "providers.liveOptions".into(),
                input: Some(json!({ "json": input })),
            };
            live_options(ctx.clone(), call)
        };
        let value = |answer: Answer| match answer {
            Answer::Value(out) => Some(out.json_value()),
            _ => None,
        };
        let found = value(ask(json!({"agentConfigId":"cfg"})).await).unwrap();
        assert_eq!(found["configOptions"][0]["id"], "model");
        assert_eq!(found["updatedAt"], 7);
        assert_eq!(
            value(ask(json!({"agentConfigId":"new"})).await),
            Some(Value::Null)
        );
        assert_eq!(
            value(ask(json!({"agentConfigId":"cfg","account":"login-a"})).await),
            Some(Value::Null)
        );
        for odd in [
            json!({}),
            json!({"agentConfigId":""}),
            json!({"agentConfigId":"cfg","account":5}),
            json!({"agentConfigId":"cfg","extra":true}),
        ] {
            assert!(matches!(ask(odd).await, Answer::Original));
        }
    }

    #[test]
    fn parses_the_first_version() {
        assert_eq!(
            parse_version("2.1.311 (Claude Code)").as_deref(),
            Some("2.1.311")
        );
        assert_eq!(
            parse_version("codex-cli 0.160.0-alpha.2\n").as_deref(),
            Some("0.160.0-alpha.2")
        );
        assert_eq!(parse_version("no version"), None);
    }

    #[test]
    fn compares_against_the_floor() {
        assert!(meets_floor("2.1.226", "2.1.226"));
        assert!(meets_floor("2.10.0", "2.9.9"));
        assert!(!meets_floor("0.159.3", "0.160.0"));
        assert!(meets_floor("0.160.0-alpha.1", "0.160.0"));
    }

    #[test]
    fn finds_an_executable_on_path_and_reports_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("codex");
        std::fs::write(&file, "").unwrap();
        assert_eq!(find_on_path("codex", dir.path().to_str().unwrap()), None);
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        let found = find_on_path("codex", &format!(":{}", dir.path().display()));
        assert_eq!(found.as_deref(), Some(file.as_path()));

        let codex = cli("codex").unwrap();
        let old = report(&codex, found.as_deref(), Some("0.159.3"));
        assert_eq!(old["supported"], false);
        assert_eq!(old["minVersion"], "0.160.0");
        assert_eq!(report(&codex, None, None)["path"], Value::Null);
        assert_eq!(
            report(&cli("grok").unwrap(), None, Some("1.0.0"))["supported"],
            true
        );
        assert!(cli("9router").is_none());
    }

    #[tokio::test]
    async fn reads_the_version_a_cli_prints() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("agy");
        std::fs::write(&file, "#!/bin/sh\necho \"agy version 1.5.13\" >&2\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        let env = Env::from([("PATH".to_owned(), "/usr/bin:/bin".to_owned())]);
        assert_eq!(version(&file, &env).await.as_deref(), Some("1.5.13"));
        assert_eq!(version(&dir.path().join("missing"), &env).await, None);
    }
}
