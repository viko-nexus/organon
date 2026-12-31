//! The shell command a terminal agent launches with (phase 13, 6-4e-2a): host-service's
//! `buildTerminalAgentLaunch` (trpc/router/agents/agents.ts), the model, effort and mode
//! catalogs (shared `agent-models.ts`) and the prompt builders (shared `agent-prompt-launch.ts`).
//! Nothing calls it yet: `agents.run` joins it in 6-4e-2b.
//!
//! The catalogs come from `agent_launch_catalog.json`, which `app-rs/scripts/agent-launch.ts`
//! writes from the TypeScript original; CI fails when it is stale.

use super::harness_sessions::{self, SessionRef};
use super::persistence::{self, AgentConfig};
use crate::procedures::attachments::{self, PathHandOut};
use crate::terminal::launch::quote_single;
use crate::terminal::sanitize_prompt_for_pty;
use regex::Regex;
use rusqlite::{Connection, OptionalExtension};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

/// `FORK_SESSION_ID_TOKEN` (shared `agent-definition.ts`).
const FORK_SESSION_ID_TOKEN: &str = "{sessionId}";
const INSTRUCTIONS_FILE: &str = "claude-instructions.md";

#[derive(Deserialize)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelSupport {
    preset_id: String,
    model_flag: Option<String>,
    model_env: Option<String>,
    models: Vec<Id>,
}

#[derive(Deserialize)]
struct EffortOption {
    id: String,
    models: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EffortSupport {
    preset_id: String,
    effort_flag: Option<String>,
    effort_value_prefix: Option<String>,
    efforts: Vec<EffortOption>,
    model_variants: Option<HashMap<String, HashMap<String, String>>>,
    #[serde(default)]
    requires_model: bool,
}

#[derive(Deserialize)]
struct ModeOption {
    id: String,
    args: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModeSupport {
    preset_id: String,
    modes: Vec<ModeOption>,
}

#[derive(Deserialize)]
struct Catalog {
    models: Vec<ModelSupport>,
    efforts: Vec<EffortSupport>,
    modes: Vec<ModeSupport>,
}

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("agent_launch_catalog.json")).expect("valid catalog")
});

fn model_support(preset: &str) -> Option<&'static ModelSupport> {
    CATALOG.models.iter().find(|s| s.preset_id == preset)
}

fn effort_support(preset: &str) -> Option<&'static EffortSupport> {
    CATALOG.efforts.iter().find(|s| s.preset_id == preset)
}

fn mode_support(preset: &str) -> Option<&'static ModeSupport> {
    CATALOG.modes.iter().find(|s| s.preset_id == preset)
}

/// A JavaScript truthy string.
fn given(value: Option<&str>) -> Option<&str> {
    value.filter(|v| !v.is_empty())
}

/// `resolveAgentLaunchPresetId`: an `omp` executable gets OMP's controls whatever its preset.
pub fn launch_preset_id(preset: &str, command: &str) -> String {
    let token = crate::js::trim(command)
        .split(crate::js::is_space)
        .next()
        .unwrap_or_default();
    let executable = token
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    if executable == "omp" || executable == "omp.exe" {
        "omp".into()
    } else {
        preset.into()
    }
}

/// `getAgentEfforts`: the efforts offered next to `model`.
fn efforts(preset: &str, model: Option<&str>) -> Vec<&'static EffortOption> {
    let Some(support) = effort_support(preset) else {
        return Vec::new();
    };
    let selected = model
        .filter(|m| model_support(preset).is_some_and(|s| s.models.iter().any(|o| o.id == *m)));
    if support.requires_model && selected.is_none() {
        return Vec::new();
    }
    if let Some(variants) = &support.model_variants {
        let Some(ladder) = selected.and_then(|m| variants.get(m)) else {
            return Vec::new();
        };
        return support
            .efforts
            .iter()
            .filter(|e| ladder.contains_key(&e.id))
            .collect();
    }
    support
        .efforts
        .iter()
        .filter(|e| match (&e.models, selected) {
            (Some(models), Some(m)) => models.iter().any(|x| x == m),
            _ => true,
        })
        .collect()
}

