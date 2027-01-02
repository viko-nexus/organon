//! What a terminal's shell starts with (terminal/env.ts, env-strip.ts, shell-launch.ts and
//! user-shell.ts): the login shell's environment without host-service's own keys, the launch
//! shell and its arguments, Organon's shell bootstrap, and the variables a terminal names
//! itself with. Also the fish rewrite of a heredoc prompt launch (shared agent-prompt-launch.ts).
//!
//! One deliberate difference: host-service snapshots the login shell once at start and retries
//! a failed read; this host takes `git_env`'s snapshot, which it refreshes every minute.

use super::{Launch, LaunchRequest};
use crate::git_env::Env;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Exact keys desktop gives host-service (`HOST_SERVICE_RUNTIME_KEYS`).
const RUNTIME_KEYS: &[&str] = &[
    "AUTH_TOKEN",
    "ORGANON_AUTH_CONFIG_PATH",
    "ORGANON_API_URL",
    "DESKTOP_VITE_PORT",
    "HOST_CLIENT_ID",
    "HOST_NAME",
    "KEEP_ALIVE_AFTER_PARENT",
    "ORGANIZATION_ID",
];
const NODE_APP_KEYS: &[&str] = &["NODE_ENV", "NODE_OPTIONS", "NODE_PATH"];
const STRIP_PREFIXES: &[&str] = &[
    "npm_",
    "npm_config_",
    "ELECTRON_",
    "VITE_",
    "NEXT_PUBLIC_",
    "TURBO_",
    "HOST_",
];
const SENSITIVE_AUTH_KEYS: &[&str] = &["OAUTH_REFRESH_TOKEN", "ORGANON_REFRESH_TOKEN"];
/// `TERMINAL_IDENTITY_ENV_KEYS`: the terminal app Organon was started from is not this one.
const IDENTITY_KEYS: &[&str] = &["TERM_PROGRAM", "TERM_PROGRAM_VERSION"];
const MACOS_CERT_FILE: &str = "/etc/ssl/cert.pem";
const READY_MARKER_SCRIPT: &str = "\\033]133;A\\007";

/// `stripTerminalRuntimeEnv`: what host-service adds to the shell's environment stays out.
pub fn strip_runtime_env(env: Env) -> Env {
    env.into_iter()
        .filter(|(key, _)| {
            !SENSITIVE_AUTH_KEYS.contains(&key.as_str())
                && !RUNTIME_KEYS.contains(&key.as_str())
                && !NODE_APP_KEYS.contains(&key.as_str())
                && !STRIP_PREFIXES.iter().any(|p| key.starts_with(p))
                && (!key.starts_with("ORGANON_") || key == "ORGANON_HOME_DIR")
        })
        .collect()
}

/// `resolveLaunchShell`: the account's shell, else the snapshot's `SHELL`, else `/bin/sh`.
pub fn launch_shell(account: Option<String>, base: &Env) -> String {
    let path = |v: Option<&str>| {
        v.map(crate::js::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    };
    path(account.as_deref())
        .or_else(|| path(base.get("SHELL").map(String::as_str)))
        .unwrap_or_else(|| "/bin/sh".into())
}

pub fn shell_name(shell: &str) -> &str {
    shell.rsplit('/').next().unwrap_or(shell)
}

fn contains_marker(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| text.contains(READY_MARKER_SCRIPT))
}

/// `getShellBootstrapEnv`: zsh finds Organon's rc files through `ZDOTDIR`.
pub fn bootstrap_env(shell: &str, base: &Env, home: &Path) -> Env {
    let mut env = Env::new();
    if shell_name(shell) == "zsh" && home.join("zsh/.zshrc").exists() {
        let original = [base.get("ZDOTDIR"), base.get("HOME")]
            .into_iter()
            .flatten()
            .find(|v| !v.is_empty())
            .cloned()
            .or_else(|| std::env::var("HOME").ok())
            .unwrap_or_default();
        env.insert("ORGANON_ORIG_ZDOTDIR".into(), original);
        env.insert(
            "ZDOTDIR".into(),
            home.join("zsh").to_string_lossy().into_owned(),
        );
    }
    env
}

