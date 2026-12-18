//! The GitHub lookups of the pull request runtime and how their answers are read
//! (runtime/pull-requests/utils/github-query and pull-request-mappers), each through `gh` and
//! through the API.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value, json};

use super::conditional_gh::ConditionalGh;
use super::gate::Failure;
use super::transport::{Api, GitHub};
use crate::procedures::pull_request_rows::{iso_millis, normalized_checks, run_status};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeState {
    Open,
    Closed,
    Merged,
}

/// `GitHubPullRequestNode`.
#[derive(Clone, Debug, PartialEq)]
pub struct PullRequestNode {
    pub number: i64,
    pub title: String,
    pub url: String,
    pub state: NodeState,
    pub is_draft: bool,
    pub head_ref_name: String,
    pub head_ref_oid: String,
    pub is_cross_repository: bool,
    pub head_owner: Option<String>,
    pub head_repo: Option<String>,
    pub updated_at: String,
    /// GitHub's `merged_at` in epoch ms; `None` when absent or unreadable.
    pub merged_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadRef {
    pub owner: String,
    pub repo: String,
    pub branch: String,
}

/// `GitHubPullRequestReviewDecision`: `APPROVED`, `CHANGES_REQUESTED`, `REVIEW_REQUIRED`.
pub type ReviewDecision = Option<&'static str>;

/// A check run or a commit status, as `parseCheckContexts` keeps it: name, check, recency.
pub type Check = (String, Value, f64);

// INFALLIBLE: a constant pattern. `[0-9]`, not `\d`: Rust's `\d` takes every Unicode digit.
static MERGED_AT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]+)?Z$")
        .expect("valid pattern")
});

/// `parseMergedAt`: GitHub's merge time, only when it is a real UTC calendar time.
pub fn parse_merged_at(merged_at: Option<&str>) -> Option<i64> {
    let text = merged_at.filter(|t| MERGED_AT.is_match(t))?;
    // `Date.parse` reads at most milliseconds; the rest of a longer fraction is dropped.
    let (seconds, fraction) = text[..text.len() - 1].split_at(19);
    let millis = fraction
        .get(1..)
        .map_or(String::new(), |f| f.chars().take(3).collect());
    let normalized = if millis.is_empty() {
        format!("{seconds}Z")
    } else {
        format!("{seconds}.{millis}Z")
    };
    iso_millis(&normalized).map(|ms| ms as i64)
}

fn object(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

fn string_at<'a>(map: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    map.get(key).and_then(Value::as_str)
}

/// `normalizePullRequest`: a REST pull request, or `None` where a field it needs is missing.
pub fn normalize(raw: &Value) -> Option<PullRequestNode> {
    let raw = object(raw)?;
    let head = object(raw.get("head")?)?;
    let head_repo = head.get("repo").and_then(object);
    let head_repo_owner = head_repo.and_then(|r| r.get("owner")).and_then(object);
    let head_user = head.get("user").and_then(object);
    let owner_login = head_repo_owner
        .and_then(|o| o.get("login"))
        .filter(|l| !l.is_null())
        .or_else(|| head_user.and_then(|u| u.get("login")))?
        .as_str()?;
    let number = raw.get("number")?.as_i64()?;
    let title = string_at(raw, "title")?;
    let url = string_at(raw, "html_url")?;
    let state = string_at(raw, "state")?;
    let head_ref = string_at(head, "ref")?;
    let head_sha = string_at(head, "sha")?;

    let repo_name = head_repo
        .and_then(|r| string_at(r, "name"))
        .filter(|n| !n.is_empty());
    let base_full_name = raw
        .get("base")
        .and_then(object)
        .and_then(|b| b.get("repo"))
        .and_then(object)
        .and_then(|r| string_at(r, "full_name"))
        .map(str::to_lowercase)
        .filter(|n| !n.is_empty());
    let head_full_name = repo_name.map(|name| format!("{owner_login}/{name}").to_lowercase());
    let merged_at = string_at(raw, "merged_at");
    let state = if merged_at.is_some_and(|m| !m.is_empty()) {
        NodeState::Merged
    } else if state.to_lowercase() == "closed" {
        NodeState::Closed
    } else {
        NodeState::Open
    };
    Some(PullRequestNode {
        number,
        title: title.to_owned(),
        url: url.to_owned(),
        state,
        is_draft: raw.get("draft") == Some(&Value::Bool(true)),
        head_ref_name: head_ref.to_owned(),
        head_ref_oid: head_sha.to_owned(),
        is_cross_repository: matches!((&base_full_name, &head_full_name), (Some(b), Some(h)) if b != h),
        head_owner: Some(owner_login.to_owned()),
        head_repo: repo_name.map(str::to_owned),
        updated_at: string_at(raw, "updated_at")
            .unwrap_or("1970-01-01T00:00:00.000Z")
            .to_owned(),
        merged_at: parse_merged_at(merged_at),
    })
}