/// `buildAgentEffortArgs`.
fn effort_args(preset: &str, effort: Option<&str>, model: Option<&str>) -> Vec<String> {
    let Some(effort) = given(effort) else {
        return Vec::new();
    };
    let Some(flag) = effort_support(preset).and_then(|s| s.effort_flag.as_ref()) else {
        return Vec::new();
    };
    if !efforts(preset, model).iter().any(|e| e.id == effort) {
        return Vec::new();
    }
    let prefix = effort_support(preset)
        .and_then(|s| s.effort_value_prefix.as_deref())
        .unwrap_or_default();
    vec![flag.clone(), format!("{prefix}{effort}")]
}

/// `buildAgentModeArgs`.
fn mode_args(preset: &str, mode: Option<&str>) -> Vec<String> {
    let Some(mode) = given(mode) else {
        return Vec::new();
    };
    mode_support(preset)
        .and_then(|s| s.modes.iter().find(|m| m.id == mode))
        .map(|m| m.args.clone())
        .unwrap_or_default()
}

/// `isCuratedAgentModel`: a picker entry, or a sibling id of one of its efforts.
fn is_curated_model(preset: &str, model: &str) -> bool {
    let Some(support) = model_support(preset) else {
        return false;
    };
    if support.models.iter().any(|o| o.id == model) {
        return true;
    }
    effort_support(preset)
        .and_then(|s| s.model_variants.as_ref())
        .is_some_and(|variants| {
            variants
                .values()
                .any(|ladder| ladder.values().any(|id| id == model))
        })
}

/// `buildAgentModelArgs`.
fn model_args(preset: &str, model: Option<&str>, effort: Option<&str>) -> Vec<String> {
    let Some(model) = given(model) else {
        return Vec::new();
    };
    let Some(flag) = model_support(preset).and_then(|s| s.model_flag.as_ref()) else {
        return Vec::new();
    };
    if !is_curated_model(preset, model) {
        return Vec::new();
    }
    let variant = given(effort).and_then(|effort| {
        effort_support(preset)?
            .model_variants
            .as_ref()?
            .get(model)?
            .get(effort)
    });
    vec![
        flag.clone(),
        variant.map_or(model, String::as_str).to_owned(),
    ]
}

/// `buildAgentModelEnv`.
fn model_env(preset: &str, model: Option<&str>) -> Vec<(String, String)> {
    let Some(model) = given(model) else {
        return Vec::new();
    };
    let Some(support) = model_support(preset) else {
        return Vec::new();
    };
    match &support.model_env {
        Some(key) if support.models.iter().any(|o| o.id == model) => {
            vec![(key.clone(), model.to_owned())]
        }
        _ => Vec::new(),
    }
}

fn ids<'a>(ids: impl Iterator<Item = &'a str>) -> String {
    ids.collect::<Vec<_>>().join(", ")
}

/// `validateAgentModelSelection`.
pub(crate) fn validate_model(preset: &str, label: &str, model: Option<&str>) -> Result<(), String> {
    let Some(model) = given(model) else {
        return Ok(());
    };
    let Some(support) = model_support(preset) else {
        return Err(format!(
            "{label} does not support a model override. Omit model to use the agent default."
        ));
    };
    if !is_curated_model(preset, model) {
        return Err(format!(
            "Unsupported model \"{model}\" for {label}. Choose one of: {}.",
            ids(support.models.iter().map(|o| o.id.as_str()))
        ));
    }
    Ok(())
}

/// A model the configuration itself serves, outside the catalog (`configServesModel`): a custom
/// provider's own `ANTHROPIC_MODEL`, or any name on 9Router, which routes its upstream names.
/// shortcut: 9Router's names are not checked against its own list, which only a network call
/// reads; check them here once the host keeps that list.
fn config_serves_model(config: &AgentConfig, preset: &str, model: &str) -> bool {
    if preset != "claude" || config.preset_id != "claude" {
        return false;
    }
    let env = |key: &str| config.env_value(key).filter(|v| !v.is_empty());
    if env(crate::procedures::provider_keys::KEY_ENV).is_some() {
        return env("ANTHROPIC_MODEL") == Some(model);
    }
    crate::procedures::agent_configs::nine_router_label(&config.label)
}

/// `validateConfigModelSelection`: `validate_model`, plus the models the configuration serves.
pub(crate) fn validate_config_model(
    config: &AgentConfig,
    preset: &str,
    model: Option<&str>,
) -> Result<(), String> {
    if given(model).is_some_and(|model| config_serves_model(config, preset, model)) {
        return Ok(());
    }
    validate_model(preset, &config.label, model)
}

