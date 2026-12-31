//! `github.getWorkItem` (trpc/router/github/github.ts and work-item.ts, wave 5-4a): a pull
//! request or issue at a glance, for a chip's hover card, read from GitHub's REST API as
//! Octokit reads it, with the token `credentials.getToken("github.com")` finds.
//!
//! Rust answers an item and GitHub's 404. The rest goes to the original, which then asks
//! GitHub itself: input its zod refuses, no token, any other status (a rejected token and a rate
//! limit read the token's source and GitHub's headers), a network failure, and an answer whose
//! shape the original would turn into something else.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use regex::Regex;
use serde_json::{Map, Value, json};
use sha2::Digest;

use super::{Answer, Ctx};
use crate::trpc::{Call, Output, procedure_error};

/// `Number.MAX_SAFE_INTEGER`: zod's `int()` refuses past it.
const MAX_SAFE: i64 = 9_007_199_254_740_991;
const SUMMARY_UNITS: usize = 280;
const CACHE_TTL: Duration = Duration::from_secs(2 * 60);
const CACHE_LIMIT: usize = 200;
/// What `url-template` leaves as it is in a path value: the unreserved characters.
pub(super) const PATH_VALUE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

pub(super) static CLIENT: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
    // Node's `fetch` reads no proxy settings.
    reqwest::Client::builder()
        .user_agent("organon-next-host")
        .no_proxy()
        .build()
        .ok()
});

/// One item per credential, repository, kind and number, in the order first stored, as the
/// original's `Map`. Only items are kept: a failed lookup is not, there either.
#[derive(Default)]
struct Cache {
    items: HashMap<String, (Instant, Value)>,
    order: VecDeque<String>,
}

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Mutex::default);

fn cached(key: &str) -> Option<Value> {
    let cache = CACHE.lock().ok()?;
    let (at, item) = cache.items.get(key)?;
    (at.elapsed() < CACHE_TTL).then(|| item.clone())
}

/// Drops an entry whose refresh failed, as the original's failed promise does.
fn forget(key: &str) {
    if let Ok(mut cache) = CACHE.lock()
        && cache.items.remove(key).is_some()
    {
        cache.order.retain(|k| k != key);
    }
}

/// `at` is when the request started, as the original stamps its entry.
fn keep(key: String, item: Value, at: Instant) {
    let Ok(mut cache) = CACHE.lock() else {
        return;
    };
    if !cache.items.contains_key(&key) {
        cache.order.push_back(key.clone());
    }
    cache.items.insert(key, (at, item));
    if cache.items.len() > CACHE_LIMIT
        && let Some(oldest) = cache.order.pop_front()
    {
        cache.items.remove(&oldest);
    }
}