/// `upstreamKey` / `headKey`: the branch keeps its case.
pub fn head_key(owner: Option<&str>, repo: Option<&str>, branch: Option<&str>) -> Option<String> {
    let owner = owner.filter(|o| !o.is_empty())?;
    let repo = repo.filter(|r| !r.is_empty())?;
    let branch = branch.filter(|b| !b.is_empty())?;
    Some(format!(
        "{}/{}#{branch}",
        owner.to_lowercase(),
        repo.to_lowercase()
    ))
}

impl PullRequestNode {
    pub fn key(&self) -> Option<String> {
        head_key(
            self.head_owner.as_deref(),
            self.head_repo.as_deref(),
            Some(&self.head_ref_name),
        )
    }
}

/// `normalizePullRequestCandidates`: the open one on this head, else the most recently updated.
fn candidates(raw: &Value, head: &HeadRef) -> Option<PullRequestNode> {
    let wanted = head_key(Some(&head.owner), Some(&head.repo), Some(&head.branch));
    let nodes: Vec<PullRequestNode> = raw
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(normalize)
        .filter(|node| node.key() == wanted)
        .collect();
    nodes
        .iter()
        .find(|n| n.state == NodeState::Open)
        .or(nodes.first())
        .cloned()
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_owned()).collect()
}

fn get(path: String, query: &[(&str, &str)]) -> Api {
    Api::Get {
        path,
        query: query
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    }
}

fn repo_path(owner: &str, name: &str) -> String {
    format!("repos/{owner}/{name}")
}

pub async fn by_head_gh(
    gh: &ConditionalGh,
    owner: &str,
    name: &str,
    head: &HeadRef,
) -> Result<Option<PullRequestNode>, Failure> {
    let head_filter = format!("head={}:{}", head.owner, head.branch);
    let raw = gh
        .exec(strings(&[
            "api",
            "--method",
            "GET",
            &format!("{}/pulls", repo_path(owner, name)),
            "-f",
            "state=all",
            "-f",
            &head_filter,
            "-f",
            "sort=updated",
            "-f",
            "direction=desc",
            "-f",
            "per_page=10",
        ]))
        .await?;
    Ok(candidates(&raw, head))
}

pub async fn by_head_api(
    api: &dyn GitHub,
    owner: &str,
    name: &str,
    head: &HeadRef,
) -> Result<Option<PullRequestNode>, Failure> {
    let head_filter = format!("{}:{}", head.owner, head.branch);
    let raw = api
        .api(get(
            format!("/{}/pulls", repo_path(owner, name)),
            &[
                ("state", "all"),
                ("head", &head_filter),
                ("sort", "updated"),
                ("direction", "desc"),
                ("per_page", "10"),
            ],
        ))
        .await?;
    Ok(candidates(&raw, head))
}

pub async fn by_number_gh(
    gh: &ConditionalGh,
    owner: &str,
    name: &str,
    number: i64,
) -> Result<Option<PullRequestNode>, Failure> {
    let raw = gh
        .exec(strings(&[
            "api",
            "--method",
            "GET",
            &format!("{}/pulls/{number}", repo_path(owner, name)),
        ]))
        .await?;
    Ok(normalize(&raw))
}

pub async fn by_number_api(
    api: &dyn GitHub,
    owner: &str,
    name: &str,
    number: i64,
) -> Result<Option<PullRequestNode>, Failure> {
    let raw = api
        .api(get(
            format!("/{}/pulls/{number}", repo_path(owner, name)),
            &[],
        ))
        .await?;
    Ok(normalize(&raw))
}

/// Exactly what `normalize` reads, so a page of 100 pull requests with their bodies does not
/// pass `gh`'s output limit.
pub(super) const OPEN_PULL_REQUESTS_JQ: &str = "if type == \"array\" then [.[] | select(type == \"object\") | {number, title, html_url, state, merged_at, draft, updated_at, head: {ref: .head.ref, sha: .head.sha, repo: {name: .head.repo.name, owner: {login: .head.repo.owner.login}}, user: {login: .head.user.login}}, base: {repo: {full_name: .base.repo.full_name}}}] else . end";

