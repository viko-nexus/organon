//! The two ways the pull request runtime asks GitHub: the user's `gh` (`execGh`), and the REST
//! and GraphQL API with the host's credential (Octokit). Tests swap both for a fake.

#[cfg(test)]
use std::collections::{BTreeMap, HashMap};
use std::process::Stdio;
#[cfg(test)]
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use super::gate::Failure;

/// `execGh`'s limits: 10 seconds, and 10 MB on each of stdout and stderr.
const GH_TIMEOUT: Duration = Duration::from_secs(10);
const GH_MAX_OUTPUT: usize = 10 * 1024 * 1024;
/// Octokit's own `request` has no time limit; this one keeps a hung socket from holding a
/// lookup's cache entry forever.
const API_TIMEOUT: Duration = Duration::from_secs(60);

/// A call to the API, as Octokit makes it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Api {
    /// A GET of `path` with these query parameters.
    Get {
        path: String,
        query: Vec<(String, String)>,
    },
    /// `octokit.graphql(query, variables)`; answers the `data` it unwraps.
    GraphQl { query: String, variables: String },
}

pub trait GitHub: Send + Sync {
    /// `gh` with these arguments: its stdout, or its failure as `execFile` reports it.
    fn gh(&self, args: Vec<String>) -> BoxFuture<'static, Result<String, Failure>>;
    /// The API with the host's credential: the JSON answer.
    fn api(&self, call: Api) -> BoxFuture<'static, Result<Value, Failure>>;
}

/// The user's `gh` and GitHub's API, as host-service reaches them.
pub struct System {
    pub api_url: String,
}

static CLIENT: std::sync::LazyLock<Option<reqwest::Client>> = std::sync::LazyLock::new(|| {
    reqwest::Client::builder()
        .user_agent("organon-next-host")
        .no_proxy()
        .timeout(API_TIMEOUT)
        .build()
        .ok()
});

impl GitHub for System {
    fn gh(&self, args: Vec<String>) -> BoxFuture<'static, Result<String, Failure>> {
        Box::pin(run_gh(args))
    }

    fn api(&self, call: Api) -> BoxFuture<'static, Result<Value, Failure>> {
        let api_url = self.api_url.clone();
        Box::pin(async move { call_api(&api_url, call).await })
    }
}

async fn run_gh(args: Vec<String>) -> Result<String, Failure> {
    let env = crate::git_env::tool_env().await;
    let mut command = tokio::process::Command::new("gh");
    command
        .args(&args)
        .env_clear()
        .envs(&env)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    for key in crate::git_binary::PRIVATE_ENV {
        command.env_remove(key);
    }
    let command_line = format!("gh {}", args.join(" "));
    let output = match tokio::time::timeout(GH_TIMEOUT, command.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(Failure {
                code: Some("ENOENT"),
                ..Failure::other("spawn gh ENOENT")
            });
        }
        Ok(Err(e)) => return Err(Failure::other(format!("spawn gh: {e}"))),
        Err(_) => {
            return Err(Failure {
                killed: true,
                ..Failure::other(format!("Command failed: {command_line}\n"))
            });
        }
    };
    if output.stdout.len() > GH_MAX_OUTPUT || output.stderr.len() > GH_MAX_OUTPUT {
        return Err(Failure {
            code: Some("ERR_CHILD_PROCESS_STDIO_MAXBUFFER"),
            ..Failure::other("stdout maxBuffer length exceeded")
        });
    }
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if output.status.success() {
        return Ok(stdout);
    }
    Err(Failure {
        message: format!("Command failed: {command_line}\n{stderr}"),
        exit_code: output.status.code(),
        killed: false,
        stderr: Some(stderr),
        stdout: Some(stdout),
        ..Failure::default()
    })
}

/// A query value as `URLSearchParams` would carry it, but with `%20` for a space.
fn encode(value: &str) -> String {
    const QUERY: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');
    percent_encoding::utf8_percent_encode(value, QUERY).to_string()
}

/// Octokit's GraphQL endpoint for a REST base URL: `…/api/v3` on GitHub Enterprise.
fn graphql_url(api_url: &str) -> String {
    let base = api_url.trim_end_matches('/');
    match base.strip_suffix("/api/v3") {
        Some(host) => format!("{host}/api/graphql"),
        None => format!("{base}/graphql"),
    }
}

fn transport_failure(error: &reqwest::Error) -> Failure {
    let mut message = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(inner) = source {
        message = inner.to_string();
        source = inner.source();
    }
    let code = if error.is_timeout() {
        "ETIMEDOUT"
    } else if error.is_connect() {
        "ECONNREFUSED"
    } else {
        "UND_ERR_SOCKET"
    };
    Failure {
        code: Some(code),
        ..Failure::other(message)
    }
}

