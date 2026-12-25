//! `workspaceCreation.searchGitHubIssues`
//! (trpc/router/workspace-creation/procedures/search-github-issues.ts, wave 5-4b, third part):
//! the issues of one or more projects' GitHub repositories, for the tasks view and the
//! composer's `#` mentions, read with the user's `gh` as the original's gh path reads them.
//!
//! Rust answers when every `gh` call succeeds and its output reads cleanly: a text search, a
//! number (`#12`, `12` or an issue URL of the repository) and a URL of another repository.
//! Everything else goes to the original, which asks `gh` again and falls back to Octokit: input
//! its zod refuses (and a fractional limit), a project Rust cannot read, no project resolving,
//! `gh` failing or past its output limit, output its schemas refuse, numbers past what
//! JavaScript writes as Rust does, and text JavaScript would lower-case or order its own way.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value, json};

use super::issues::{Gh, gh_in};
use super::{Answer, Ctx};
use crate::git_env::Env;
use crate::trpc::{Call, Output};

/// `Number.MAX_SAFE_INTEGER`.
pub(super) const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
/// `execGh`'s default output limit.
const GH_MAX_OUTPUT: usize = 10 * 1024 * 1024;
/// `GITHUB_SEARCH_QUERY_MAX_LENGTH`, in UTF-16 code units as JavaScript counts.
const QUERY_MAX: usize = 256;
const ISSUE_VIEW_FIELDS: &str = "number,title,url,state,author,updatedAt";

/// `GITHUB_URL_RE` (normalize-github-query.ts) with JavaScript's ASCII `\w`, `\d` and `.`.
static GITHUB_URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?i:https?://(?:www\.)?github\.com/)([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+)/((?i:pull|issues))/([0-9]+)(?:[/?#][^\n\r\u{2028}\u{2029}]*)?$",
    )
    .unwrap()
});

pub(super) struct Search {
    pub project_ids: Vec<String>,
    pub batch: bool,
    pub query: String,
    pub limit: i64,
    pub include_closed: bool,
    pub page: i64,
}

pub(super) struct Target {
    pub project_id: String,
    pub owner: String,
    pub name: String,
    /// The repository's top folder, where `execGh` runs `gh`.
    pub path: String,
}

#[derive(Debug, PartialEq)]
pub(super) enum Normalized {
    Text(String),
    Mismatch,
    Direct(String),
}

/// A row of a search page, and its update time as `mergeByUpdatedAtDesc` orders it.
pub(super) struct Issue {
    pub value: Value,
    pub updated: String,
}

pub(super) fn whole(value: &Value) -> Option<i64> {
    let n = value.as_f64()?;
    (n.fract() == 0.0 && n.abs() <= MAX_SAFE).then_some(n as i64)
}

/// `githubSearchInputSchema` with its defaults. A fractional limit and pages past 10⁹ go to the
/// original: JavaScript writes and multiplies those its own way.
pub(super) fn search(input: &Map<String, Value>) -> Option<Search> {
    let project_id = input.get("projectId")?.as_str()?.to_owned();
    let (project_ids, batch) = match input.get("projectIds") {
        None => (vec![project_id], false),
        Some(Value::Array(ids)) if (1..=50).contains(&ids.len()) => (
            ids.iter()
                .map(|id| id.as_str().map(str::to_owned))
                .collect::<Option<_>>()?,
            true,
        ),
        Some(_) => return None,
    };
    let query = match input.get("query") {
        None => "",
        Some(Value::String(query)) => query,
        Some(_) => return None,
    };
    let limit = match input.get("limit") {
        None => 30,
        Some(limit) => whole(limit).filter(|n| (1..=100).contains(n))?,
    };
    let include_closed = match input.get("includeClosed") {
        None => false,
        Some(Value::Bool(closed)) => *closed,
        Some(_) => return None,
    };
    let page = match input.get("page") {
        None => 1,
        Some(page) => whole(page).filter(|n| (1..=1_000_000_000).contains(n))?,
    };
    Some(Search {
        project_ids,
        batch,
        query: crate::js::trim(query).to_owned(),
        limit,
        include_closed,
        page,
    })
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|c| c.is_ascii_digit())
}