/// `validateAgentEffortSelection`.
fn validate_effort(
    preset: &str,
    label: &str,
    effort: Option<&str>,
    model: Option<&str>,
) -> Result<(), String> {
    let Some(effort) = given(effort) else {
        return Ok(());
    };
    if effort_support(preset).is_none() {
        return Err(format!(
            "{label} does not support a reasoning effort override. Omit effort to use the agent default."
        ));
    }
    let model = given(model);
    let offered = efforts(preset, model);
    if offered.is_empty() {
        let with = model.map_or(" without a model".to_owned(), |m| {
            format!(" with model {m}")
        });
        return Err(format!(
            "{label} does not support a reasoning effort override{with}. Omit effort to use the agent default."
        ));
    }
    if !offered.iter().any(|e| e.id == effort) {
        let with = model.map_or(String::new(), |m| format!(" with model {m}"));
        return Err(format!(
            "Unsupported reasoning effort \"{effort}\" for {label}{with}. Choose one of: {}.",
            ids(offered.iter().map(|e| e.id.as_str()))
        ));
    }
    Ok(())
}

/// `acpStartModes` (chat/core/harness): the modes a chat of `preset` may start in.
fn chat_start_modes(preset: &str) -> Option<&'static [&'static str]> {
    match preset {
        "claude" => Some(&[
            "default",
            "acceptEdits",
            "auto",
            "plan",
            "bypassPermissions",
        ]),
        "codex" => Some(&["read-only", "workspace-write", "agent", "agent-full-access"]),
        "agy" => Some(&["default", "accept-edits", "auto", "plan"]),
        _ => None,
    }
}

/// `validateAgentModeSelection`: a chat takes its ACP start modes, where its agent has them.
pub(crate) fn validate_mode(
    preset: &str,
    label: &str,
    mode: Option<&str>,
    chat: bool,
) -> Result<(), String> {
    let Some(mode) = given(mode) else {
        return Ok(());
    };
    let modes: Vec<&str> = match chat_start_modes(preset).filter(|_| chat) {
        Some(modes) => modes.to_vec(),
        None => match mode_support(preset) {
            Some(support) => support.modes.iter().map(|m| m.id.as_str()).collect(),
            None => {
                return Err(format!(
                    "{label} does not support a launch mode override. Omit mode to use the agent default."
                ));
            }
        },
    };
    if !modes.contains(&mode) {
        return Err(format!(
            "Unsupported launch mode \"{mode}\" for {label}. Choose one of: {}.",
            modes.join(", ")
        ));
    }
    Ok(())
}

/// `validateAgentResumeSelection` and `validateAgentForkSelection`: `None` is `undefined`.
fn validate_session(
    label: &str,
    args: &[String],
    id: Option<&str>,
    (verb, field): (&str, &str),
) -> Result<(), String> {
    let Some(id) = id else {
        return Ok(());
    };
    if args.is_empty() {
        return Err(format!(
            "{label} does not support {verb} a session by id. Omit {field} to start a new session."
        ));
    }
    if crate::js::trim(&sanitize_prompt_for_pty(id)).is_empty() {
        let what = if verb == "resuming" { "resume" } else { "fork" };
        return Err(format!("Invalid {what} session id for {label}."));
    }
    Ok(())
}

// --- Shell text ---

/// `SAFE_SHELL_ARG`: a prompt or session id must never expand.
static SAFE_SHELL_ARG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_@+:,./-][A-Za-z0-9_@+=:,./-]*$").expect("valid"));
static SAFE_SHELL_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_@%+=:,./~-]+$").expect("valid"));