async fn call_api(api_url: &str, call: Api) -> Result<Value, Failure> {
    let Some(token) = crate::git_env::github_token().await else {
        return Err(Failure {
            no_token: true,
            ..Failure::other("No GitHub credential found")
        });
    };
    let Some(client) = CLIENT.as_ref() else {
        return Err(Failure::other("no HTTP client"));
    };
    let request = match &call {
        Api::Get { path, query } => {
            let query: Vec<String> = query
                .iter()
                .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
                .collect();
            let separator = if query.is_empty() { "" } else { "?" };
            client.get(format!(
                "{}{path}{separator}{}",
                api_url.trim_end_matches('/'),
                query.join("&")
            ))
        }
        Api::GraphQl { query, variables } => {
            let variables: Value = serde_json::from_str(variables).unwrap_or_else(|_| json!({}));
            client
                .post(graphql_url(api_url))
                .header("content-type", "application/json; charset=utf-8")
                .body(json!({ "query": query, "variables": variables }).to_string())
        }
    };
    let authorization = if token.split('.').count() == 3 {
        format!("bearer {token}")
    } else {
        format!("token {token}")
    };
    let response = request
        .header("accept", "application/vnd.github.v3+json")
        .header("authorization", authorization)
        .send()
        .await
        .map_err(|e| transport_failure(&e))?;
    let status = response.status().as_u16();
    let reset = response
        .headers()
        .get("x-ratelimit-reset")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let body = response.bytes().await.map_err(|e| transport_failure(&e))?;
    let json: Option<Value> = serde_json::from_slice(&body).ok();
    if !(200..300).contains(&status) {
        let message = json
            .as_ref()
            .and_then(|j| j.get("message"))
            .and_then(Value::as_str)
            .map_or_else(|| format!("HTTP {status}"), str::to_owned);
        return Err(Failure {
            status: Some(status),
            rate_limit_reset: reset.map(Into::into),
            ..Failure::other(message)
        });
    }
    let json = json.ok_or_else(|| Failure::other("GitHub answered with text that is not JSON"))?;
    match call {
        Api::Get { .. } => Ok(json),
        Api::GraphQl { .. } => {
            if let Some(errors) = json.get("errors").filter(|e| !e.is_null()) {
                return Err(Failure::other(format!(
                    "Request failed due to following response errors: {errors}"
                )));
            }
            Ok(json.get("data").cloned().unwrap_or(Value::Null))
        }
    }
}

/// Canned answers, keyed by the call, and a record of every call made. A `gh` call with
/// `--include` is answered from the same call without it, as a 200 with no ETag.
#[cfg(test)]
#[derive(Default)]
pub struct Fake {
    gh: Mutex<HashMap<Vec<String>, Result<String, Failure>>>,
    api: Mutex<BTreeMap<Api, Result<Value, Failure>>>,
    pub calls: Mutex<Vec<String>>,
}

#[cfg(test)]
impl Fake {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn answer_gh(&self, args: &[&str], answer: Result<String, Failure>) {
        let args = args.iter().map(|a| (*a).to_owned()).collect();
        self.gh
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(args, answer);
    }

    pub fn answer_api(&self, call: Api, answer: Result<Value, Failure>) {
        self.api
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(call, answer);
    }

    pub fn take_calls(&self) -> Vec<String> {
        std::mem::take(&mut *self.calls.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[cfg(test)]
impl GitHub for Fake {
    fn gh(&self, args: Vec<String>) -> BoxFuture<'static, Result<String, Failure>> {
        let mut plain = Vec::new();
        let mut include = false;
        let mut rest = args.iter();
        while let Some(arg) = rest.next() {
            match arg.as_str() {
                "--include" => include = true,
                "--header" => {
                    rest.next();
                }
                _ => plain.push(arg.clone()),
            }
        }
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!("gh {}", plain.join(" ")));
        let answer = self
            .gh
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&plain)
            .cloned()
            .unwrap_or_else(|| {
                Err(Failure::other(format!(
                    "no canned answer for gh {}",
                    plain.join(" ")
                )))
            });
        let answer = match answer {
            Ok(body) if include => Ok(format!(
                "HTTP/2.0 200 OK\nContent-Type: application/json\n\n{body}"
            )),
            other => other,
        };
        Box::pin(async move { answer })
    }

    fn api(&self, call: Api) -> BoxFuture<'static, Result<Value, Failure>> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!("api {call:?}"));
        let answer = self
            .api
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&call)
            .cloned()
            .unwrap_or_else(|| Err(Failure::other(format!("no canned answer for {call:?}"))));
        Box::pin(async move { answer })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphql_lives_beside_the_rest_api() {
        assert_eq!(
            graphql_url("https://api.github.com"),
            "https://api.github.com/graphql"
        );
        assert_eq!(
            graphql_url("https://ghe.example/api/v3/"),
            "https://ghe.example/api/graphql"
        );
    }
}