/// `shellLaunchExpectsReadyMarker`: whether this launch installs the OSC 133;A prompt marker.
pub fn expects_ready_marker(shell: &str, home: &Path) -> bool {
    match shell_name(shell) {
        "zsh" => home.join("zsh/.zshrc").exists() && contains_marker(&home.join("zsh/.zlogin")),
        "bash" => contains_marker(&home.join("bash/rcfile")),
        "fish" => true,
        _ => false,
    }
}

/// The fish `--init-command`: Organon's `bin` on `PATH` and the prompt marker.
fn fish_init_command(bin: &str) -> String {
    let escaped = bin
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('$', "\\$");
    [
        format!("set -l _organon_bin \"{escaped}\""),
        "contains -- \"$_organon_bin\" $PATH".into(),
        "or set -gx PATH \"$_organon_bin\" $PATH".into(),
        "function _organon_prompt_mark --on-event fish_prompt".into(),
        "printf '\\033]133;A\\007'".into(),
        "end".into(),
    ]
    .join("; ")
}

/// `getShellLaunchArgs`.
pub fn launch_args(shell: &str, home: &Path) -> Vec<String> {
    let login = || vec!["-l".to_owned()];
    match shell_name(shell) {
        "zsh" | "sh" | "ksh" => login(),
        "bash" => {
            let rcfile = home.join("bash/rcfile");
            if rcfile.exists() {
                vec!["--rcfile".into(), rcfile.to_string_lossy().into_owned()]
            } else {
                login()
            }
        }
        "fish" => vec![
            "-l".into(),
            "--init-command".into(),
            fish_init_command(&home.join("bin").to_string_lossy()),
        ],
        _ => Vec::new(),
    }
}

/// `normalizeUtf8Locale`: `LC_ALL` before `LANG`, when either is UTF-8.
pub fn utf8_locale(base: &Env) -> String {
    let utf8 = |key: &str| {
        base.get(key)
            .filter(|v| {
                let v = v.to_ascii_lowercase();
                v.contains("utf8") || v.contains("utf-8")
            })
            .cloned()
    };
    utf8("LC_ALL")
        .or_else(|| utf8("LANG"))
        .unwrap_or_else(|| "en_US.UTF-8".into())
}

/// `buildV2TerminalEnv`'s inputs besides the base environment.
pub struct EnvParams<'a> {
    pub shell: &'a str,
    pub home: Option<&'a Path>,
    pub organization: &'a str,
    pub theme_type: Option<&'a str>,
    pub cwd: &'a str,
    pub terminal: &'a str,
    pub workspace: &'a str,
    pub workspace_path: &'a str,
    pub root_path: &'a str,
    pub development: bool,
    pub hook_url: &'a str,
}

/// `buildV2TerminalEnv`.
pub fn build_env(base: &Env, p: &EnvParams<'_>) -> Env {
    let mut env = strip_runtime_env(base.clone());
    if let Some(home) = p.home {
        env.extend(bootstrap_env(p.shell, base, home));
    }
    let light = p.theme_type == Some("light");
    for key in IDENTITY_KEYS {
        env.remove(*key);
    }
    for (key, value) in [
        ("TERM", "xterm-256color"),
        ("SHELL", p.shell),
        ("COLORTERM", "truecolor"),
        ("COLORFGBG", if light { "0;15" } else { "15;0" }),
        ("TERM_THEME", if light { "light" } else { "dark" }),
        ("PWD", p.cwd),
        ("ORGANON_TERMINAL_ID", p.terminal),
        ("ORGANON_WORKSPACE_ID", p.workspace),
        ("ORGANON_WORKSPACE_PATH", p.workspace_path),
        ("ORGANON_ROOT_PATH", p.root_path),
        (
            "ORGANON_ENV",
            if p.development {
                "development"
            } else {
                "production"
            },
        ),
    ] {
        env.insert(key.into(), value.into());
    }
    env.insert("LANG".into(), utf8_locale(base));
    if !p.organization.is_empty() {
        env.insert("ORGANON_ORGANIZATION_ID".into(), p.organization.into());
    }
    if !p.hook_url.is_empty() {
        env.insert("ORGANON_HOST_AGENT_HOOK_URL".into(), p.hook_url.into());
    }
    if let Some(home) = p.home.filter(|h| !h.as_os_str().is_empty()) {
        env.insert(
            "ORGANON_HOME_DIR".into(),
            home.to_string_lossy().into_owned(),
        );
    }
    // A GUI app's children cannot reach the Keychain for TLS, so Go tools need the file bundle.
    if cfg!(target_os = "macos")
        && !env.contains_key("SSL_CERT_FILE")
        && Path::new(MACOS_CERT_FILE).exists()
    {
        env.insert("SSL_CERT_FILE".into(), MACOS_CERT_FILE.into());
    }
    env
}