/// `normalizeGitHubQuery(raw, repo, pull ? "pull" : "issue")`; `None` where JavaScript could
/// lower-case the repository's name its own way.
pub(super) fn normalize(raw: &str, owner: &str, name: &str, pull: bool) -> Option<Normalized> {
    if raw.is_empty() {
        return Some(Normalized::Text(String::new()));
    }
    if let Some(caps) = GITHUB_URL.captures(raw)
        // JavaScript's `i` flag folds ASCII letters only: `ſ` does not match its `s`.
        && raw[..caps.get(4)?.end()].is_ascii()
    {
        if caps[3].eq_ignore_ascii_case("pull") != pull {
            return Some(Normalized::Text(raw.to_owned()));
        }
        if !owner.is_ascii() || !name.is_ascii() {
            return None;
        }
        let same = caps[1].eq_ignore_ascii_case(owner) && caps[2].eq_ignore_ascii_case(name);
        return Some(if same {
            Normalized::Direct(caps[4].to_owned())
        } else {
            Normalized::Mismatch
        });
    }
    if let Some(number) = raw.strip_prefix('#')
        && digits(number)
    {
        return Some(Normalized::Direct(number.to_owned()));
    }
    if digits(raw) {
        return Some(Normalized::Direct(raw.to_owned()));
    }
    Some(Normalized::Text(raw.to_owned()))
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `chunkProjectRepos`: repositories in groups whose search query stays within 256 characters.
pub(super) fn chunks<'a>(targets: &'a [Target], qualifiers: &str) -> Vec<Vec<&'a Target>> {
    let suffix = if qualifiers.is_empty() {
        0
    } else {
        utf16_len(qualifiers) + 1
    };
    let mut chunks = Vec::new();
    let mut current: Vec<&Target> = Vec::new();
    let mut length = 0;
    for target in targets {
        let qualifier = utf16_len(&format!("repo:{}/{}", target.owner, target.name));
        let added = if current.is_empty() {
            qualifier
        } else {
            qualifier + 1
        };
        if !current.is_empty() && length + added + suffix > QUERY_MAX {
            chunks.push(std::mem::take(&mut current));
            length = qualifier;
        } else {
            length += added;
        }
        current.push(target);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

/// JavaScript's truthiness of a JSON value, as `!item.pull_request` reads it.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `REPOSITORY_URL_RE` (`/\/repos\/([^/]+)\/([^/]+)\/?$/`): the owner and name a URL ends with.
fn repository_of(url: &str) -> Option<(&str, &str)> {
    let url = url.strip_suffix('/').unwrap_or(url);
    let (rest, name) = url.rsplit_once('/')?;
    let (rest, owner) = rest.rsplit_once('/')?;
    (!owner.is_empty() && !name.is_empty() && rest.ends_with("/repos")).then_some((owner, name))
}

/// `projectIdForSearchItem`; `Some(None)` drops the item, `None` where JavaScript could
/// lower-case the names its own way.
pub(super) fn project_of<'a>(chunk: &[&'a Target], url: Option<&str>) -> Option<Option<&'a str>> {
    if let [only] = chunk {
        return Some(Some(&only.project_id));
    }
    let Some((owner, name)) = url.and_then(repository_of) else {
        return Some(None);
    };
    let ascii = |s: &str| s.is_ascii();
    if !ascii(owner) || !ascii(name) || chunk.iter().any(|t| !ascii(&t.owner) || !ascii(&t.name)) {
        return None;
    }
    let found = chunk
        .iter()
        .find(|t| t.owner.eq_ignore_ascii_case(owner) && t.name.eq_ignore_ascii_case(name));
    Some(found.map(|t| t.project_id.as_str()))
}

fn issue(
    project_id: &str,
    number: i64,
    title: &str,
    url: &str,
    state: &str,
    author: Value,
    updated: Option<&str>,
) -> Option<Issue> {
    if !state.is_ascii() || !updated.unwrap_or("").is_ascii() {
        return None;
    }
    Some(Issue {
        value: json!({
            "projectId": project_id,
            "issueNumber": number,
            "title": title,
            "url": url,
            "state": state.to_ascii_lowercase(),
            "authorLogin": author,
            "updatedAt": updated,
        }),
        updated: updated.unwrap_or("").to_owned(),
    })
}

pub(super) fn read(stdout: &[u8]) -> Option<Map<String, Value>> {
    serde_json::from_str(crate::js::trim(std::str::from_utf8(stdout).ok()?)).ok()
}