fn nodes(raw: &Value) -> Vec<PullRequestNode> {
    raw.as_array()
        .into_iter()
        .flatten()
        .filter_map(normalize)
        .collect()
}

pub async fn open_gh(
    gh: &ConditionalGh,
    owner: &str,
    name: &str,
) -> Result<Vec<PullRequestNode>, Failure> {
    let raw = gh
        .exec(strings(&[
            "api",
            "--method",
            "GET",
            &format!("{}/pulls", repo_path(owner, name)),
            "-f",
            "state=open",
            "-f",
            "sort=updated",
            "-f",
            "direction=desc",
            "-f",
            "per_page=100",
            "--jq",
            OPEN_PULL_REQUESTS_JQ,
        ]))
        .await?;
    Ok(nodes(&raw))
}

pub async fn open_api(
    api: &dyn GitHub,
    owner: &str,
    name: &str,
) -> Result<Vec<PullRequestNode>, Failure> {
    let raw = api
        .api(get(
            format!("/{}/pulls", repo_path(owner, name)),
            &[
                ("state", "open"),
                ("sort", "updated"),
                ("direction", "desc"),
                ("per_page", "100"),
            ],
        ))
        .await?;
    Ok(nodes(&raw))
}

const MERGE_QUEUE_ENTRY_QUERY: &str = "query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){pullRequest(number:$number){mergeQueueEntry{id}}}}";

fn has_merge_queue_entry(data: &Value) -> bool {
    data.get("repository")
        .filter(|r| r.is_object())
        .and_then(|r| r.get("pullRequest"))
        .filter(|p| p.is_object())
        .and_then(|p| p.get("mergeQueueEntry"))
        .is_some_and(Value::is_object)
}

pub async fn merge_queue_gh(
    gh: &ConditionalGh,
    owner: &str,
    name: &str,
    number: i64,
) -> Result<bool, Failure> {
    let raw = gh
        .exec(vec![
            "api".into(),
            "graphql".into(),
            "-f".into(),
            format!("query={MERGE_QUEUE_ENTRY_QUERY}"),
            "-f".into(),
            format!("owner={owner}"),
            "-f".into(),
            format!("name={name}"),
            "-F".into(),
            format!("number={number}"),
        ])
        .await?;
    // `gh api graphql` answers `{ data: … }`; Octokit unwraps it.
    let data = raw.get("data").filter(|d| d.is_object()).unwrap_or(&raw);
    Ok(has_merge_queue_entry(data))
}

pub fn merge_queue_call(owner: &str, name: &str, number: i64) -> Api {
    Api::GraphQl {
        query: MERGE_QUEUE_ENTRY_QUERY.into(),
        variables: json!({ "owner": owner, "name": name, "number": number }).to_string(),
    }
}

pub async fn merge_queue_api(
    api: &dyn GitHub,
    owner: &str,
    name: &str,
    number: i64,
) -> Result<bool, Failure> {
    let data = api.api(merge_queue_call(owner, name, number)).await?;
    Ok(has_merge_queue_entry(&data))
}

/// `mapReviewDecision`: each reviewer's latest approval or change request.
fn review_decision(raw: &Value, state: NodeState) -> ReviewDecision {
    let mut latest: Vec<(&str, &str, f64)> = Vec::new();
    for review in raw.as_array().into_iter().flatten().filter_map(object) {
        let login = review
            .get("user")
            .and_then(object)
            .and_then(|u| string_at(u, "login"))
            .filter(|l| !l.is_empty());
        let review_state = string_at(review, "state").filter(|s| !s.is_empty());
        let (Some(login), Some(review_state)) = (login, review_state) else {
            continue;
        };
        if review_state == "COMMENTED" || review_state == "PENDING" {
            continue;
        }
        let submitted = string_at(review, "submitted_at")
            .and_then(iso_millis)
            .unwrap_or(f64::NAN);
        match latest.iter_mut().find(|(l, ..)| *l == login) {
            // NaN compares false either way, as in JavaScript.
            Some(entry) if submitted > entry.2 => *entry = (login, review_state, submitted),
            Some(_) => {}
            None => latest.push((login, review_state, submitted)),
        }
    }
    if latest.iter().any(|(_, s, _)| *s == "CHANGES_REQUESTED") {
        return Some("CHANGES_REQUESTED");
    }
    if latest.iter().any(|(_, s, _)| *s == "APPROVED") {
        return Some("APPROVED");
    }
    (state == NodeState::Open).then_some("REVIEW_REQUIRED")
}

