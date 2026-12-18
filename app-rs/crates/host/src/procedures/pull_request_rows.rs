//! `workspaceCreation.getPullRequestRowDetails`
//! (trpc/router/workspace-creation/procedures/get-pull-request-row-details.ts, wave 5-4b, second
//! part): the checks, diff stat and branch of pull request list rows, one `gh api graphql` read
//! per project, as `fetchPullRequestRowDetails` (shared/pull-request-row-details.ts) asks it.
//!
//! Rust answers when every project's first read succeeds and needs no second page of checks.
//! Everything else goes to the original: input its zod refuses, a project it cannot resolve
//! (the original then returns the other projects' rows), `gh` failing (it falls back to
//! Octokit), output its schema refuses, more than 100 checks on a pull request (it follows the
//! pages), and a check time `Date.parse` might read differently from the strict ISO form.

use serde_json::{Map, Value, json};

use super::issues::{Gh, gh_in};
use super::{Answer, Ctx};
use crate::trpc::{Call, Output};

/// `Number.MAX_SAFE_INTEGER`: zod's `int()` refuses past it.
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
/// `execGh`'s default output limit.
const GH_MAX_OUTPUT: usize = 10 * 1024 * 1024;

/// The input zod accepts: 1 to 50 projects, each with 1 to 100 positive integer numbers.
fn projects(call: &Call) -> Option<Vec<(String, Vec<i64>)>> {
    let input = super::input::object(call)?;
    let list = input.get("projects")?.as_array()?;
    if list.is_empty() || list.len() > 50 {
        return None;
    }
    list.iter()
        .map(|project| {
            let project = project.as_object()?;
            let id = project.get("projectId")?.as_str()?.to_owned();
            let numbers = project.get("prNumbers")?.as_array()?;
            if numbers.is_empty() || numbers.len() > 100 {
                return None;
            }
            let numbers = numbers
                .iter()
                .map(|n| {
                    let n = n.as_f64()?;
                    (n.fract() == 0.0 && n > 0.0 && n <= MAX_SAFE).then_some(n as i64)
                })
                .collect::<Option<Vec<_>>>()?;
            Some((id, numbers))
        })
        .collect()
}

/// The query `fetchPullRequestRowDetails` sends on its first page (no cursors), to the byte.
fn query(numbers: &[i64]) -> String {
    let selections: Vec<String> = numbers
        .iter()
        .map(|n| {
            format!(
                "pr{n}:pullRequest(number:{n}) {{\n\t\t\t\tnumber\n\t\t\t\tadditions\n\t\t\t\tdeletions\n\
                 \t\t\t\theadRefName\n\t\t\t\tstatusCheckRollup {{\n\t\t\t\t\tcontexts(first: 100) {{\n\
                 \t\t\t\t\t\tpageInfo {{ hasNextPage endCursor }}\n\t\t\t\t\t\tnodes {{\n\
                 \t\t\t\t\t\t\t__typename\n\t\t\t\t\t\t\t... on CheckRun {{\n\
                 \t\t\t\t\t\t\t\tname\n\t\t\t\t\t\t\t\tstatus\n\t\t\t\t\t\t\t\tconclusion\n\
                 \t\t\t\t\t\t\t\tdetailsUrl\n\t\t\t\t\t\t\t\tstartedAt\n\t\t\t\t\t\t\t\tcompletedAt\n\
                 \t\t\t\t\t\t\t}}\n\t\t\t\t\t\t\t... on StatusContext {{\n\
                 \t\t\t\t\t\t\t\tcontext\n\t\t\t\t\t\t\t\tstate\n\t\t\t\t\t\t\t\ttargetUrl\n\
                 \t\t\t\t\t\t\t\tcreatedAt\n\t\t\t\t\t\t\t}}\n\t\t\t\t\t\t}}\n\t\t\t\t\t}}\n\
                 \t\t\t\t}}\n\t\t\t}}"
            )
        })
        .collect();
    format!(
        "query($owner: String!, $name: String!) {{\n\t\trepository(owner: $owner, name: $name) {{\n\t\t\t{}\n\t\t}}\n\t}}",
        selections.join("\n")
    )
}