/// `{ login }` that may be absent or null: its login, or null.
pub(super) fn login(value: Option<&Value>) -> Option<Value> {
    match value {
        None | Some(Value::Null) => Some(Value::Null),
        Some(Value::Object(user)) => Some(json!(user.get("login")?.as_str()?)),
        Some(_) => None,
    }
}

/// `searchIssuesResponseSchema` and `ghApiSearchIssues`'s items: the issues, and the total.
fn search_items(chunk: &[&Target], stdout: &[u8]) -> Option<(Vec<Issue>, i64)> {
    let raw = read(stdout)?;
    let total = whole(raw.get("total_count")?)?;
    let mut issues = Vec::new();
    let mut keep = Vec::new();
    for item in raw.get("items")?.as_array()? {
        let item = item.as_object()?;
        let text = |key: &str| item.get(key).and_then(Value::as_str);
        let optional = |key: &str| match item.get(key) {
            None => Some(None),
            Some(Value::String(s)) => Some(Some(s.as_str())),
            Some(_) => None,
        };
        let number = whole(item.get("number")?)?;
        let (title, url, state) = (text("title")?, text("html_url")?, text("state")?);
        let author = login(item.get("user"))?;
        let (updated, repository) = (optional("updated_at")?, optional("repository_url")?);
        let pull = item.get("pull_request").is_some_and(truthy);
        keep.push((number, title, url, state, author, updated, repository, pull));
    }
    for (number, title, url, state, author, updated, repository, pull) in keep {
        if pull {
            continue;
        }
        if let Some(project_id) = project_of(chunk, repository)? {
            issues.push(issue(
                project_id, number, title, url, state, author, updated,
            )?);
        }
    }
    Some((issues, total))
}

/// `ghIssueViewSchema` and `ghDirectLookup`: the issue, `Some(None)` for a pull request.
fn viewed(project_id: &str, stdout: &[u8]) -> Option<Option<Issue>> {
    let raw = read(stdout)?;
    let text = |key: &str| raw.get(key).and_then(Value::as_str);
    let number = whole(raw.get("number")?)?;
    let (title, url, state) = (text("title")?, text("url")?, text("state")?);
    let author = login(raw.get("author"))?;
    let updated = match raw.get("updatedAt") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.as_str()),
        Some(_) => return None,
    };
    if url.contains("/pull/") {
        return Some(None);
    }
    issue(project_id, number, title, url, state, author, updated).map(Some)
}

/// `mergeByUpdatedAtDesc`: latest first, ties and missing times in their order.
pub(super) fn by_update(mut issues: Vec<Issue>) -> Vec<Value> {
    issues.sort_by(|a, b| b.updated.cmp(&a.updated));
    issues.into_iter().map(|i| i.value).collect()
}

/// `gh` in `cwd`, as `execGh` runs it: its output when it succeeds within its limits.
pub(super) async fn run(args: &[&str], env: &Env, cwd: &str) -> Option<Vec<u8>> {
    let Gh::Exited(out) = gh_in(args, env, Some(cwd)).await else {
        return None;
    };
    (out.status.success() && out.stdout.len() <= GH_MAX_OUTPUT && out.stderr.len() <= GH_MAX_OUTPUT)
        .then_some(out.stdout)
}

/// Why `resolveGithubRepo` throws, as the original words it.
pub(super) enum Unresolved {
    /// `projectNotSetupError`.
    NotSetup(String),
    /// `readGitToplevel` failed, in the project's folder.
    Inspect { folder: String, project_id: String },
    /// No GitHub remote in the repository's top folder.
    NoRemote { root: String, project_id: String },
}

impl Unresolved {
    pub(super) fn answer(&self, path: &str) -> Answer {
        let (code, message) = match self {
            Self::NotSetup(_) => (
                "PRECONDITION_FAILED",
                "Project is not set up on this host".into(),
            ),
            Self::Inspect { folder, .. } => (
                "BAD_REQUEST",
                format!("Failed to inspect git repository at {folder}"),
            ),
            Self::NoRemote { root, .. } => (
                "BAD_REQUEST",
                format!("Repository at {root} has no GitHub remote."),
            ),
        };
        let (mut shape, mut meta) = crate::trpc::procedure_error(code, &message, path);
        // The errorFormatter copies these causes into the shape.
        let (field, cause) = match self {
            Self::NotSetup(project_id) => (
                "projectNotSetup",
                json!({ "kind": "PROJECT_NOT_SETUP", "projectId": project_id }),
            ),
            Self::Inspect { project_id, .. } => (
                "githubRepoUnavailable",
                json!({ "kind": "NOT_A_GIT_REPOSITORY", "projectId": project_id }),
            ),
            Self::NoRemote { project_id, .. } => (
                "githubRepoUnavailable",
                json!({ "kind": "NO_GITHUB_REMOTE", "projectId": project_id }),
            ),
        };
        shape["data"][field] = cause;
        meta.remove(&format!("data.{field}"));
        Answer::Error(shape, meta)
    }
}