/// `buildArgvCommand`.
fn argv_command(argv: &[String]) -> String {
    argv.iter()
        .map(|v| {
            if SAFE_SHELL_ARG.is_match(v) {
                v.clone()
            } else {
                quote_single(v)
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `quoteShellToken`.
fn shell_token(value: &str) -> String {
    if value.is_empty() {
        "''".into()
    } else if SAFE_SHELL_TOKEN.is_match(value) {
        value.into()
    } else {
        quote_single(value)
    }
}

/// shell-quote 1.11's control operators all start with one of these.
fn is_control(c: char) -> bool {
    matches!(c, '&' | ';' | '(' | ')' | '|' | '<' | '>')
}

/// A character shell-quote's bareword takes: not a JavaScript `\s`, quote, `$` or META.
fn is_bare(c: char) -> bool {
    !crate::js::is_space(c) && !matches!(c, '\'' | '"' | '$') && !is_control(c)
}

/// The end of a `$'…'` body from the `$` at `at`: `Some(after the quote)` when it closes.
fn ansi_c_close(s: &[char], at: usize) -> Option<usize> {
    let mut i = at + 2;
    while i < s.len() {
        match s[i] {
            '\\' => i += 2,
            '\'' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

/// The end of one word chunk of shell-quote's chunker from `at`, if one starts there: a run of
/// atoms with nothing between them.
fn word_end(s: &[char], at: usize) -> Option<usize> {
    let mut end = at;
    while let Some(next) = atom_end(s, end) {
        end = next;
    }
    (end > at).then_some(end)
}

/// One atom at `i`: a `$'…'` quote, a bareword character or escape, or a quoted string.
fn atom_end(s: &[char], i: usize) -> Option<usize> {
    let c = *s.get(i)?;
    let next = s.get(i + 1).copied();
    match c {
        '$' if next == Some('\'') && ansi_c_close(s, i).is_some() => ansi_c_close(s, i),
        '\\' if next.is_some_and(|n| {
            matches!(n, '\'' | '"' | '$' | '\\' | ' ' | '\t') || is_control(n)
        }) =>
        {
            Some(i + 2)
        }
        '$' if next == Some('$') => Some(i + 2),
        '$' => Some(i + 1),
        '"' => {
            let mut j = i + 1;
            loop {
                match s.get(j) {
                    Some('\\') if j + 1 < s.len() => j += 2,
                    Some('"') => return Some(j + 1),
                    Some('\\') | None => return None,
                    Some(_) => j += 1,
                }
            }
        }
        '\'' => s[i + 1..]
            .iter()
            .position(|&x| x == '\'')
            .map(|p| i + p + 2),
        c if is_bare(c) => Some(i + 1),
        _ => None,
    }
}

enum Word {
    Plain,
    /// A glob or a comment: an object in shell-quote's output.
    Syntax,
    Comment,
}

/// `parseEnvVar`'s walk from the `$` at `i`: where the variable ends, or shell-quote's error.
fn env_var_end(s: &[char], i: usize) -> Result<usize, String> {
    let text = |from: usize, to: usize| s[from..to.min(s.len())].iter().collect::<String>();
    let i = i + 1;
    match s.get(i) {
        Some('{') => {
            let i = i + 1;
            if s.get(i) == Some(&'}') {
                return Err(format!("Bad substitution: {}", text(i - 2, i + 1)));
            }
            let mut depth = 1;
            let mut end = i;
            while depth > 0 && end < s.len() {
                if s[end] == '{' && end > 0 && s[end - 1] == '$' {
                    depth += 1;
                } else if s[end] == '}' {
                    depth -= 1;
                }
                end += 1;
            }
            if depth != 0 {
                return Err(format!("Bad substitution: {}", text(i, s.len())));
            }
            Ok(end - 1)
        }
        Some('*' | '@' | '#' | '?' | '$' | '!' | '-') => Ok(i),
        _ => {
            let word = |c: &char| c.is_ascii_alphanumeric() || *c == '_';
            match s[i.min(s.len())..].iter().position(|c| !word(c)) {
                None => Ok(s.len()),
                Some(p) => Ok(i + p - 1),
            }
        }
    }
}

/// The scanner shell-quote runs over one word chunk, as far as whether it is a string.
fn scan_word(s: &[char]) -> Result<Word, String> {
    let mut quote: Option<char> = None;
    let mut esc = false;
    let mut glob = false;
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        glob = glob || (quote.is_none() && (c == '*' || c == '?'));
        if esc {
            esc = false;
        } else if let Some(q) = quote {
            if c == q {
                quote = None;
            } else if q == '"' {
                if c == '\\' {
                    i += 1;
                } else if c == '$' {
                    i = env_var_end(s, i)?;
                }
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
        } else if is_control(c) {
            return Ok(Word::Syntax);
        } else if c == '#' {
            return Ok(Word::Comment);
        } else if c == '\\' {
            esc = true;
        } else if c == '$' && s.get(i + 1) == Some(&'\'') && ansi_c_close(s, i).is_some() {
            i = ansi_c_close(s, i).unwrap_or(s.len()) - 1;
        } else if c == '$' {
            i = env_var_end(s, i)?;
        }
        i += 1;
    }
    Ok(if glob { Word::Syntax } else { Word::Plain })
}

/// `hasShellSyntax`: whether shell-quote 1.11's `parse` returns anything but strings: an
/// operator, a glob or a comment. Its `Bad substitution` error comes back as `Err`.
fn has_shell_syntax(command: &str) -> Result<bool, String> {
    let s: Vec<char> = command.chars().collect();
    let mut found = false;
    let mut i = 0;
    while i < s.len() {
        if is_control(s[i]) {
            found = true;
            i += 1;
        } else if let Some(end) = word_end(&s, i) {
            match scan_word(&s[i..end])? {
                Word::Plain => {}
                Word::Syntax => found = true,
                // Every chunk after a comment is dropped unread.
                Word::Comment => return Ok(true),
            }
            i = end;
        } else {
            i += 1;
        }
    }
    Ok(found)
}

/// `agentCommandText`: a command with shell syntax and no args runs as written.
fn command_text(command: &str, args: &[String]) -> Result<String, String> {
    if args.is_empty() && has_shell_syntax(command)? {
        return Ok(command.into());
    }
    Ok(std::iter::once(command)
        .chain(args.iter().map(String::as_str))
        .map(shell_token)
        .collect::<Vec<_>>()
        .join(" "))
}

/// `envOverlayPrefix`.
fn env_overlay_prefix(env: &[(String, String)]) -> String {
    env.iter()
        .map(|(k, v)| format!("{k}={} ", quote_single(v)))
        .collect()
}

/// `{ ...a, ...b }`: a key keeps its first place and takes its last value.
fn spread(into: &mut Vec<(String, String)>, from: Vec<(String, String)>) {
    for (k, v) in from {
        match into.iter_mut().find(|(key, _)| *key == k) {
            Some(slot) => slot.1 = v,
            None => into.push((k, v)),
        }
    }
}

/// `text.replaceAll(token, replacement)` with a string replacement, whose `$$`, `$&`, `` $` ``
/// and `$'` patterns JavaScript expands for each match.
fn js_replace_all(text: &str, token: &str, replacement: &str) -> String {
    let mut out = String::new();
    let mut last = 0;
    for (at, _) in text.match_indices(token) {
        out.push_str(&text[last..at]);
        let mut chars = replacement.chars().peekable();
        while let Some(c) = chars.next() {
            match (c, chars.peek()) {
                ('$', Some('$')) => out.push('$'),
                ('$', Some('&')) => out.push_str(token),
                ('$', Some('`')) => out.push_str(&text[..at]),
                ('$', Some('\'')) => out.push_str(&text[at + token.len()..]),
                _ => {
                    out.push(c);
                    continue;
                }
            }
            chars.next();
        }
        last = at + token.len();
    }
    out.push_str(&text[last..]);
    out
}

/// `buildForkArgv`: the token is replaced inside each arg, or the id goes last.
fn fork_argv(args: &[String], id: &str) -> Vec<String> {
    let id = sanitize_prompt_for_pty(id);
    let mut replaced = false;
    let mut argv: Vec<String> = args
        .iter()
        .map(|arg| {
            if arg.contains(FORK_SESSION_ID_TOKEN) {
                replaced = true;
                js_replace_all(arg, FORK_SESSION_ID_TOKEN, &id)
            } else {
                arg.clone()
            }
        })
        .collect();
    if !replaced {
        argv.push(id);
    }
    argv
}

/// `buildAgentCommandString`: the agent, its launch args, and the prompt as an argv positional
/// or a heredoc on stdin. `random_id` names the heredoc's delimiter.
fn agent_command(
    config: &AgentConfig,
    raw_prompt: &str,
    model_args: &[String],
    resume: Option<&str>,
    fork: Option<&str>,
    random_id: &str,
) -> Result<String, String> {
    let prompt = sanitize_prompt_for_pty(raw_prompt);
    let mut base = model_args.to_vec();
    if let Some(id) = given(resume) {
        base.extend(config.resume_args.iter().cloned());
        base.push(sanitize_prompt_for_pty(id));
    }
    if let Some(id) = given(fork) {
        base.extend(fork_argv(&config.fork_args, id));
    }
    let head = command_text(&config.command, &config.args)?;
    let with_command = |argv: &[String]| {
        [head.clone(), argv_command(argv)]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    if prompt.is_empty() {
        return Ok(with_command(&base));
    }
    let mut argv = base;
    argv.extend(config.prompt_args.iter().cloned());
    if config.prompt_transport == "argv" {
        if config.prompt_args.is_empty() && prompt.starts_with('-') {
            argv.push("--".into());
        }
        argv.push(prompt);
        return Ok(with_command(&argv));
    }
    let mut delimiter = format!("ORGANON_PROMPT_{}", random_id.replace('-', ""));
    while prompt.contains(&delimiter) {
        delimiter.push_str("_X");
    }
    Ok(format!(
        "{} <<'{delimiter}'\n{prompt}\n{delimiter}",
        with_command(&argv)
    ))
}

// --- The launch ---

/// What `agents.run` passes the launch builder (`AgentRunInput`, the fields it reads).
#[derive(Default)]
pub struct LaunchInput<'a> {
    pub workspace_id: &'a str,
    pub agent: &'a str,
    pub prompt: &'a str,
    pub attachment_ids: &'a [String],
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub mode: Option<&'a str>,
    pub resume_session_id: Option<&'a str>,
    pub fork_session_id: Option<&'a str>,
}

/// Where the launch reads and writes outside `host.db`.
pub struct Places<'a> {
    /// The app's home folder, which holds the default account choice.
    pub app_home: Option<&'a Path>,
    /// The user's home folder, where the agents keep their sessions.
    pub home: &'a str,
    /// `getAttachmentsRoot()`.
    pub attachments: Option<&'a str>,
    /// Where `claude-instructions.md` goes: `HOST_MANIFEST_DIR` or `host/standalone`.
    pub instructions_dir: Option<&'a str>,
    pub random_id: &'a str,
}

#[derive(Debug, PartialEq)]
pub enum Refused {
    /// The original's own answer, which Rust does not give.
    Original,
    NotFound(String),
    BadRequest(String),
    Internal(String),
}

#[derive(Debug, PartialEq)]
pub struct Launch {
    pub full_command: String,
    pub label: String,
}

/// `agentLaunchEnv`: the default account's env under the config's own. A pointer the original
/// would fail to read is the original's to report.
pub fn agent_launch_env(
    conn: &Connection,
    app_home: Option<&Path>,
    config: &AgentConfig,
) -> anyhow::Result<Vec<(String, String)>> {
    let mut env = super::default_account_env(conn, app_home, &config.preset_id)?;
    spread(&mut env, config.env.clone());
    Ok(env)
}

/// `claudeInstructionArgs`: the owner's text for Claude, written next to `host.db`.
fn instruction_args(
    conn: &Connection,
    preset: &str,
    dir: Option<&str>,
) -> Result<Vec<String>, Refused> {
    if preset != "claude" {
        return Ok(Vec::new());
    }
    // A failed read or write is the original's to report, in its own words.
    let text = crate::native_chat::claude_instructions(conn).map_err(|_| Refused::Original)?;
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let dir = dir.ok_or(Refused::Original)?;
    let file = crate::node_path::join(&[dir, INSTRUCTIONS_FILE]);
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&file, text))
        .map_err(|_| Refused::Original)?;
    Ok(vec!["--append-system-prompt-file".into(), file])
}

/// `validateAgentLaunchOptions`: a launch's model, effort and mode, checked before a create
/// writes anything.
pub fn validate_launch_options(
    conn: &Connection,
    agent: &str,
    (model, effort, mode): (Option<&str>, Option<&str>, Option<&str>),
    chat: bool,
) -> Result<(), Refused> {
    if given(model).is_none() && given(effort).is_none() && given(mode).is_none() {
        return Ok(());
    }
    let config = persistence::resolve_agent_config(conn, agent)
        .map_err(|e| Refused::Internal(e.to_string()))?
        .ok_or_else(|| {
            Refused::NotFound(format!(
                "No host agent config matching '{agent}' (tried instance id then preset id)."
            ))
        })?;
    let preset = launch_preset_id(&config.preset_id, &config.command);
    let label = config.label.as_str();
    validate_config_model(&config, &preset, model).map_err(Refused::BadRequest)?;
    validate_effort(&preset, label, effort, model).map_err(Refused::BadRequest)?;
    validate_mode(&preset, label, mode, chat).map_err(Refused::BadRequest)
}

/// `buildTerminalAgentLaunch`: the shell command that runs the agent, checked the way the
/// original checks it, without creating a terminal.
pub fn terminal_launch(
    conn: &Connection,
    input: &LaunchInput<'_>,
    places: &Places<'_>,
) -> Result<Launch, Refused> {
    let db = |e: rusqlite::Error| Refused::Internal(e.to_string());
    let Some(config) = persistence::resolve_agent_config(conn, input.agent).map_err(db)? else {
        return Err(Refused::NotFound(format!(
            "No host agent config matching '{}' — the agent may have been removed or this host's agents were reset. Re-select an agent (or use a preset id like \"claude\").",
            input.agent
        )));
    };
    let preset = launch_preset_id(&config.preset_id, &config.command);
    let label = config.label.as_str();
    validate_config_model(&config, &preset, input.model).map_err(Refused::BadRequest)?;
    validate_effort(&preset, label, input.effort, input.model).map_err(Refused::BadRequest)?;
    validate_mode(&preset, label, input.mode, false).map_err(Refused::BadRequest)?;
    if given(input.resume_session_id).is_some() && given(input.fork_session_id).is_some() {
        return Err(Refused::BadRequest(
            "Choose either resumeSessionId or forkSessionId, not both.".into(),
        ));
    }
    validate_session(
        label,
        &config.resume_args,
        input.resume_session_id,
        ("resuming", "resumeSessionId"),
    )
    .map_err(Refused::BadRequest)?;
    validate_session(
        label,
        &config.fork_args,
        input.fork_session_id,
        ("forking", "forkSessionId"),
    )
    .map_err(Refused::BadRequest)?;

    let env = agent_launch_env(conn, places.app_home, &config).map_err(|_| Refused::Original)?;
    if let Some(fork) = given(input.fork_session_id) {
        // `validateForkSessionIsResolvable`: only a confident "gone" refuses.
        let worktree: Option<String> = conn
            .query_row(
                "select worktree_path from workspaces where id = ?1",
                [input.workspace_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        let found = harness_sessions::has_session(
            &SessionRef {
                agent_id: Some(config.preset_id.clone()),
                session_id: Some(fork.to_owned()),
                worktree_path: worktree,
                reported_path: None,
                env: env.iter().cloned().collect(),
            },
            places.home,
        );
        if found == Some(false) {
            return Err(Refused::BadRequest(format!(
                "{label} no longer has session {fork}, so there is nothing to fork. Start a new session instead."
            )));
        }
    }

    let mut files = Vec::new();
    for id in input.attachment_ids {
        let root = places.attachments.ok_or(Refused::Original)?;
        match attachments::hand_out_path(root, id).ok_or(Refused::Original)? {
            PathHandOut::Found { path, name } => {
                files.push(format!("- {}: {path}", name.unwrap_or_else(|| id.clone())));
            }
            PathHandOut::Missing => {
                return Err(Refused::NotFound(format!("Attachment not found: {id}")));
            }
        }
    }
    let prompt = if files.is_empty() {
        input.prompt.to_owned()
    } else {
        // `attachedFilesBlock` (chat-runtime harness/attachedFiles).
        format!(
            "{}\n\n# Attached files\n\nThe user attached these files. They are available on this host at:\n\n{}",
            input.prompt,
            files.join("\n")
        )
    };

    let mut args = model_args(&preset, input.model, input.effort);
    args.extend(effort_args(&preset, input.effort, input.model));
    args.extend(mode_args(&preset, input.mode));
    args.extend(instruction_args(conn, &preset, places.instructions_dir)?);
    let command = agent_command(
        &config,
        &prompt,
        &args,
        input.resume_session_id,
        input.fork_session_id,
        places.random_id,
    )
    .map_err(Refused::Internal)?;
    let mut env = env;
    spread(&mut env, model_env(&preset, input.model));
    Ok(Launch {
        full_command: format!("{}{command}", env_overlay_prefix(&env)),
        label: config.label,
    })
}

#[cfg(test)]
mod tests;
