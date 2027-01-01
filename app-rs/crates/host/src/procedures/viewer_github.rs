//! `viewerGithub.*` (phase 29-1, from desktop main's viewer-github router): GitHub as the person
//! at this machine, with their own login (`git_env::github_token`: `GH_TOKEN`, a git credential
//! helper, or `gh`). The token stays in this host: no answer carries it, and a relayed caller is
//! refused, so it never acts for a remote machine.
//!
//! The pull request reads and writes stay in `@organon/shared/pull-request-github`, which the
//! cloud API shares; the renderer runs them over `fetch`, the one call that reaches GitHub here.

use std::future::Future;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Map, Value, json};

use super::{Answer, Caller, Ctx};
use crate::trpc::{Call, Output, procedure_error};

/// Each miss runs `git credential fill` and `gh auth token`, and PR panes ask on every poll.
const MISSING_LOGIN_TTL: Duration = Duration::from_secs(30);
const ATTACHMENT_LOOKUP_TIMEOUT: Duration = Duration::from_secs(10);
const NO_LOGIN: &str = "No GitHub login on this machine";
const RELAYED: &str = "GitHub with this machine's login is only for callers on this machine.";
/// The request headers a caller may set; the host sets the rest, `authorization` included.
const FORWARDED_HEADERS: [&str; 2] = ["accept", "content-type"];
/// GitHub's own diff limit is 20,000 lines; an answer past this is refused, not held.
const MAX_RESPONSE_BYTES: usize = 20 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const GITHUB_API: &str = "https://api.github.com";

static ATTACHMENT_URL: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i)^https://github\.com/user-attachments/assets/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$").ok()
});

/// Signing reads the redirect itself, so this client follows none.
static NO_REDIRECT_CLIENT: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
    reqwest::Client::builder()
        .user_agent("organon-next-host")
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()
});

/// Follows a redirect only on the same origin (a renamed repository's `301`). Any other is
/// handed back to Octokit as GitHub's answer, so the token never goes to another host.
static API_CLIENT: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
    let same_origin = reqwest::redirect::Policy::custom(|attempt| {
        let first = attempt.previous().first().map(reqwest::Url::origin);
        if attempt.previous().len() < 10 && first == Some(attempt.url().origin()) {
            attempt.follow()
        } else {
            attempt.stop()
        }
    });
    reqwest::Client::builder()
        .user_agent("organon-next-host")
        .no_proxy()
        .redirect(same_origin)
        .build()
        .ok()
});

/// When a lookup last found no login; `None` after one found it.
#[derive(Default)]
struct Login(Mutex<Option<Instant>>);

static LOGIN: LazyLock<Login> = LazyLock::new(Login::default);

impl Login {
    /// The token, or `None` when there is none; a miss is remembered for [`MISSING_LOGIN_TTL`].
    async fn token<F: Future<Output = Option<String>>>(
        &self,
        now: Instant,
        lookup: impl FnOnce() -> F,
    ) -> Option<String> {
        let recent_miss = self
            .0
            .lock()
            .ok()
            .and_then(|since| *since)
            .is_some_and(|since| now.duration_since(since) < MISSING_LOGIN_TTL);
        if recent_miss {
            return None;
        }
        let token = lookup().await;
        if let Ok(mut since) = self.0.lock() {
            *since = token.is_none().then_some(now);
        }
        token
    }
}

fn error(code: &str, message: &str, path: &str) -> Answer {
    let (shape, meta) = procedure_error(code, message, path);
    Answer::Error(shape, meta)
}

/// `viewerGithub.status`: whether this machine has a GitHub login.
pub async fn status(call: Call, caller: Caller) -> Answer {
    if caller.relayed {
        return error("FORBIDDEN", RELAYED, &call.path);
    }
    let token = LOGIN
        .token(Instant::now(), crate::git_env::github_token)
        .await;
    Answer::Value(Output::json(json!({ "available": token.is_some() })))
}

/// `viewerGithub.getAttachmentUrl`: a private attachment's signed copy, or `null`.
pub async fn get_attachment_url(call: Call, caller: Caller) -> Answer {
    if caller.relayed {
        return error("FORBIDDEN", RELAYED, &call.path);
    }
    let Some(url) = attachment_input(&call) else {
        return error("BAD_REQUEST", "Not a GitHub attachment URL", &call.path);
    };
    let Some(token) = LOGIN
        .token(Instant::now(), crate::git_env::github_token)
        .await
    else {
        return Answer::Value(Output::json(json!({ "url": null })));
    };
    let signed = signed_attachment_url(&url, &token).await;
    Answer::Value(Output::json(json!({ "url": signed })))
}

fn attachment_input(call: &Call) -> Option<String> {
    let input = super::input::object(call)?;
    let url = input.get("url")?.as_str()?;
    ATTACHMENT_URL
        .as_ref()?
        .is_match(url)
        .then(|| url.to_owned())
}

/// `signedGithubAttachmentUrl`: with the viewer's token GitHub redirects to a signed copy that
/// loads anywhere for five minutes. `None` when the token can't see it or GitHub can't be reached.
async fn signed_attachment_url(url: &str, token: &str) -> Option<String> {
    let response = NO_REDIRECT_CLIENT
        .as_ref()?
        .head(url)
        .header("authorization", format!("Bearer {token}"))
        .timeout(ATTACHMENT_LOOKUP_TIMEOUT)
        .send()
        .await
        .ok()?;
    if !response.status().is_redirection() {
        return None;
    }
    let location = response.headers().get("location")?.to_str().ok()?;
    location
        .starts_with("https://")
        .then(|| location.to_owned())
}

/// What `viewerGithub.fetch` sends on: a request to GitHub's API, by path.
#[derive(Debug, PartialEq)]
struct Request {
    method: reqwest::Method,
    path: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
}