/// `credentialKey`: the token hashed, so a cached item answers only the credential that read it.
fn credential_key(token: &str) -> String {
    sha2::Sha256::digest(token.as_bytes())
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

static STEPS: LazyLock<Option<[(Regex, &'static str); 6]>> = LazyLock::new(|| {
    let space = r"[\t\n\x0B\x0C\r \x{a0}\x{1680}\x{2000}-\x{200a}\x{2028}\x{2029}\x{202f}\x{205f}\x{3000}\x{feff}]";
    let heading = format!(r"(?mR)^{space}{{0,3}}#{{1,6}}{space}+");
    let steps = [
        (r"<!--(?s:.)*?-->", " "),
        (r"```(?s:.)*?```", " "),
        (r"!\[[^\]]*\]\([^)]*\)", " "),
        (r"\[([^\]]+)\]\([^)]*\)", "${1}"),
        (r"<[^>]+>", " "),
        // CRLF mode: `^` follows `\r` and `\n` as JavaScript's does; U+2028 and U+2029 go to
        // the original before this runs.
        (heading.as_str(), ""),
    ];
    let mut built = Vec::new();
    for (pattern, with) in steps {
        built.push((Regex::new(pattern).ok()?, with));
    }
    built.try_into().ok()
});

/// `.replace(/(^|\s)_+|_+(?=\s|$)/g, "$1")`: underscores at the start or after a space, and
/// underscores before a space or the end, are dropped; the space stays.
fn drop_edge_underscores(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let run_end = |from: usize| {
        let mut end = from;
        while chars.get(end) == Some(&'_') {
            end += 1;
        }
        end
    };
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if i == 0 && c == '_' {
            i = run_end(i);
            continue;
        }
        if crate::js::is_space(c) && chars.get(i + 1) == Some(&'_') {
            out.push(c);
            i = run_end(i + 1);
            continue;
        }
        if c == '_' {
            let end = run_end(i);
            if end == chars.len() || crate::js::is_space(chars[end]) {
                i = end;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

fn collapse(text: &str, set: fn(char) -> bool, with: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_run = false;
    for c in text.chars() {
        if set(c) {
            if !in_run {
                out.push_str(with);
            }
            in_run = true;
        } else {
            out.push(c);
            in_run = false;
        }
    }
    out
}

/// `summarizeBody`: the body with markdown and markup taken out, cut to 280 UTF-16 units.
/// `None` where JavaScript's result differs in a way Rust cannot write: a line break JavaScript's
/// `^` knows and the regex does not, or a cut through a surrogate pair.
fn summarize_body(body: Option<&str>) -> Option<String> {
    let body = body.unwrap_or("");
    if body.contains(['\u{2028}', '\u{2029}']) {
        return None;
    }
    let mut text = body.to_owned();
    for (pattern, with) in STEPS.as_ref()? {
        text = pattern.replace_all(&text, *with).into_owned();
    }
    text.retain(|c| !matches!(c, '`' | '*' | '~'));
    let text = drop_edge_underscores(&text);
    let text = collapse(&text, |c| matches!(c, '>' | '|'), " ");
    let text = collapse(&text, crate::js::is_space, " ");
    let text = crate::js::trim(&text);
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= SUMMARY_UNITS {
        return Some(text.to_owned());
    }
    let cut = String::from_utf16(&units[..SUMMARY_UNITS]).ok()?;
    Some(format!("{}…", cut.trim_end_matches(crate::js::is_space)))
}

/// `person`: `null` for no user; a login and an avatar that are not strings go to the original.
fn person(user: Option<&Value>) -> Option<Value> {
    match user {
        None | Some(Value::Null) => Some(Value::Null),
        Some(Value::Object(user)) => {
            let login = user.get("login")?.as_str()?;
            let avatar = match user.get("avatar_url") {
                None | Some(Value::Null) => Value::Null,
                Some(Value::String(url)) => json!(url),
                Some(_) => return None,
            };
            Some(json!({ "login": login, "avatarUrl": avatar }))
        }
        Some(_) => None,
    }
}

/// `labelOf` over the item's labels.
fn labels(data: &Map<String, Value>) -> Option<Vec<Value>> {
    let text = |value: Option<&Value>| match value {
        None | Some(Value::Null) => Some(String::new()),
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => None,
    };
    data.get("labels")?
        .as_array()?
        .iter()
        .map(|label| match label {
            Value::String(name) => Some(json!({ "name": name, "color": "" })),
            Value::Object(label) => Some(json!({
                "name": text(label.get("name"))?,
                "color": text(label.get("color"))?,
            })),
            _ => None,
        })
        .collect()
}

/// `(data.assignees ?? []).flatMap(person)`.
fn assignees(data: &Map<String, Value>) -> Option<Vec<Value>> {
    let list = match data.get("assignees") {
        None | Some(Value::Null) => return Some(Vec::new()),
        Some(list) => list.as_array()?,
    };
    let mut people = Vec::new();
    for user in list {
        let who = person(Some(user))?;
        if !who.is_null() {
            people.push(who);
        }
    }
    Some(people)
}

/// `loadWorkItem`'s answer from the response's data; `None` where its shape is not GitHub's.
fn work_item(kind: &str, repo: &str, data: &Map<String, Value>) -> Option<Value> {
    let string = |key: &str| data.get(key).and_then(Value::as_str);
    let number = data
        .get("number")?
        .as_i64()
        .filter(|n| n.unsigned_abs() <= MAX_SAFE.unsigned_abs())?;
    let (url, title, updated) = (string("html_url")?, string("title")?, string("updated_at")?);
    let open = string("state")? == "open";
    let body = match data.get("body") {
        None | Some(Value::Null) => None,
        Some(Value::String(body)) => Some(body.as_str()),
        Some(_) => return None,
    };
    let summary = summarize_body(body)?;
    let author = person(data.get("user"))?;
    let (labels, assignees) = (labels(data)?, assignees(data)?);
    let (state, draft, reason, base, head) = if kind == "pr" {
        let branch = |key: &str| data.get(key)?.get("ref")?.as_str().map(str::to_owned);
        let state = match data.get("merged")?.as_bool()? {
            true => "merged",
            false if open => "open",
            false => "closed",
        };
        let draft = data.get("draft") == Some(&Value::Bool(true));
        (
            state,
            draft,
            Value::Null,
            json!(branch("base")?),
            json!(branch("head")?),
        )
    } else {
        let reason = match data.get("state_reason") {
            None | Some(Value::Null) => Value::Null,
            Some(Value::String(reason)) => json!(reason),
            Some(_) => return None,
        };
        let state = if open { "open" } else { "closed" };
        (state, false, reason, Value::Null, Value::Null)
    };
    Some(json!({
        "kind": kind,
        "repo": repo,
        "number": number,
        "url": url,
        "title": title,
        "state": state,
        "draft": draft,
        "stateReason": reason,
        "summary": summary,
        "author": author,
        "baseRefName": base,
        "headRefName": head,
        "labels": labels,
        "assignees": assignees,
        "updatedAt": updated,
    }))
}

/// What `githubRequestError` reads in an error's text as a rate limit, a rejected token or GitHub
/// out of reach (`isGithubRateLimitError`, `isGithubAuthError`, `UNREACHABLE_STDERR`), with
/// JavaScript's ASCII-only `/i` and `\b`. A message or 404 body holding one goes to the original.
static RECLASSIFIED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i-u)rate limit|bad credentials|\bhttp 401\b|error connecting to|check your internet connection|no such host|dial tcp|i/o timeout|connect timeout|tls handshake timeout|network is unreachable|connection refused|connection reset|getaddrinfo",
    )
    .ok()
});

