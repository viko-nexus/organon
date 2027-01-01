//! The `organon` CLI in Rust (phase 30, D-135): the command tree of `app/packages/cli`, parsed
//! and printed as cli-framework's runner does. Ported command by command; until step 30-11 the
//! TS CLI is the one that ships.

mod clack;
pub mod commands;
mod context;
mod help;
mod host;
mod org;
pub mod output;
pub mod parse;
pub mod schema;
pub mod spec;

use std::collections::BTreeMap;
use std::io::Write;

use organon_host_client::{CliError, trpc};
use serde_json::Value;

use crate::output::{Flags, Outcome};
use crate::parse::Parsed;

/// `process.exitCode`: a command that prints its result and still fails sets it.
static EXIT_CODE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

pub(crate) fn set_exit_code(code: i32) {
    EXIT_CODE.store(code, std::sync::atomic::Ordering::Relaxed);
}

/// The TS CLI's version (its package.json), which this crate's version follows.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const NAME: &str = "organon";

/// The process environment, passed in so that tests never touch their own.
#[derive(Debug, Clone, Default)]
pub struct Env {
    vars: BTreeMap<String, String>,
    /// Whether stdout is a terminal (`process.stdout.isTTY`).
    pub stdout_tty: bool,
}

impl Env {
    pub fn from_process() -> Self {
        use std::io::IsTerminal;
        Self {
            vars: std::env::vars_os()
                .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
                .collect(),
            stdout_tty: std::io::stdout().is_terminal(),
        }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.vars.get(key).map(String::as_str)
    }

    /// Set and, once trimmed, not empty.
    pub fn trimmed(&self, key: &str) -> Option<&str> {
        self.get(key).map(str::trim).filter(|v| !v.is_empty())
    }

    pub fn vars(&self) -> &BTreeMap<String, String> {
        &self.vars
    }

    /// `resolveAppHomeDir()`.
    pub fn app_home(&self) -> std::path::PathBuf {
        organon_host_client::app_home(|key| self.get(key).map(str::to_owned))
    }
}

impl<const N: usize> From<[(&str, &str); N]> for Env {
    fn from(pairs: [(&str, &str); N]) -> Self {
        Self {
            vars: pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            stdout_tty: false,
        }
    }
}

/// Why a command failed: its own refusal, or a tRPC call that failed.
#[derive(Debug)]
pub enum Failure {
    Cli(CliError),
    Trpc(trpc::Error),
}

impl From<CliError> for Failure {
    fn from(error: CliError) -> Self {
        Self::Cli(error)
    }
}

impl From<trpc::Error> for Failure {
    fn from(error: trpc::Error) -> Self {
        Self::Trpc(error)
    }
}

/// `formatError` (runner.ts): the message and hint printed for a failure.
pub fn format_error(failure: &Failure) -> (String, Option<String>) {
    let error = match failure {
        Failure::Cli(error) => return (error.message.clone(), error.hint.clone()),
        Failure::Trpc(error) => error,
    };
    let (message, data, status) = match error {
        trpc::Error::Transport(_) | trpc::Error::Timeout(_) => {
            return (
                "Could not connect to API".into(),
                Some("Is the API running?".into()),
            );
        }
        trpc::Error::Http { .. } => return (error.to_string(), None),
        trpc::Error::Trpc {
            message,
            data,
            http_status,
        } => (message, data, *http_status),
    };
    let code = error.code();
    if code == Some("UNAUTHORIZED") || (code.is_none() && status == Some(401)) {
        return (
            "Session expired".into(),
            Some("Run it in an Organon terminal, or pass --api-key".into()),
        );
    }
    if let Some(plan) = data
        .get("requiredPlan")
        .and_then(Value::as_str)
        .filter(|p| !p.is_empty())
    {
        let tier = if plan == "enterprise" {
            "Enterprise"
        } else {
            "Pro"
        };
        return (
            message.clone(),
            Some(format!(
                "Needs the {tier} plan. See Settings → Billing in the app."
            )),
        );
    }
    if code == Some("NOT_FOUND") {
        let message = if message.is_empty() {
            "Not found"
        } else {
            message
        };
        return (message.to_owned(), None);
    }
    if code == Some("FETCH_ERROR") || message.contains("fetch failed") {
        return (
            "Could not connect to API".into(),
            Some("Is the API running?".into()),
        );
    }
    (zod_issues(message).unwrap_or_else(|| message.clone()), None)
}