/// `Date.parse` of the strict ISO form GitHub sends (`2026-01-02T03:04:05Z`, up to 3 fraction
/// digits), in milliseconds; `None` for any other text, whose reading Rust does not copy.
pub(crate) fn iso_millis(text: &str) -> Option<f64> {
    let b = text.as_bytes();
    let digits = |r: std::ops::Range<usize>| -> Option<i64> {
        let s = text.get(r)?;
        s.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| s.parse().ok())?
    };
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let (y, mo, d) = (digits(0..4)?, digits(5..7)?, digits(8..10)?);
    let (h, mi, s) = (digits(11..13)?, digits(14..16)?, digits(17..19)?);
    let rest = &text[19..];
    let millis = match rest {
        "Z" => 0,
        _ => {
            let fraction = rest.strip_prefix('.')?.strip_suffix('Z')?;
            if fraction.is_empty()
                || fraction.len() > 3
                || !fraction.bytes().all(|c| c.is_ascii_digit())
            {
                return None;
            }
            format!("{fraction:0<3}").parse::<i64>().ok()?
        }
    };
    if !(1..=12).contains(&mo) || d < 1 || h > 23 || mi > 59 || s > 59 {
        return None;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let month_days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if d > month_days[(mo - 1) as usize] {
        return None;
    }
    // Days from 1970-01-01 (civil-from-days, proleptic Gregorian).
    let (yy, mm) = if mo <= 2 {
        (y - 1, mo + 9)
    } else {
        (y, mo - 3)
    };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let doy = (153 * mm + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some((((days * 24 + h) * 60 + mi) * 60 + s) as f64 * 1000.0 + millis as f64)
}

/// A check as `parseCheckContexts` keeps it: name, `{ name, status, url }`, recency.
pub(crate) type Check = (String, Value, f64);

/// `nullable().optional().default(null)` on a string: `Some(None)` absent or null.
fn optional_string(node: &Map<String, Value>, key: &str) -> Option<Option<String>> {
    match node.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(s)) => Some(Some(s.clone())),
        Some(_) => None,
    }
}

/// Recency of a time `getCheckRunRecency` / `getStatusContextRecency` read: 0 with none.
fn recency_of(time: Option<&str>) -> Option<f64> {
    match time {
        None | Some("") => Some(0.0),
        Some(time) => iso_millis(time),
    }
}

/// One context through `pullRequestCheckContextSchema` (CheckRun first, then StatusContext) and
/// `parseCheckContexts`'s mapping: `(name, check, recency)`. `None` where the union refuses or
/// Rust would read a time its own way.
pub(super) fn check(node: &Map<String, Value>) -> Option<Check> {
    let typename = node.get("__typename");
    let as_check_run = typename.is_none() || typename.and_then(Value::as_str) == Some("CheckRun");
    if as_check_run
        && let (Some(Value::String(name)), Some(Value::String(status))) =
            (node.get("name"), node.get("status"))
        && let (Some(conclusion), Some(url), Some(started), Some(completed)) = (
            optional_string(node, "conclusion"),
            optional_string(node, "detailsUrl"),
            optional_string(node, "startedAt"),
            optional_string(node, "completedAt"),
        )
    {
        let suite_id = match node.get("checkSuite") {
            None | Some(Value::Null) => None,
            Some(Value::Object(suite)) => match suite.get("workflowRun")? {
                Value::Null => None,
                Value::Object(run) => match run.get("databaseId")? {
                    Value::Null => None,
                    Value::Number(id) => Some(id.as_f64()?),
                    _ => return None,
                },
                _ => return None,
            },
            Some(_) => return None,
        };
        let recency = match suite_id {
            Some(id) => id,
            None => recency_of(completed.as_deref().or(started.as_deref()))?,
        };
        let status = run_status(status, conclusion.as_deref());
        return Some((
            name.clone(),
            json!({ "name": name, "status": status, "url": url }),
            recency,
        ));
    }
    let as_status = typename.is_none() || typename.and_then(Value::as_str) == Some("StatusContext");
    if !as_status {
        return None;
    }
    let (Some(Value::String(context)), Some(Value::String(state))) =
        (node.get("context"), node.get("state"))
    else {
        return None;
    };
    let (url, created) = (
        optional_string(node, "targetUrl")?,
        optional_string(node, "createdAt")?,
    );
    let status = match state.as_str() {
        "SUCCESS" => "success",
        "FAILURE" | "ERROR" => "failure",
        _ => "pending",
    };
    Some((
        context.clone(),
        json!({ "name": context, "status": status, "url": url }),
        recency_of(created.as_deref())?,
    ))
}