/// `resolveGithubRepo`: `Err` where it throws, `None` where Rust cannot tell.
async fn resolve(ctx: &Ctx, project_id: &str) -> Option<Result<Target, Unresolved>> {
    let Some((path, remote)) =
        super::pull_requests::live_project(ctx, project_id.to_owned()).await?
    else {
        return Some(Err(Unresolved::NotSetup(project_id.to_owned())));
    };
    if path.is_empty() {
        return Some(Err(Unresolved::NotSetup(project_id.to_owned())));
    }
    match super::pull_requests::github_repo_and_root(&path, remote.as_deref()).await {
        Ok(Some((repo, root))) => Some(Ok(Target {
            project_id: project_id.to_owned(),
            owner: repo.owner,
            name: repo.name,
            path: root,
        })),
        // Not a repository, or one without a GitHub remote: which of the two, asked again.
        Ok(None) => {
            // Only a refusal Rust words needs to know which: the original words it otherwise.
            if !ctx.next_host_rest_2 {
                return Some(Err(Unresolved::Inspect {
                    folder: path,
                    project_id: project_id.to_owned(),
                }));
            }
            // simple-git refuses a folder that is not there before it runs git.
            let top = if std::path::Path::new(&path).is_dir() {
                super::project_create::run(&path, &["rev-parse", "--show-toplevel"]).await
            } else {
                Err(String::new())
            };
            match top {
                Err(_) => Some(Err(Unresolved::Inspect {
                    folder: path,
                    project_id: project_id.to_owned(),
                })),
                Ok(root) => {
                    let root = root.strip_suffix('\n').unwrap_or(&root);
                    (!root.is_empty()).then(|| {
                        Err(Unresolved::NoRemote {
                            root: root.to_owned(),
                            project_id: project_id.to_owned(),
                        })
                    })
                }
            }
        }
        Err(()) => None,
    }
}

/// `resolveProjectRepos`: the projects' repositories, or why the original throws (one project
/// alone that does not resolve, or no project resolving: the first in order); `None` where Rust
/// cannot tell.
pub(super) async fn resolved_targets(
    ctx: &Ctx,
    search: &Search,
) -> Option<Result<Vec<Target>, Unresolved>> {
    let mut targets = Vec::new();
    let mut first_failure = None;
    for project_id in &search.project_ids {
        match resolve(ctx, project_id).await? {
            Ok(target) => targets.push(target),
            // A batch leaves out a project that does not resolve; one project alone throws.
            Err(failure) if search.batch => {
                first_failure.get_or_insert(failure);
            }
            Err(failure) => return Some(Err(failure)),
        }
    }
    match first_failure {
        Some(failure) if targets.is_empty() => Some(Err(failure)),
        _ => Some(Ok(targets)),
    }
}

/// [`resolved_targets`] with every refusal the original's to word.
pub(super) async fn targets(ctx: &Ctx, search: &Search) -> Option<Vec<Target>> {
    resolved_targets(ctx, search)
        .await?
        .ok()
        .filter(|targets| !targets.is_empty())
}