fn reclassified(text: &str) -> bool {
    RECLASSIFIED.as_ref().is_none_or(|re| re.is_match(text))
}

/// `isJSONResponse`: the media types Octokit parses as JSON. Any other header, including one
/// with parameters its `content-type` parser might refuse, goes to the original.
const JSON_TYPES: [&str; 4] = [
    "application/json",
    "application/json; charset=utf-8",
    "application/scim+json",
    "application/scim+json; charset=utf-8",
];

/// `createTokenAuth`: a leading `token ` or `bearer ` dropped, then `bearer` for a JWT.
pub(super) fn bare_token(token: &str) -> &str {
    let lower = token.to_ascii_lowercase();
    for prefix in ["token", "bearer"] {
        if lower.starts_with(prefix) && token[prefix.len()..].starts_with(' ') {
            return token[prefix.len()..].trim_start_matches(' ');
        }
    }
    token
}

pub(super) fn authorization(token: &str) -> String {
    if token.split('.').count() == 3 {
        format!("bearer {token}")
    } else {
        format!("token {token}")
    }
}

enum Fetched {
    Data(Map<String, Value>),
    NotFound,
    Other,
}

/// `octokit.actions.downloadJobLogsForWorkflowRun`: the text GitHub redirects to, read as
/// `Response.text()` reads it. `None` for any other answer, which is the original's to write.
pub(super) async fn job_logs(ctx: &Ctx, owner: &str, repo: &str, job: u64) -> Option<String> {
    let token = crate::git_env::github_token().await?;
    let [owner, repo] = [owner, repo].map(|part| utf8_percent_encode(part, PATH_VALUE));
    let api = &ctx.github_api_url;
    let response = CLIENT
        .as_ref()?
        .get(format!(
            "{api}/repos/{owner}/{repo}/actions/jobs/{job}/logs"
        ))
        .header("accept", "application/vnd.github.v3+json")
        .header("authorization", authorization(bare_token(&token)))
        .send()
        .await
        .ok()?;
    let is_text = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/"));
    if !response.status().is_success() || !is_text {
        return None;
    }
    let body = response.bytes().await.ok()?;
    let body = body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&body);
    Some(String::from_utf8_lossy(body).into_owned())
}

/// `octokit.rest.issues.get`'s data, for a caller that words no error of its own.
pub(super) async fn issue(
    ctx: &Ctx,
    token: &str,
    owner: &str,
    repo: &str,
    number: u64,
) -> Option<Map<String, Value>> {
    let (owner, repo) = (
        utf8_percent_encode(owner, PATH_VALUE),
        utf8_percent_encode(repo, PATH_VALUE),
    );
    let path = format!("/repos/{owner}/{repo}/issues/{number}");
    match fetch(ctx, bare_token(token), &path).await {
        Fetched::Data(data) => Some(data),
        _ => None,
    }
}