/// A `.` or `..` segment, written plain or percent-encoded: URL parsers resolve both, which
/// would step out of a prefix such as GitHub Enterprise's `/api/v3`.
fn has_dot_segment(path: &str) -> bool {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    path.split('/')
        .map(|segment| segment.to_ascii_lowercase().replace("%2e", "."))
        .any(|segment| segment == "." || segment == "..")
}

fn fetch_input(call: &Call) -> Option<Request> {
    let input = super::input::object_with_records(call, &["headers"])?;
    let method = match input.get("method")?.as_str()? {
        "GET" => reqwest::Method::GET,
        "POST" => reqwest::Method::POST,
        "PUT" => reqwest::Method::PUT,
        "PATCH" => reqwest::Method::PATCH,
        "DELETE" => reqwest::Method::DELETE,
        _ => return None,
    };
    let path = input.get("path")?.as_str()?;
    // A path only: `https://api.github.com` + `.evil.test/` would be another host, and URL
    // parsers read `\` as `/`.
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains('\\')
        || has_dot_segment(path)
    {
        return None;
    }
    let mut headers = Vec::new();
    match input.get("headers") {
        None => {}
        Some(Value::Object(given)) => {
            for (name, value) in given {
                let name = name.to_ascii_lowercase();
                if FORWARDED_HEADERS.contains(&name.as_str()) {
                    headers.push((name, value.as_str()?.to_owned()));
                }
            }
        }
        Some(_) => return None,
    }
    let body = match input.get("body") {
        None => None,
        Some(Value::String(body)) => Some(body.clone()),
        Some(_) => return None,
    };
    Some(Request {
        method,
        path: path.to_owned(),
        headers,
        body,
    })
}

/// `viewerGithub.fetch`: one request to GitHub's API with this machine's login, answered with
/// GitHub's status, headers and body as text (UTF-8, lossy: the API answers JSON or diffs). No login is `PRECONDITION_FAILED`; GitHub out of
/// reach is `SERVICE_UNAVAILABLE`.
pub async fn fetch(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    if caller.relayed {
        return error("FORBIDDEN", RELAYED, &call.path);
    }
    let Some(request) = fetch_input(&call) else {
        return Answer::Refused;
    };
    // A failed lookup is not kept, as `onGithub` read the token on every call.
    let Some(token) = crate::git_env::github_token().await else {
        return error("PRECONDITION_FAILED", NO_LOGIN, &call.path);
    };
    send(
        &ctx.github_api_url,
        &token,
        request,
        MAX_RESPONSE_BYTES,
        &call.path,
    )
    .await
}

/// `api` + `path`, only on `api`'s origin. `api` is GitHub's over https, or a loopback stand-in
/// (`ORGANON_GITHUB_API_URL` in tests).
fn target(api: &str, path: &str) -> Option<reqwest::Url> {
    let base = reqwest::Url::parse(api).ok()?;
    let loopback = matches!(base.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if api != GITHUB_API && !(base.scheme() == "http" && loopback) {
        return None;
    }
    let url = reqwest::Url::parse(&format!("{api}{path}")).ok()?;
    (url.origin() == base.origin() && url.username().is_empty() && url.password().is_none())
        .then_some(url)
}

async fn send(api: &str, token: &str, request: Request, limit: usize, path: &str) -> Answer {
    let Some(client) = API_CLIENT.as_ref() else {
        return error("INTERNAL_SERVER_ERROR", "No HTTP client", path);
    };
    let Some(url) = target(api, &request.path) else {
        return error("BAD_REQUEST", "Not a path on GitHub's API", path);
    };
    let mut builder = client
        .request(request.method, url)
        .timeout(REQUEST_TIMEOUT)
        .header(
            "authorization",
            super::github::authorization(super::github::bare_token(token)),
        );
    for (name, value) in request.headers {
        builder = builder.header(name, value);
    }
    if let Some(body) = request.body {
        builder = builder.body(body);
    }
    let response = match builder.send().await {
        Ok(response) => response,
        Err(fail) => {
            let code = if fail.is_connect() || fail.is_timeout() {
                "SERVICE_UNAVAILABLE"
            } else {
                "INTERNAL_SERVER_ERROR"
            };
            return error(code, &unreachable_message(&fail), path);
        }
    };
    let status = response.status().as_u16();
    let mut headers = Map::new();
    for (name, value) in response.headers() {
        // The body goes on as decoded text, so its length and encoding headers no longer hold.
        let framing = ["content-length", "content-encoding", "transfer-encoding"];
        if framing.contains(&name.as_str()) {
            continue;
        }
        if let Ok(value) = value.to_str() {
            headers.insert(name.as_str().to_owned(), json!(value));
        }
    }
    let too_large = || error("PAYLOAD_TOO_LARGE", "GitHub's answer is too large", path);
    if response
        .content_length()
        .is_some_and(|len| len > limit as u64)
    {
        return too_large();
    }
    let mut response = response;
    let mut body = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) if body.len() + chunk.len() > limit => return too_large(),
            Ok(Some(chunk)) => body.extend_from_slice(&chunk),
            Ok(None) => break,
            Err(fail) => return error("SERVICE_UNAVAILABLE", &unreachable_message(&fail), path),
        }
    }
    let body = String::from_utf8_lossy(&body).into_owned();
    Answer::Value(Output::json(json!({
        "status": status,
        "headers": headers,
        "body": body,
    })))
}

/// The innermost cause, as Octokit words a fetch that never reached GitHub.
fn unreachable_message(fail: &reqwest::Error) -> String {
    let mut source: &dyn std::error::Error = fail;
    while let Some(inner) = source.source() {
        source = inner;
    }
    source.to_string()
}

#[cfg(test)]
mod tests;