async fn answer(ctx: Ctx, call: Call) -> Option<Value> {
    let search = search(&super::input::object(&call)?)?;
    let targets = targets(&ctx, &search).await?;
    let page = search.page;
    let normalized: Vec<Normalized> = targets
        .iter()
        .map(|t| normalize(&search.query, &t.owner, &t.name, false))
        .collect::<Option<_>>()?;
    let direct: Vec<&Target> = targets
        .iter()
        .zip(&normalized)
        .filter(|(_, n)| matches!(n, Normalized::Direct(_)))
        .map(|(t, _)| t)
        .collect();
    if direct.is_empty() && normalized.contains(&Normalized::Mismatch) {
        let repos: Vec<String> = targets
            .iter()
            .map(|t| format!("{}/{}", t.owner, t.name))
            .collect();
        return Some(json!({
            "issues": [],
            "totalCount": 0,
            "hasNextPage": false,
            "page": page,
            "repoMismatch": repos.join(", "),
        }));
    }
    let env = crate::git_env::tool_env().await;
    if let Some(Normalized::Direct(number)) = normalized
        .iter()
        .find(|n| matches!(n, Normalized::Direct(_)))
    {
        // `Number.parseInt` loses digits past 15; `String()` of it is not the input then.
        if number.len() > 15 {
            return None;
        }
        let number = number.parse::<u64>().ok()?.to_string();
        let mut found = Vec::new();
        for target in direct {
            let repo = format!("{}/{}", target.owner, target.name);
            let args = [
                "issue",
                "view",
                &number,
                "--repo",
                &repo,
                "--json",
                ISSUE_VIEW_FIELDS,
            ];
            let out = run(&args, &env, &target.path).await?;
            found.extend(viewed(&target.project_id, &out)?);
        }
        let total = found.len();
        return Some(json!({
            "issues": by_update(found),
            "totalCount": total,
            "hasNextPage": false,
            "page": page,
        }));
    }
    let effective = match &normalized[0] {
        Normalized::Text(query) | Normalized::Direct(query) => query.as_str(),
        Normalized::Mismatch => "",
    };
    let open = if search.include_closed { "" } else { "is:open" };
    let qualifiers = ["is:issue", open, effective]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let (mut issues, mut total, mut next) = (Vec::new(), 0_i64, false);
    for chunk in chunks(&targets, &qualifiers) {
        let mut q: Vec<String> = chunk
            .iter()
            .map(|t| format!("repo:{}/{}", t.owner, t.name))
            .collect();
        if !qualifiers.is_empty() {
            q.push(qualifiers.clone());
        }
        let (q, per_page, page_arg) = (
            format!("q={}", q.join(" ")),
            format!("per_page={}", search.limit),
            format!("page={page}"),
        );
        let args = [
            "api",
            "-X",
            "GET",
            "search/issues",
            "-f",
            &q,
            "-F",
            &per_page,
            "-F",
            &page_arg,
            "-f",
            "sort=updated",
            "-f",
            "order=desc",
        ];
        let out = run(&args, &env, &chunk[0].path).await?;
        let (items, count) = search_items(&chunk, &out)?;
        issues.extend(items);
        total += count;
        next |= (page as f64) * (search.limit as f64) < count as f64;
    }
    if total.unsigned_abs() > MAX_SAFE as u64 {
        return None;
    }
    Some(json!({
        "issues": by_update(issues),
        "totalCount": total,
        "hasNextPage": next,
        "page": page,
    }))
}