/// `octokit.pulls.get` or `octokit.issues.get`: a JSON object on success, or GitHub's 404.
async fn fetch(ctx: &Ctx, token: &str, path: &str) -> Fetched {
    let Some(client) = CLIENT.as_ref() else {
        return Fetched::Other;
    };
    let response = client
        .get(format!("{}{path}", ctx.github_api_url))
        .header("accept", "application/vnd.github.v3+json")
        .header("authorization", authorization(token))
        .send()
        .await;
    let Ok(response) = response else {
        return Fetched::Other;
    };
    let status = response.status().as_u16();
    if status == 404 {
        // The 404's text is in the error the original reclassifies, through its cause.
        let body = response.bytes().await.unwrap_or_default();
        if reclassified(&String::from_utf8_lossy(&body)) {
            return Fetched::Other;
        }
        return Fetched::NotFound;
    }
    let json_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| JSON_TYPES.contains(&crate::js::trim(v).to_ascii_lowercase().as_str()));
    if !(200..300).contains(&status) || !json_type {
        return Fetched::Other;
    }
    // Octokit reads text that is not JSON as a string, which has none of the item's fields.
    let body = response.bytes().await.unwrap_or_default();
    match serde_json::from_slice::<Value>(&body) {
        Ok(Value::Object(data)) => Fetched::Data(data),
        _ => Fetched::Other,
    }
}