pub async fn review_gh(
    gh: &ConditionalGh,
    owner: &str,
    name: &str,
    number: i64,
    state: NodeState,
) -> Result<ReviewDecision, Failure> {
    let raw = gh
        .exec(strings(&[
            "api",
            "--method",
            "GET",
            &format!("{}/pulls/{number}/reviews", repo_path(owner, name)),
            "-f",
            "per_page=100",
        ]))
        .await?;
    Ok(review_decision(&raw, state))
}

pub async fn review_api(
    api: &dyn GitHub,
    owner: &str,
    name: &str,
    number: i64,
    state: NodeState,
) -> Result<ReviewDecision, Failure> {
    let raw = api
        .api(get(
            format!("/{}/pulls/{number}/reviews", repo_path(owner, name)),
            &[("per_page", "100")],
        ))
        .await?;
    Ok(review_decision(&raw, state))
}

/// Recency as `parseCheckContexts` reads it: 0 without a time.
fn recency(time: Option<&str>) -> f64 {
    match time {
        None | Some("") => 0.0,
        // shortcut: only GitHub's own ISO form is read; another form counts as no time.
        Some(time) => iso_millis(time).unwrap_or(0.0),
    }
}

fn upper(map: &Map<String, Value>, key: &str) -> Option<String> {
    string_at(map, key).map(str::to_uppercase)
}

/// `toCheckRunNode` then `parseCheckContexts`.
fn check_run(raw: &Map<String, Value>) -> Option<Check> {
    let name = string_at(raw, "name").filter(|n| !n.is_empty())?;
    let conclusion = upper(raw, "conclusion");
    let status = upper(raw, "status").unwrap_or_else(|| "UNKNOWN".into());
    let url = string_at(raw, "details_url").or_else(|| string_at(raw, "html_url"));
    let time = string_at(raw, "completed_at").or_else(|| string_at(raw, "started_at"));
    let status = run_status(&status, conclusion.as_deref());
    Some((
        name.to_owned(),
        json!({ "name": name, "status": status, "url": url }),
        recency(time),
    ))
}

/// `toStatusContextNode` then `parseCheckContexts`.
fn commit_status(raw: &Map<String, Value>) -> Option<Check> {
    let context = string_at(raw, "context").filter(|c| !c.is_empty())?;
    let state = upper(raw, "state").filter(|s| !s.is_empty())?;
    let status = match state.as_str() {
        "SUCCESS" => "success",
        "FAILURE" | "ERROR" => "failure",
        _ => "pending",
    };
    Some((
        context.to_owned(),
        json!({ "name": context, "status": status, "url": string_at(raw, "target_url") }),
        recency(string_at(raw, "created_at")),
    ))
}

fn checks_of(check_runs: &Value, statuses: &Value) -> Vec<Check> {
    let runs = check_runs
        .get("check_runs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(object)
        .filter_map(check_run);
    let statuses = statuses
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(object)
        .filter_map(commit_status);
    runs.chain(statuses).collect()
}

pub async fn checks_gh(
    gh: &ConditionalGh,
    owner: &str,
    name: &str,
    sha: &str,
) -> Result<Vec<Check>, Failure> {
    let path = repo_path(owner, name);
    let (runs, statuses) = futures_util::try_join!(
        gh.exec(strings(&[
            "api",
            "--method",
            "GET",
            &format!("{path}/commits/{sha}/check-runs"),
            "-f",
            "per_page=100",
        ])),
        gh.exec(strings(&[
            "api",
            "--method",
            "GET",
            &format!("{path}/commits/{sha}/statuses"),
            "-f",
            "per_page=100",
        ])),
    )?;
    Ok(checks_of(&runs, &statuses))
}

pub async fn checks_api(
    api: &dyn GitHub,
    owner: &str,
    name: &str,
    sha: &str,
) -> Result<Vec<Check>, Failure> {
    let path = repo_path(owner, name);
    let (runs, statuses) = futures_util::try_join!(
        api.api(get(
            format!("/{path}/commits/{sha}/check-runs"),
            &[("per_page", "100")]
        )),
        api.api(get(
            format!("/{path}/commits/{sha}/statuses"),
            &[("per_page", "100")]
        )),
    )?;
    Ok(checks_of(&runs, &statuses))
}

/// `parseCheckContexts` then `computeChecksStatus`.
pub fn checks_and_status(found: Vec<Check>) -> (Vec<Value>, &'static str) {
    normalized_checks(found)
}

/// `computeChecksStatus` of checks already stored.
pub fn status_of(checks: &[Value]) -> &'static str {
    let statuses: Vec<&str> = checks
        .iter()
        .filter_map(|c| c.get("status").and_then(Value::as_str))
        .collect();
    if checks.is_empty() {
        "none"
    } else if statuses
        .iter()
        .any(|s| *s == "failure" || *s == "cancelled")
    {
        "failure"
    } else if statuses.contains(&"pending") {
        "pending"
    } else {
        "success"
    }
}