/// `checkRunStatus` (shared/pull-request-checks.ts).
pub(crate) fn run_status(status: &str, conclusion: Option<&str>) -> &'static str {
    if status != "COMPLETED" {
        return "pending";
    }
    match conclusion {
        Some("SUCCESS") => "success",
        Some("FAILURE" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE") => "failure",
        Some("CANCELLED") => "cancelled",
        Some("SKIPPED" | "NEUTRAL") => "skipped",
        _ => "pending",
    }
}

/// `normalizePullRequestChecks` past the schema: `parseCheckContexts` keeps the latest check of
/// each name where the name first appeared, then `computeChecksStatus`.
pub(crate) fn normalized_checks(found: Vec<Check>) -> (Vec<Value>, &'static str) {
    let mut checks: Vec<Check> = Vec::new();
    for (name, check, recency) in found {
        match checks.iter_mut().find(|(n, ..)| *n == name) {
            Some(entry) if recency > entry.2 => *entry = (name, check, recency),
            Some(_) => {}
            None => checks.push((name, check, recency)),
        }
    }
    let statuses: Vec<&str> = checks
        .iter()
        .filter_map(|(_, check, _)| check["status"].as_str())
        .collect();
    let status = if statuses.is_empty() {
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
    };
    (
        checks.into_iter().map(|(_, check, _)| check).collect(),
        status,
    )
}

/// An integer JavaScript writes as Rust does; other numbers go to the original.
pub(super) fn safe_int(value: &Value) -> Option<Value> {
    let n = value.as_f64()?;
    (n.fract() == 0.0 && n.abs() <= MAX_SAFE).then(|| json!(n as i64))
}

/// One project's rows from `gh`'s stdout, in the order of `numbers`; `None` where the original
/// would throw or follow another page.
fn rows(project_id: &str, numbers: &[i64], stdout: &[u8]) -> Option<Vec<Value>> {
    let text = crate::js::trim(std::str::from_utf8(stdout).ok()?);
    let raw: Value = serde_json::from_str(text).ok()?;
    let data = match raw.get("data") {
        Some(inner @ (Value::Object(_) | Value::Array(_))) if raw.is_object() => inner,
        _ => &raw,
    };
    let repository = match data.as_object()?.get("repository")? {
        Value::Null => return Some(Vec::new()),
        Value::Object(repository) => repository,
        _ => return None,
    };
    // By the number GitHub answered, as `fetchPullRequestRowDetails` keys them.
    let mut contexts: Vec<(i64, Vec<Check>)> = Vec::new();
    let mut details: Vec<(i64, Value, Value, Value)> = Vec::new();
    for pull in repository.values() {
        let pull = match pull {
            Value::Null => continue,
            Value::Object(pull) => pull,
            _ => return None,
        };
        let number = safe_int(pull.get("number")?)?.as_i64()?;
        let count = |key: &str| match pull.get(key) {
            None => Some(Value::Null),
            Some(value) => safe_int(value),
        };
        let (additions, deletions) = (count("additions")?, count("deletions")?);
        let head = match pull.get("headRefName") {
            None => Value::Null,
            Some(Value::String(s)) => json!(s),
            Some(_) => return None,
        };
        let mut found = Vec::new();
        match pull.get("statusCheckRollup") {
            None | Some(Value::Null) => {}
            Some(Value::Object(rollup)) => {
                let list = rollup.get("contexts")?.as_object()?;
                let page = list.get("pageInfo")?.as_object()?;
                match (page.get("hasNextPage")?, page.get("endCursor")?) {
                    (Value::Bool(false), Value::Null | Value::String(_)) => {}
                    _ => return None,
                }
                for node in list.get("nodes")?.as_array()? {
                    match node {
                        Value::Null => {}
                        Value::Object(node) => found.push(check(node)?),
                        _ => return None,
                    }
                }
            }
            Some(_) => return None,
        }
        match contexts.iter_mut().find(|(n, _)| *n == number) {
            Some((_, list)) => list.extend(found),
            None => contexts.push((number, found)),
        }
        match details.iter_mut().find(|(n, ..)| *n == number) {
            Some(entry) => *entry = (number, additions, deletions, head),
            None => details.push((number, additions, deletions, head)),
        }
    }
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for &number in numbers {
        if seen.contains(&number) {
            continue;
        }
        seen.push(number);
        let found = contexts
            .iter()
            .find(|(n, _)| *n == number)
            .map(|(_, list)| list.clone())
            .unwrap_or_default();
        let (checks, checks_status) = normalized_checks(found);
        let (additions, deletions, head) = details
            .iter()
            .find(|(n, ..)| *n == number)
            .map(|(_, a, d, h)| (a.clone(), d.clone(), h.clone()))
            .unwrap_or((Value::Null, Value::Null, Value::Null));
        out.push(json!({
            "projectId": project_id,
            "prNumber": number,
            "checks": checks,
            "checksStatus": checks_status,
            "additions": additions,
            "deletions": deletions,
            "headRefName": head,
        }));
    }
    Some(out)
}