/// `formatZodIssues`: a message that is a JSON array of zod issues, one `path: message` a line.
fn zod_issues(message: &str) -> Option<String> {
    let trimmed = message.trim();
    if !trimmed.starts_with('[') {
        return None;
    }
    let issues: Vec<Value> = serde_json::from_str(trimmed).ok()?;
    if issues.is_empty() {
        return None;
    }
    let mut lines = Vec::new();
    for issue in issues {
        let issue = issue.as_object()?;
        let path = issue
            .get("path")
            .and_then(Value::as_array)
            .filter(|p| !p.is_empty())
            .map(|p| {
                p.iter()
                    .map(|s| match s {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join(".")
            })
            .unwrap_or_else(|| "input".into());
        let text = issue
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("invalid value");
        lines.push(format!("{path}: {text}"));
    }
    Some(lines.join("\n"))
}

/// Runs one command line; the exit code.
pub async fn run(argv: &[String], env: &Env, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let root = commands::tree();
    let invocation = match parse::parse(&root, argv, env, commands::TS_ROOT_NAMES) {
        Ok(Parsed::Print(text)) => {
            write(out, &format!("{text}\n"));
            return 0;
        }
        Ok(Parsed::Run(invocation)) => invocation,
        Err(error) => return report(err, &Failure::Cli(error)),
    };
    let quiet = invocation.boolean("quiet").unwrap_or(false);
    // Agent-mode auto-JSON only when --quiet wasn't passed; --quiet beats it.
    let json = invocation
        .boolean("json")
        .unwrap_or(!quiet && output::is_agent_mode(env));
    match commands::run(&invocation, env, out).await {
        Ok(outcome) => {
            if let Some(text) = output::format(&outcome, &Flags { json, quiet })
                && !text.is_empty()
            {
                let raw = matches!(outcome, Outcome::Raw(_));
                write(out, &if raw { text } else { format!("{text}\n") });
            }
            EXIT_CODE.swap(0, std::sync::atomic::Ordering::Relaxed)
        }
        Err(failure) => {
            if json
                && let Failure::Cli(CliError {
                    data: Some(data), ..
                }) = &failure
            {
                write(out, &format!("{}\n", output::stringify_pretty(data)));
            }
            report(err, &failure)
        }
    }
}

/// `handleError`: `Error:` and `Hint:` lines on stderr, exit 1.
fn report(err: &mut dyn Write, failure: &Failure) -> i32 {
    let (message, hint) = format_error(failure);
    let mut text = format!("Error: {message}\n");
    if let Some(hint) = hint {
        text.push_str(&format!("Hint: {hint}\n"));
    }
    write(err, &text);
    1
}

/// A reader that stopped early (`organon schema | head`) is not an error.
fn write(to: &mut dyn Write, text: &str) {
    let _ = to.write_all(text.as_bytes()).and_then(|()| to.flush());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn trpc(message: &str, data: Value, status: u16) -> Failure {
        Failure::Trpc(trpc::Error::Trpc {
            message: message.into(),
            data,
            http_status: Some(status),
        })
    }

    #[test]
    fn errors_are_worded_as_format_error_words_them() {
        let pair = |m: &str, h: Option<&str>| (m.to_owned(), h.map(str::to_owned));
        assert_eq!(
            format_error(&trpc("x", json!({ "code": "UNAUTHORIZED" }), 401)),
            pair(
                "Session expired",
                Some("Run it in an Organon terminal, or pass --api-key")
            )
        );
        assert_eq!(
            format_error(&trpc(
                "Unable to transform response from server",
                Value::Null,
                401
            )),
            pair(
                "Session expired",
                Some("Run it in an Organon terminal, or pass --api-key")
            )
        );
        assert_eq!(
            format_error(&trpc("", json!({ "code": "NOT_FOUND" }), 404)),
            pair("Not found", None)
        );
        assert_eq!(
            format_error(&trpc(
                r#"[{"path":["id"],"message":"Required"},{"path":[],"message":"Bad"}]"#,
                json!({ "code": "BAD_REQUEST" }),
                400
            )),
            pair("id: Required\ninput: Bad", None)
        );
        assert_eq!(
            format_error(&Failure::Trpc(trpc::Error::Transport("refused".into()))),
            pair("Could not connect to API", Some("Is the API running?"))
        );
    }

    async fn run_capture(args: &[&str], env: &Env) -> (i32, String, String) {
        let argv: Vec<String> = std::iter::once("organon")
            .chain(args.iter().copied())
            .map(str::to_owned)
            .collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&argv, env, &mut out, &mut err).await;
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[tokio::test]
    async fn version_and_parse_errors() {
        let env = Env::default();
        assert_eq!(
            run_capture(&["--version"], &env).await,
            (0, format!("{VERSION}\n"), String::new())
        );
        assert_eq!(
            run_capture(&["schema", "--nope"], &env).await,
            (1, String::new(), "Error: Unknown option: --nope\n".into())
        );
    }
}