/// `parseChecksJson`: the stored checks that have a name, a status and a URL or null.
pub fn parse_checks_json(text: Option<&str>) -> Vec<Value> {
    let Some(Value::Array(items)) = text.and_then(|t| serde_json::from_str(t).ok()) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter(|item| {
            item.get("name").is_some_and(Value::is_string)
                && item.get("status").is_some_and(Value::is_string)
                && item
                    .get("url")
                    .is_some_and(|u| u.is_null() || u.is_string())
        })
        .collect()
}

/// `mapPullRequestState`.
pub fn row_state(state: NodeState, is_draft: bool, in_merge_queue: bool) -> &'static str {
    match state {
        NodeState::Merged => "merged",
        NodeState::Closed => "closed",
        NodeState::Open if is_draft => "draft",
        NodeState::Open if in_merge_queue => "queued",
        NodeState::Open => "open",
    }
}

/// `mapReviewDecision` (mappers).
pub fn row_review(decision: ReviewDecision) -> Option<&'static str> {
    match decision {
        Some("APPROVED") => Some("approved"),
        Some("CHANGES_REQUESTED") => Some("changes_requested"),
        Some("REVIEW_REQUIRED") => Some("pending"),
        _ => None,
    }
}

pub fn coerce_state(value: Option<&str>) -> &'static str {
    match value {
        Some("merged") => "merged",
        Some("closed") => "closed",
        Some("draft") => "draft",
        Some("queued") => "queued",
        _ => "open",
    }
}

pub fn coerce_review(value: Option<&str>) -> Option<&'static str> {
    match value {
        Some("approved") => Some("approved"),
        Some("changes_requested") => Some("changes_requested"),
        Some("pending") => Some("pending"),
        _ => None,
    }
}