pub async fn get_pull_request_row_details(ctx: Ctx, call: Call) -> Answer {
    let Some(projects) = projects(&call) else {
        return Answer::Original;
    };
    // Every project resolves before any `gh` read, so a forwarded call spends no GitHub quota
    // twice.
    let mut resolved = Vec::new();
    for (project_id, numbers) in projects {
        let Some(Some((path, remote))) =
            super::pull_requests::live_project(&ctx, project_id.clone()).await
        else {
            return Answer::Original;
        };
        if path.is_empty() {
            return Answer::Original;
        }
        let Ok(Some((repo, root))) =
            super::pull_requests::github_repo_and_root(&path, remote.as_deref()).await
        else {
            return Answer::Original;
        };
        resolved.push((project_id, numbers, repo, root));
    }
    let env = crate::git_env::tool_env().await;
    let mut all = Vec::new();
    for (project_id, numbers, repo, root) in resolved {
        let mut distinct: Vec<i64> = Vec::new();
        for n in &numbers {
            if !distinct.contains(n) {
                distinct.push(*n);
            }
        }
        let query = format!("query={}", query(&distinct));
        let (owner, name) = (
            format!("owner={}", repo.owner),
            format!("name={}", repo.name),
        );
        let args = ["api", "graphql", "-f", &query, "-f", &owner, "-f", &name];
        let Gh::Exited(out) = gh_in(&args, &env, Some(&root)).await else {
            return Answer::Original;
        };
        if !out.status.success()
            || out.stdout.len() > GH_MAX_OUTPUT
            || out.stderr.len() > GH_MAX_OUTPUT
        {
            return Answer::Original;
        }
        let Some(rows) = rows(&project_id, &numbers, &out.stdout) else {
            return Answer::Original;
        };
        all.extend(rows);
    }
    Answer::Value(Output::json(json!({ "rows": all })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_times_read_as_javascript_reads_them() {
        assert_eq!(iso_millis("1970-01-01T00:00:00Z"), Some(0.0));
        // `gh pr view` writes Go's zero time for a check that has not started.
        assert_eq!(
            iso_millis("0001-01-01T00:00:00Z"),
            Some(-62_135_596_800_000.0)
        );
        assert_eq!(
            iso_millis("2026-01-02T03:04:05Z"),
            Some(1_767_323_045_000.0)
        );
        assert_eq!(
            iso_millis("2024-02-29T00:00:00.5Z"),
            Some(1_709_164_800_500.0)
        );
        for odd in [
            "2026-02-30T00:00:00Z",
            "2026-01-02 03:04:05Z",
            "2026-01-02T03:04:05+01:00",
            "x",
        ] {
            assert_eq!(iso_millis(odd), None, "{odd}");
        }
    }

    #[test]
    fn rows_keep_the_latest_check_of_each_name_in_its_first_place() {
        let out = br#"{"data":{"repository":{"pr7":{"number":7,"additions":3,"deletions":1,"headRefName":"feat","statusCheckRollup":{"contexts":{"pageInfo":{"hasNextPage":false,"endCursor":null},"nodes":[
            {"__typename":"CheckRun","name":"ci","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"u1","startedAt":"2026-01-01T00:00:00Z","completedAt":"2026-01-01T00:01:00Z"},
            {"__typename":"StatusContext","context":"deploy","state":"PENDING","targetUrl":null,"createdAt":"2026-01-01T00:00:00Z"},
            {"__typename":"CheckRun","name":"ci","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"u2","startedAt":null,"completedAt":"2026-01-02T00:00:00Z"},
            null]}}},"pr8":null}}}"#;
        let rows = rows("p1", &[7, 8, 7], out).unwrap();
        assert_eq!(
            Value::Array(rows),
            json!([
                {"projectId":"p1","prNumber":7,"checks":[{"name":"ci","status":"success","url":"u2"},{"name":"deploy","status":"pending","url":null}],"checksStatus":"pending","additions":3,"deletions":1,"headRefName":"feat"},
                {"projectId":"p1","prNumber":8,"checks":[],"checksStatus":"none","additions":null,"deletions":null,"headRefName":null}
            ])
        );
    }

    #[test]
    fn no_repository_answers_no_rows() {
        assert_eq!(
            rows("p", &[1], br#"{"data":{"repository":null}}"#),
            Some(vec![])
        );
    }

    #[test]
    fn what_the_original_reads_another_way_goes_to_it() {
        for out in [
            r#"{"data":{"repository":{"pr1":{"number":1,"statusCheckRollup":{"contexts":{"pageInfo":{"hasNextPage":true,"endCursor":"c"},"nodes":[]}}}}}}"#,
            r#"{"data":{"repository":{"pr1":{"number":1,"additions":null}}}}"#,
            r#"{"data":{"repository":{"pr1":{"number":1.5}}}}"#,
            r#"{"data":{}}"#,
            r#"{"data":{"repository":{"pr1":{"number":1,"statusCheckRollup":{"contexts":{"pageInfo":{"hasNextPage":false,"endCursor":null},"nodes":[{"__typename":"CheckRun","name":"a","status":"X","completedAt":"Jan 1 2026"}]}}}}}}"#,
            r#"{"data":{"repository":{"pr1":{"number":1,"statusCheckRollup":{"contexts":{"pageInfo":{"hasNextPage":false,"endCursor":null},"nodes":[{}]}}}}}}"#,
            "not json",
        ] {
            assert_eq!(rows("p", &[1], out.as_bytes()), None, "{out}");
        }
    }

    #[test]
    fn input_outside_the_schema_goes_to_the_original() {
        let call = |input: Value| Call {
            path: "workspaceCreation.getPullRequestRowDetails".into(),
            input: Some(json!({ "json": input })),
        };
        assert!(
            projects(&call(
                json!({"projects":[{"projectId":"a","prNumbers":[1,2]}]})
            ))
            .is_some()
        );
        for bad in [
            json!({"projects":[]}),
            json!({"projects":[{"projectId":"a","prNumbers":[]}]}),
            json!({"projects":[{"projectId":"a","prNumbers":[0]}]}),
            json!({"projects":[{"projectId":"a","prNumbers":[1.5]}]}),
            json!({"projects":[{"projectId":1,"prNumbers":[1]}]}),
        ] {
            assert!(projects(&call(bad.clone())).is_none(), "{bad}");
        }
    }
}

#[cfg(test)]
mod query_text {
    /// Written by `fetchPullRequestRowDetails` for PRs 7 and 8 on its first page.
    #[test]
    fn query_is_the_originals_to_the_byte() {
        let expected = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/pull_request_row_details_query.txt"
        ))
        .unwrap();
        assert_eq!(super::query(&[7, 8]), expected);
    }
}