pub async fn search_github_issues(ctx: Ctx, call: Call) -> Answer {
    match answer(ctx, call).await {
        Some(value) => Answer::Value(Output::json(value)),
        None => Answer::Original,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(id: &str, owner: &str, name: &str) -> Target {
        Target {
            project_id: id.into(),
            owner: owner.into(),
            name: name.into(),
            path: "/x".into(),
        }
    }

    #[test]
    fn queries_are_read_as_normalize_github_query_reads_them() {
        use Normalized::*;
        let n = |raw: &str| normalize(raw, "Acme", "Widget", false);
        assert_eq!(n(""), Some(Text("".into())));
        assert_eq!(n("#12"), Some(Direct("12".into())));
        assert_eq!(n("007"), Some(Direct("007".into())));
        assert_eq!(n("#"), Some(Text("#".into())));
        assert_eq!(n("12a"), Some(Text("12a".into())));
        assert_eq!(
            n("HTTPS://WWW.GitHub.com/acme/widget/Issues/5?x#y"),
            Some(Direct("5".into()))
        );
        assert_eq!(n("https://github.com/acme/other/issues/5"), Some(Mismatch));
        let pull = "https://github.com/acme/widget/pull/5";
        assert_eq!(n(pull), Some(Text(pull.into())));
        // JavaScript's `.` stops at a line break and its `i` flag does not fold `ſ` to `s`.
        let broken = "https://github.com/acme/widget/issues/5/\nx";
        assert_eq!(n(broken), Some(Text(broken.into())));
        let long_s = "httpſ://github.com/acme/widget/issues/5";
        assert_eq!(n(long_s), Some(Text(long_s.into())));
        assert_eq!(
            normalize("https://github.com/a/b/issues/1", "ä", "b", false),
            None
        );
        assert_eq!(
            normalize(
                "https://github.com/acme/widget/pull/5",
                "Acme",
                "Widget",
                true
            ),
            Some(Direct("5".into()))
        );
        let issue = "https://github.com/acme/widget/issues/5";
        assert_eq!(
            normalize(issue, "Acme", "Widget", true),
            Some(Text(issue.into()))
        );
    }

    #[test]
    fn chunks_keep_each_query_within_256_characters() {
        let long = "x".repeat(100);
        let targets: Vec<Target> = (0..3).map(|i| target(&i.to_string(), &long, "r")).collect();
        let sizes: Vec<usize> = chunks(&targets, "is:issue is:open")
            .iter()
            .map(Vec::len)
            .collect();
        assert_eq!(sizes, vec![2, 1]);
        assert_eq!(chunks(&targets[..1], &"q".repeat(300)).len(), 1);
    }

    #[test]
    fn search_items_drop_pull_requests_and_other_repositories() {
        let (a, b) = (target("pa", "Acme", "One"), target("pb", "acme", "two"));
        let out = br#"{"total_count":5,"items":[
            {"number":1,"title":"t1","html_url":"u1","state":"OPEN","user":{"login":"ann"},"updated_at":"2026-01-01T00:00:00Z","repository_url":"https://api.github.com/repos/acme/one"},
            {"number":2,"title":"t2","html_url":"u2","state":"open","pull_request":{},"repository_url":"https://api.github.com/repos/acme/one"},
            {"number":3,"title":"t3","html_url":"u3","state":"closed","user":null,"pull_request":null,"repository_url":"https://api.github.com/repos/ACME/TWO/"},
            {"number":4,"title":"t4","html_url":"u4","state":"open","repository_url":"https://api.github.com/repos/acme/three"}]}"#;
        let (issues, total) = search_items(&[&a, &b], out).unwrap();
        assert_eq!(total, 5);
        assert_eq!(
            by_update(issues),
            vec![
                json!({"projectId":"pa","issueNumber":1,"title":"t1","url":"u1","state":"open","authorLogin":"ann","updatedAt":"2026-01-01T00:00:00Z"}),
                json!({"projectId":"pb","issueNumber":3,"title":"t3","url":"u3","state":"closed","authorLogin":null,"updatedAt":null}),
            ]
        );
    }

    #[test]
    fn what_the_schemas_refuse_goes_to_the_original() {
        let a = target("pa", "a", "b");
        for out in [
            r#"{"items":[]}"#,
            r#"{"total_count":1,"items":[{"number":1,"title":"t","html_url":"u","state":"open","updated_at":null}]}"#,
            r#"{"total_count":1,"items":[{"number":1,"title":"t","html_url":"u","state":"open","pull_request":{},"user":"x"}]}"#,
            r#"{"total_count":1.5,"items":[]}"#,
            "not json",
            "",
        ] {
            assert!(search_items(&[&a], out.as_bytes()).is_none(), "{out}");
        }
        assert!(
            viewed(
                "p",
                br#"{"number":1,"title":"t","url":"u","state":"OPEN","author":{}}"#
            )
            .is_none()
        );
    }

    #[test]
    fn a_viewed_pull_request_is_no_issue() {
        let pull =
            br#"{"number":1,"title":"t","url":"https://github.com/a/b/pull/1","state":"OPEN"}"#;
        assert!(matches!(viewed("p", pull), Some(None)));
        let issue = viewed(
            "p",
            br#"{"number":1,"title":"t","url":"u","state":"OPEN","author":null}"#,
        );
        assert_eq!(
            issue.unwrap().unwrap().value,
            json!({"projectId":"p","issueNumber":1,"title":"t","url":"u","state":"open","authorLogin":null,"updatedAt":null})
        );
    }

    #[test]
    fn repository_urls_are_read_as_the_pattern_reads_them() {
        assert_eq!(
            repository_of("https://api.github.com/repos/a/b"),
            Some(("a", "b"))
        );
        assert_eq!(
            repository_of("https://api.github.com/repos/a/b/"),
            Some(("a", "b"))
        );
        assert_eq!(repository_of("/repos/repos/a/"), Some(("repos", "a")));
        assert_eq!(repository_of("https://api.github.com/repos/a/b//"), None);
        assert_eq!(repository_of("https://api.github.com/x/a/b"), None);
    }
}