pub fn coerce_checks_status(value: Option<&str>) -> &'static str {
    match value {
        Some("success") => "success",
        Some("failure") => "failure",
        Some("pending") => "pending",
        _ => "none",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(number: i64, branch: &str, state: &str, merged_at: Value) -> Value {
        json!({
            "number": number, "title": format!("PR {number}"),
            "html_url": format!("https://github.com/acme/web/pull/{number}"),
            "state": state, "merged_at": merged_at, "draft": false,
            "updated_at": "2026-01-01T00:00:00Z",
            "head": {"ref": branch, "sha": format!("sha{number}"),
                     "repo": {"name": "web", "owner": {"login": "acme"}}},
            "base": {"repo": {"full_name": "acme/web"}}
        })
    }

    #[test]
    fn merged_at_must_be_a_real_utc_time() {
        assert_eq!(
            parse_merged_at(Some("2026-05-01T10:00:00Z")),
            Some(1_777_629_600_000)
        );
        assert_eq!(
            parse_merged_at(Some("2026-05-01T10:00:00.123456Z")),
            Some(1_777_629_600_123)
        );
        assert_eq!(parse_merged_at(Some("2026-02-31T10:00:00Z")), None);
        assert_eq!(parse_merged_at(Some("2026-05-01T10:00:00")), None);
        assert_eq!(parse_merged_at(Some("2026-05-01T24:00:00Z")), None);
        assert_eq!(parse_merged_at(Some("２026-05-01T10:00:00Z")), None);
        assert_eq!(parse_merged_at(None), None);
    }

    #[test]
    fn a_pull_request_is_read_as_the_original_reads_it() {
        let node = normalize(&pr(7, "feat/x", "closed", json!("2026-05-01T10:00:00Z")));
        let node = node.expect("normalized");
        assert_eq!(node.state, NodeState::Merged);
        assert!(!node.is_cross_repository);
        assert_eq!(node.key().as_deref(), Some("acme/web#feat/x"));
        let mut fork = pr(8, "main", "open", Value::Null);
        fork["head"]["repo"] = json!({"name": "web", "owner": {"login": "Fork"}});
        let fork = normalize(&fork).expect("normalized");
        assert!(fork.is_cross_repository);
        assert_eq!(fork.state, NodeState::Open);
        // A deleted fork has no repo: the user's login stands in for the owner.
        let mut gone = pr(9, "x", "closed", Value::Null);
        gone["head"]["repo"] = Value::Null;
        gone["head"]["user"] = json!({"login": "someone"});
        let gone = normalize(&gone).expect("normalized");
        assert_eq!(
            (gone.head_owner.as_deref(), gone.head_repo),
            (Some("someone"), None)
        );
        assert!(!gone.is_cross_repository);
        assert_eq!(normalize(&json!({"number": 1})), None);
    }

    #[test]
    fn the_open_candidate_on_the_exact_head_wins() {
        let head = HeadRef {
            owner: "acme".into(),
            repo: "web".into(),
            branch: "feat".into(),
        };
        let raw = json!([
            pr(1, "feat", "closed", json!("2026-01-01T00:00:00Z")),
            pr(2, "Feat", "open", Value::Null),
            pr(3, "feat", "open", Value::Null),
        ]);
        assert_eq!(candidates(&raw, &head).map(|n| n.number), Some(3));
        let raw = json!([pr(1, "feat", "closed", Value::Null)]);
        assert_eq!(candidates(&raw, &head).map(|n| n.number), Some(1));
        assert_eq!(candidates(&json!({}), &head), None);
    }

    #[test]
    fn reviews_count_each_reviewers_latest_verdict() {
        let review = |login: &str, state: &str, at: &str| json!({"user": {"login": login}, "state": state, "submitted_at": at});
        let raw = json!([
            review("ann", "CHANGES_REQUESTED", "2026-01-01T00:00:00Z"),
            review("ann", "APPROVED", "2026-01-02T00:00:00Z"),
            review("bob", "COMMENTED", "2026-01-03T00:00:00Z"),
        ]);
        assert_eq!(review_decision(&raw, NodeState::Open), Some("APPROVED"));
        let raw = json!([review("bob", "CHANGES_REQUESTED", "2026-01-01T00:00:00Z")]);
        assert_eq!(
            review_decision(&raw, NodeState::Merged),
            Some("CHANGES_REQUESTED")
        );
        assert_eq!(
            review_decision(&json!([]), NodeState::Open),
            Some("REVIEW_REQUIRED")
        );
        assert_eq!(review_decision(&json!([]), NodeState::Closed), None);
    }

    #[test]
    fn checks_keep_the_latest_of_each_name() {
        let runs = json!({"check_runs": [
            {"name": "ci", "status": "completed", "conclusion": "failure",
             "details_url": "u1", "completed_at": "2026-01-01T00:00:00Z"},
            {"name": "ci", "status": "completed", "conclusion": "success",
             "html_url": "u2", "completed_at": "2026-01-02T00:00:00Z"},
            {"name": "", "status": "completed"}
        ]});
        let statuses = json!([{"context": "deploy", "state": "pending", "target_url": null}]);
        let (checks, status) = checks_and_status(checks_of(&runs, &statuses));
        assert_eq!(
            checks,
            vec![
                json!({"name": "ci", "status": "success", "url": "u2"}),
                json!({"name": "deploy", "status": "pending", "url": null}),
            ]
        );
        assert_eq!(status, "pending");
        assert_eq!(status_of(&checks[..1]), "success");
        assert_eq!(status_of(&[]), "none");
    }

    #[test]
    fn stored_checks_need_a_name_status_and_url() {
        let stored =
            r#"[{"name":"a","status":"success","url":null,"extra":1},{"name":"b","status":"x"},5]"#;
        assert_eq!(
            parse_checks_json(Some(stored)),
            vec![json!({"name":"a","status":"success","url":null,"extra":1})]
        );
        assert!(parse_checks_json(Some("{")).is_empty());
    }

    #[test]
    fn merge_queue_membership_is_a_non_null_entry() {
        assert!(has_merge_queue_entry(
            &json!({"repository": {"pullRequest": {"mergeQueueEntry": {"id": "x"}}}})
        ));
        assert!(!has_merge_queue_entry(
            &json!({"repository": {"pullRequest": {"mergeQueueEntry": null}}})
        ));
        assert!(!has_merge_queue_entry(&json!(null)));
    }
}