pub async fn get_work_item(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = super::input::object(&call) else {
        return Answer::Refused;
    };
    let text = |key| {
        input
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    };
    let (Some(owner), Some(repo), Some(kind), Some(number)) = (
        text("owner"),
        text("repo"),
        text("kind").filter(|k| matches!(*k, "pr" | "issue")),
        input
            .get("number")
            .and_then(Value::as_i64)
            .filter(|n| (1..=MAX_SAFE).contains(n)),
    ) else {
        return Answer::Refused;
    };
    let name = format!("{owner}/{repo}");
    let Some(token) = crate::git_env::github_token().await else {
        return Answer::Refused;
    };
    let token = bare_token(&token);
    let key = format!("{}:{name}#{kind}#{number}", credential_key(token));
    if let Some(item) = cached(&key) {
        return Answer::Value(Output::json(item));
    }
    let (owner_part, repo_part) = (
        utf8_percent_encode(owner, PATH_VALUE),
        utf8_percent_encode(repo, PATH_VALUE),
    );
    let path = match kind {
        "pr" => format!("/repos/{owner_part}/{repo_part}/pulls/{number}"),
        _ => format!("/repos/{owner_part}/{repo_part}/issues/{number}"),
    };
    // `githubRequestError` reads the message, which holds the names, before it reaches the caller.
    let not_found = |message: String| {
        if reclassified(&message) {
            return Answer::Refused;
        }
        let (shape, meta) = procedure_error("NOT_FOUND", &message, &call.path);
        Answer::Error(shape, meta)
    };
    let started = Instant::now();
    let fetched = fetch(&ctx, token, &path).await;
    if !matches!(fetched, Fetched::Data(_)) {
        forget(&key);
    }
    let data = match fetched {
        Fetched::Data(data) => data,
        Fetched::NotFound => {
            let what = if kind == "pr" {
                "Pull request"
            } else {
                "Issue"
            };
            return not_found(format!("{what} #{number} not found in {name}."));
        }
        Fetched::Other => return Answer::Refused,
    };
    if kind == "issue" {
        match data.get("pull_request") {
            None | Some(Value::Null) => {}
            Some(Value::Object(_)) => {
                forget(&key);
                return not_found(format!(
                    "#{number} in {name} is a pull request, not an issue."
                ));
            }
            Some(_) => return Answer::Refused,
        }
    }
    let Some(item) = work_item(kind, &name, &data) else {
        forget(&key);
        return Answer::Refused;
    };
    keep(key, item.clone(), started);
    Answer::Value(Output::json(item))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(body: &str) -> Option<String> {
        summarize_body(Some(body))
    }

    #[test]
    fn bodies_are_summarized_as_summarize_body_does() {
        assert_eq!(summarize_body(None).as_deref(), Some(""));
        let markdown = "<!-- hidden -->## Title\n\nSee [the docs](https://x) and ![img](a.png).\n```\ncode\n```\n**bold** _it_ `tick` > quote | pipe";
        assert_eq!(
            summary(markdown).as_deref(),
            Some("Title See the docs and . bold it tick quote pipe")
        );
        // `^` follows `\r` too, and `\s` takes U+FEFF but not U+0085.
        assert_eq!(summary("a\r# b").as_deref(), Some("a b"));
        assert_eq!(summary("a\r\n\r\n# b").as_deref(), Some("a b"));
        assert_eq!(summary("x\u{feff}y\u{85}z").as_deref(), Some("x y\u{85}z"));
        assert_eq!(
            summary("snake_case __init__ _x").as_deref(),
            Some("snake_case init x")
        );
        assert_eq!(summary("a\u{2028}# b"), None);
    }

    #[test]
    fn a_long_body_is_cut_by_utf16_units() {
        let long = "a".repeat(300);
        assert_eq!(summary(&long), Some(format!("{}…", "a".repeat(280))));
        let spaced = format!("{} b{}", "a".repeat(279), "c".repeat(30));
        assert_eq!(summary(&spaced), Some(format!("{}…", "a".repeat(279))));
        // An emoji is two units: one whose second half falls past the cut splits the pair.
        let split = format!("{}😀{}", "a".repeat(279), "b".repeat(30));
        assert_eq!(summary(&split), None);
        let whole = format!("{}😀{}", "a".repeat(278), "b".repeat(30));
        assert_eq!(summary(&whole), Some(format!("{}😀…", "a".repeat(278))));
    }

    #[test]
    fn an_item_is_built_as_load_work_item_builds_it() {
        let pr = json!({
            "number": 7, "html_url": "u", "title": "T", "state": "closed", "merged": true,
            "draft": false, "body": null, "user": { "login": "octo", "avatar_url": "a" },
            "base": { "ref": "main" }, "head": { "ref": "f" },
            "labels": [{ "name": "bug", "color": "f00" }, { "name": null }],
            "assignees": [null, { "login": "b" }], "updated_at": "2026-01-01T00:00:00Z",
        });
        let Value::Object(pr) = pr else {
            unreachable!()
        };
        assert_eq!(
            work_item("pr", "o/r", &pr),
            Some(json!({
                "kind": "pr", "repo": "o/r", "number": 7, "url": "u", "title": "T",
                "state": "merged", "draft": false, "stateReason": null, "summary": "",
                "author": { "login": "octo", "avatarUrl": "a" },
                "baseRefName": "main", "headRefName": "f",
                "labels": [{ "name": "bug", "color": "f00" }, { "name": "", "color": "" }],
                "assignees": [{ "login": "b", "avatarUrl": null }],
                "updatedAt": "2026-01-01T00:00:00Z",
            }))
        );
        let issue = json!({
            "number": 8, "html_url": "u", "title": "I", "state": "open", "body": "B",
            "user": null, "labels": ["plain"], "state_reason": "reopened",
            "updated_at": "d",
        });
        let Value::Object(issue) = issue else {
            unreachable!()
        };
        let item = work_item("issue", "o/r", &issue).unwrap_or_default();
        assert_eq!(item["state"], "open");
        assert_eq!(item["stateReason"], "reopened");
        assert_eq!(item["labels"], json!([{ "name": "plain", "color": "" }]));
        assert_eq!(item["author"], Value::Null);
        let Value::Object(bad) = json!({ "number": 1, "html_url": "u", "title": "T",
            "state": "open", "updated_at": "d", "labels": [5] })
        else {
            unreachable!()
        };
        assert_eq!(work_item("issue", "o/r", &bad), None);
    }

    #[test]
    fn what_github_request_error_reclassifies_goes_to_the_original() {
        assert!(reclassified("Pull request #1 not found in rate limit/x."));
        assert!(reclassified("Issue #1 not found in i/o timeout."));
        assert!(reclassified(
            "#1 in a/GetAddrInfo is a pull request, not an issue."
        ));
        assert!(reclassified(r#"{"message":"Bad credentials"}"#));
        assert!(!reclassified(
            "Pull request #1 not found in Acme-Fix/Widget."
        ));
        assert!(!reclassified("http 4010"));
        // JavaScript's `/i` without `u` folds ASCII only: a long s is not an s.
        assert!(!reclassified("no ſuch host"));
    }

    #[test]
    fn the_token_is_sent_as_create_token_auth_sends_it() {
        assert_eq!(bare_token("token  abc"), "abc");
        assert_eq!(bare_token("Bearer abc"), "abc");
        assert_eq!(bare_token("tokenabc"), "tokenabc");
        assert_eq!(authorization("gho_x"), "token gho_x");
        assert_eq!(authorization("a.b.c"), "bearer a.b.c");
    }

    #[test]
    fn the_cache_keeps_the_first_order_and_its_limit() {
        for i in 0..=CACHE_LIMIT {
            keep(format!("test-limit-{i}"), json!(i), Instant::now());
        }
        keep("test-limit-1".into(), json!("again"), Instant::now());
        assert_eq!(cached("test-limit-0"), None);
        assert_eq!(cached("test-limit-1"), Some(json!("again")));
        assert_eq!(credential_key("t").len(), 16);
    }
}