/// `issueAttributionToken`: proves a hook call came from a shell this host started. The secret
/// lives as long as this process, as host-service's does.
pub fn attribution_token(terminal: &str) -> String {
    use hmac::{Hmac, KeyInit, Mac};
    static SECRET: OnceLock<Option<[u8; 32]>> = OnceLock::new();
    let secret = SECRET.get_or_init(|| {
        use std::io::Read;
        let mut bytes = [0u8; 32];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut bytes))
            .ok()
            .map(|()| bytes)
    });
    // Without a random secret no token is given: a known key would let any caller forge one,
    // and `notifications.hook` trusts a valid token to capture a session's account.
    let Some(secret) = secret else {
        return String::new();
    };
    let Ok(mut mac) = Hmac::<sha2::Sha256>::new_from_slice(secret) else {
        return String::new();
    };
    mac.update(terminal.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The production launch (`createTerminalSessionUnlocked`'s env and argv), for the switch.
pub struct HostLaunch {
    pub db_path: PathBuf,
    /// `resolveAppHomeDir()`.
    pub home: Option<PathBuf>,
    /// `getHostAgentHookUrl()`.
    pub hook_url: String,
}

impl HostLaunch {
    pub async fn launch(&self, request: LaunchRequest) -> anyhow::Result<Launch> {
        let base = strip_runtime_env(crate::git_env::tool_env().await);
        let shell = launch_shell(crate::git_env::account_shell().await, &base);
        let home = self.home.as_deref();
        let organization = std::env::var("ORGANIZATION_ID").unwrap_or_default();
        let development = std::env::var("NODE_ENV").is_ok_and(|v| v == "development");
        let cwd = request.cwd.to_string_lossy();
        let mut env = build_env(
            &base,
            &EnvParams {
                shell: &shell,
                home,
                organization: &organization,
                theme_type: request.theme_type.as_deref(),
                cwd: &cwd,
                terminal: &request.terminal_id,
                workspace: &request.workspace_id,
                workspace_path: &request.workspace_path.to_string_lossy(),
                root_path: &request.root_path,
                development,
                hook_url: &self.hook_url,
            },
        );
        // A command session signs in or runs one tool: it picks its own account, as in v1.
        if let Some(home) = home.filter(|_| !request.command_session) {
            let host = rusqlite::Connection::open(&self.db_path)?;
            env.extend(crate::default_accounts::env(
                home,
                &host,
                &crate::default_accounts::Ambient::of_this_host(),
            )?);
        }
        if !request.command_session {
            env.insert(
                "ORGANON_ACCOUNT_ATTRIBUTION_TOKEN".into(),
                attribution_token(&request.terminal_id),
            );
        }
        let (argv, ready_marker) = match home {
            Some(home) => (
                launch_args(&shell, home),
                expects_ready_marker(&shell, home),
            ),
            None => (
                launch_args(&shell, Path::new("")),
                shell_name(&shell) == "fish",
            ),
        };
        Ok(Launch {
            argv,
            ready_marker,
            env: env.into_iter().map(|(k, v)| (k, v.into())).collect(),
            shell,
        })
    }
}

/// `quoteSingleShell`.
pub fn quote_single(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// A heredoc prompt launch (`parsePromptHeredocCommand`), which fish cannot parse.
#[derive(Debug, PartialEq)]
pub struct HeredocPrompt {
    pub stdin: bool,
    pub command: String,
    pub prompt: String,
    pub suffix: Option<String>,
}

/// The delimiter `buildPromptCommandString` writes: `ORGANON_PROMPT_` and word characters.
fn delimiter_at(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("ORGANON_PROMPT_")?;
    let len = rest
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    (len > 0).then(|| &text[.."ORGANON_PROMPT_".len() + len])
}

/// `parsePromptHeredocCommand`, without a regex backreference: the command is the shortest
/// lead, the prompt runs to the last closing delimiter.
pub fn parse_heredoc_prompt(text: &str) -> Option<HeredocPrompt> {
    const ARGV_OPEN: &str = " \"$(cat <<'";
    const STDIN_OPEN: &str = " <<'";
    for (stdin, open) in [(false, ARGV_OPEN), (true, STDIN_OPEN)] {
        // The command is never empty; the first opening that parses wins, as the lazy lead does.
        for (at, _) in text.match_indices(open).filter(|(at, _)| *at > 0) {
            let after = &text[at + open.len()..];
            let Some(delimiter) = delimiter_at(after) else {
                continue;
            };
            let Some(body) = after[delimiter.len()..].strip_prefix("'\n") else {
                continue;
            };
            let close = if stdin {
                format!("\n{delimiter}")
            } else {
                format!("\n{delimiter}\n)\"")
            };
            let Some(end) = body.rfind(&close) else {
                continue;
            };
            let tail = &body[end + close.len()..];
            if (stdin && !tail.is_empty()) || tail.contains('\n') {
                continue;
            }
            let suffix = tail.strip_prefix(' ').unwrap_or(tail);
            return Some(HeredocPrompt {
                stdin,
                command: text[..at].to_owned(),
                prompt: body[..end].to_owned(),
                suffix: (!suffix.is_empty()).then(|| suffix.to_owned()),
            });
        }
    }
    None
}

/// `buildFishPromptCommandString`: the prompt read from a staged file that removes itself.
pub fn fish_prompt_command(parsed: &HeredocPrompt, file: &str) -> String {
    let path = quote_single(file);
    let full = match &parsed.suffix {
        Some(suffix) => format!("{} {suffix}", parsed.command),
        None => parsed.command.clone(),
    };
    if parsed.stdin {
        return format!("begin; command rm -f -- {path}; {full}; end < {path}");
    }
    let suffix = parsed
        .suffix
        .as_ref()
        .map(|s| format!(" {s}"))
        .unwrap_or_default();
    format!(
        "{} (begin; cat {path}; command rm -f -- {path}; end | string collect --allow-empty){suffix}",
        parsed.command
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// tests/terminal: host-service's launch functions ran on scenario.json for recording.json
    /// (re-record: `cd app/packages/host-service && bun ../../../app-rs/crates/host/tests/terminal/record.ts`).
    #[test]
    fn the_launch_matches_host_service_s_recording() {
        let scenario: Value =
            serde_json::from_str(include_str!("../../tests/terminal/scenario.json")).unwrap();
        let recording: Value =
            serde_json::from_str(include_str!("../../tests/terminal/recording.json")).unwrap();
        let root = tempfile::tempdir().unwrap();
        let mut homes = Vec::new();
        for (name, files) in scenario["homes"].as_object().unwrap() {
            let home = root.path().join(name);
            std::fs::create_dir_all(&home).unwrap();
            for (path, text) in files.as_object().unwrap() {
                let file = home.join(path);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, text.as_str().unwrap()).unwrap();
            }
            homes.push((name.clone(), home));
        }
        let home = |name: &str| homes.iter().find(|(n, _)| n == name).unwrap().1.clone();
        let anonymize = |value: Value| -> Value {
            let mut text = value.to_string();
            for (name, home) in &homes {
                text = text.replace(
                    &home.to_string_lossy().into_owned(),
                    &format!("<home:{name}>"),
                );
            }
            serde_json::from_str(&text).unwrap()
        };
        let env_of = |v: &Value| -> Env {
            v.as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
                .collect()
        };

        assert_eq!(
            json!(strip_runtime_env(env_of(&scenario["strip"]))),
            recording["strip"]
        );

        let mut launches = Vec::new();
        for (name, _) in &homes {
            for shell in scenario["shells"].as_array().unwrap() {
                let shell = shell.as_str().unwrap();
                let base = Env::from([
                    ("HOME".into(), "/Users/u".into()),
                    ("ZDOTDIR".into(), String::new()),
                ]);
                launches.push(json!({
                    "home": name,
                    "shell": shell,
                    "args": launch_args(shell, &home(name)),
                    "marker": expects_ready_marker(shell, &home(name)),
                    "bootstrap": bootstrap_env(shell, &base, &home(name)),
                }));
            }
        }
        // host-service lists the homes in the scenario's order; compare as sets of launches.
        let mut recorded = recording["launches"].as_array().unwrap().clone();
        let mut ours = anonymize(json!(launches)).as_array().unwrap().clone();
        let key = |v: &Value| format!("{}{}", v["home"], v["shell"]);
        recorded.sort_by_key(key);
        ours.sort_by_key(key);
        assert_eq!(ours, recorded);

        for (case, expected) in scenario["envs"]
            .as_array()
            .unwrap()
            .iter()
            .zip(recording["envs"].as_array().unwrap())
        {
            let s = |k: &str| case[k].as_str().unwrap_or_default();
            let home = home(s("home"));
            let env = build_env(
                &env_of(&case["baseEnv"]),
                &EnvParams {
                    shell: s("shell"),
                    home: Some(&home),
                    organization: s("organizationId"),
                    theme_type: case["themeType"].as_str(),
                    cwd: s("cwd"),
                    terminal: s("terminalId"),
                    workspace: s("workspaceId"),
                    workspace_path: s("workspacePath"),
                    root_path: s("rootPath"),
                    development: s("organonEnv") == "development",
                    hook_url: s("hostAgentHookUrl"),
                },
            );
            assert_eq!(&anonymize(json!(env)), expected, "{case}");
        }

        for recorded in recording["prompts"].as_array().unwrap() {
            let parsed = parse_heredoc_prompt(recorded["text"].as_str().unwrap()).unwrap();
            let mut ours = json!({
                "transport": if parsed.stdin { "stdin" } else { "argv" },
                "command": parsed.command,
                "prompt": parsed.prompt,
            });
            if let Some(suffix) = &parsed.suffix {
                ours["suffix"] = suffix.as_str().into();
            }
            assert_eq!(ours, recorded["parsed"]);
            assert_eq!(
                fish_prompt_command(&parsed, "/tmp/organon-launch-prompt-t.txt"),
                recorded["fish"].as_str().unwrap()
            );
        }
        let multibyte =
            parse_heredoc_prompt("é <<'ORGANON_PROMPT_1'\nü\nORGANON_PROMPT_1").unwrap();
        assert_eq!(
            (multibyte.command.as_str(), multibyte.prompt.as_str()),
            ("é", "ü")
        );
        for text in scenario["notPrompts"].as_array().unwrap() {
            assert_eq!(parse_heredoc_prompt(text.as_str().unwrap()), None, "{text}");
        }

        for (chunks, expected) in scenario["scans"]
            .as_array()
            .unwrap()
            .iter()
            .zip(recording["scans"].as_array().unwrap())
        {
            let mut scan = super::super::shell::MarkerScan::default();
            let ours: Vec<Value> = chunks
                .as_array()
                .unwrap()
                .iter()
                .map(|chunk| {
                    let (out, matched) = scan.scan(chunk.as_str().unwrap().as_bytes());
                    json!({"output": String::from_utf8(out).unwrap(), "matched": matched})
                })
                .collect();
            assert_eq!(json!(ours), *expected, "{chunks}");
        }
    }

    #[test]
    fn the_shell_is_the_account_s_then_the_snapshot_s() {
        let base = Env::from([("SHELL".into(), " /bin/bash ".into())]);
        assert_eq!(launch_shell(Some("/bin/zsh".into()), &base), "/bin/zsh");
        assert_eq!(launch_shell(Some("  ".into()), &base), "/bin/bash");
        assert_eq!(launch_shell(None, &Env::new()), "/bin/sh");
        assert_eq!(
            utf8_locale(&Env::from([("LANG".into(), "C".into())])),
            "en_US.UTF-8"
        );
    }

    #[test]
    fn a_token_binds_its_terminal() {
        let token = attribution_token("t1");
        assert_eq!(token.len(), 64);
        assert_eq!(token, attribution_token("t1"));
        assert_ne!(token, attribution_token("t2"));
    }
}
