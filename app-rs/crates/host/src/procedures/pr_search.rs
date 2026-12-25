//! `workspaceCreation.searchPullRequests`
//! (trpc/router/workspace-creation/procedures/search-pull-requests.ts, wave 5-4b, fourth part):
//! the pull requests of one or more projects' GitHub repositories, for the pull request list and
//! the composer's mentions, read with the user's `gh` as the original's gh path reads them.
//!
//! Rust answers the calls with `deferChecks`, which both callers send: a search (any author,
//! reviewer, review or "my work" qualifier is text in the query), a number (`#12`, `12` or a pull
//! request URL of the repository) with no reviewer, review or "my work" filter, and a URL of
//! another repository. Everything else goes to the original: calls without `deferChecks` (it adds
//! checks to the rows), a number with a reviewer, review or "my work" filter (it asks GitHub who
//! the viewer is and which teams they are in), and what the issue search sends there too
//! (issue_search.rs).

use serde_json::{Map, Value, json};

use super::issue_search::{
    Issue, MAX_SAFE, Normalized, Target, by_update, chunks, login, normalize, project_of, read,
    resolved_targets, run, search, whole,
};
use super::pull_request_rows::{check, normalized_checks, safe_int};
use super::{Answer, Ctx};
use crate::trpc::{Call, Output};

const PR_VIEW_FIELDS: &str = "number,title,url,state,isDraft,author,mergedAt,updatedAt,statusCheckRollup,reviewDecision,reviewRequests,latestReviews,additions,deletions,headRefName";
/// `GITHUB_SEARCH_RESULT_LIMIT`.
const SEARCH_RESULT_LIMIT: f64 = 1_000.0;

/// The fields `searchPullRequestsInputSchema` adds to the issue search's, past its refinements.
struct Filters {
    authors: Option<Vec<String>>,
    reviewers: Option<Vec<String>>,
    review: Option<&'static str>,
    team_review: bool,
    merged_only: bool,
    viewer: Option<&'static str>,
    defer_checks: bool,
}

/// `githubLoginSchema`: trimmed, `@?`, 1 to 39 letters, digits and single hyphens, an optional
/// `[bot]`; the login without its `@`.
fn github_login(text: &str) -> Option<String> {
    let text = crate::js::trim(text);
    let body = text.strip_prefix('@').unwrap_or(text);
    let core = match body.len().checked_sub(5).and_then(|at| body.get(at..)) {
        Some(tail) if tail.eq_ignore_ascii_case("[bot]") => &body[..body.len() - 5],
        _ => body,
    };
    let bytes = core.as_bytes();
    let ok = (1..=39).contains(&bytes.len())
        && bytes
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || *c == b'-')
        && bytes[0].is_ascii_alphanumeric()
        && bytes[bytes.len() - 1].is_ascii_alphanumeric()
        && !body.contains("--");
    ok.then(|| body.to_owned())
}

/// `z.string().transform(split(",")).pipe(z.array(githubLoginSchema).min(1).max(20))`.
fn logins(value: Option<&Value>) -> Option<Option<Vec<String>>> {
    let Some(value) = value else {
        return Some(None);
    };
    let list: Vec<String> = value
        .as_str()?
        .split(',')
        .map(github_login)
        .collect::<Option<_>>()?;
    (list.len() <= 20).then_some(Some(list))
}

fn filters(input: &Map<String, Value>) -> Option<Filters> {
    let authors = logins(input.get("author"))?;
    let reviewers = logins(input.get("reviewer"))?;
    let (review, team_review) = match input.get("review") {
        None => (None, false),
        Some(Value::String(review)) => (
            Some(match review.as_str() {
                "none" => "review:none",
                "required" => "review:required",
                "approved" => "review:approved",
                "changes-requested" => "review:changes_requested",
                "reviewed-by-me" => "reviewed-by:@me",
                "not-reviewed-by-me" => "-reviewed-by:@me",
                "review-requested" => "user-review-requested:@me",
                "team-review-requested" => "review-requested:@me",
                _ => return None,
            }),
            review == "team-review-requested",
        ),
        Some(_) => return None,
    };
    let flag = |key: &str| match input.get(key) {
        None => Some(false),
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => None,
    };
    let viewer = match input.get("viewerRelationship") {
        None => None,
        Some(Value::String(relation)) => Some(match relation.as_str() {
            "needs-review" => "user-review-requested:@me",
            "reviewed" => "reviewed-by:@me -user-review-requested:@me",
            "authored" => "author:@me",
            _ => return None,
        }),
        Some(_) => return None,
    };
    let filters = Filters {
        authors,
        reviewers,
        review,
        team_review,
        merged_only: flag("mergedOnly")?,
        viewer,
        defer_checks: flag("deferChecks")?,
    };
    // The two refinements: they refuse the input.
    let mixed = filters.viewer.is_some()
        && (filters.authors.is_some() || filters.reviewers.is_some() || filters.review.is_some());
    (!mixed && !(filters.reviewers.is_some() && filters.team_review)).then_some(filters)
}

/// `normalizePullRequestState`.
fn pr_state(state: &str, merged_at: Option<&str>) -> &'static str {
    if merged_at.is_some_and(|at| !at.is_empty()) {
        "merged"
    } else if state.eq_ignore_ascii_case("closed") {
        "closed"
    } else {
        "open"
    }
}

/// A string field that may be absent or null, as `nullable().optional()` reads it.
fn nullable(map: &Map<String, Value>, key: &str) -> Option<Option<String>> {
    match map.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(s)) => Some(Some(s.clone())),
        Some(_) => None,
    }
}

/// A string field that may be absent, as `optional()` reads it.
fn optional(map: &Map<String, Value>, key: &str) -> Option<Option<String>> {
    match map.get(key) {
        None => Some(None),
        Some(Value::String(s)) => Some(Some(s.clone())),
        Some(_) => None,
    }
}

/// `z.array(item).nullable().optional()`, each element checked by `item`.
fn list_of(
    map: &Map<String, Value>,
    key: &str,
    item: impl Fn(&Map<String, Value>) -> bool,
) -> bool {
    match map.get(key) {
        None | Some(Value::Null) => true,
        Some(Value::Array(items)) => items.iter().all(|i| i.as_object().is_some_and(&item)),
        Some(_) => false,
    }
}

/// `ghPrViewSchema` and `ghDirectLookupRow` without reviewer, review or "my work" filters: the
/// row, `Some(None)` where the author or merged-only filter leaves it out.
fn viewed(
    target: &Target,
    stdout: &[u8],
    authors: Option<&[String]>,
    merged_only: bool,
) -> Option<Option<Issue>> {
    let raw = read(stdout)?;
    let text = |key: &str| raw.get(key).and_then(Value::as_str);
    let number = whole(raw.get("number")?)?;
    let (title, url, state) = (text("title")?, text("url")?, text("state")?);
    let is_draft = match raw.get("isDraft") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return None,
    };
    let author = login(raw.get("author"))?;
    let (merged, updated) = (nullable(&raw, "mergedAt")?, nullable(&raw, "updatedAt")?);
    let found = match raw.get("statusCheckRollup") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(nodes)) => nodes
            .iter()
            .map(|node| check(node.as_object()?))
            .collect::<Option<Vec<_>>>()?,
        Some(_) => return None,
    };
    nullable(&raw, "reviewDecision")?;
    let request = |r: &Map<String, Value>| {
        ["login", "slug", "name"]
            .iter()
            .all(|k| optional(r, k).is_some())
    };
    let review =
        |r: &Map<String, Value>| login(r.get("author")).is_some() && optional(r, "state").is_some();
    if !list_of(&raw, "reviewRequests", request) || !list_of(&raw, "latestReviews", review) {
        return None;
    }
    let count = |key: &str| match raw.get(key) {
        None => Some(Value::Null),
        Some(value) => safe_int(value),
    };
    let (additions, deletions) = (count("additions")?, count("deletions")?);
    let head = optional(&raw, "headRefName")?;
    let state = pr_state(state, merged.as_deref());
    if merged_only && state != "merged" {
        return Some(None);
    }
    if let Some(authors) = authors {
        // JavaScript lower-cases some letters outside ASCII into it (`K` to `k`).
        let login = author.as_str();
        if login.is_some_and(|l| !l.is_ascii()) {
            return None;
        }
        if !authors
            .iter()
            .any(|a| login.is_some_and(|l| l.eq_ignore_ascii_case(a)))
        {
            return Some(None);
        }
    }
    let updated_key = updated.clone().unwrap_or_default();
    if !updated_key.is_ascii() {
        return None;
    }
    let (checks, checks_status) = normalized_checks(found);
    Some(Some(Issue {
        value: json!({
            "projectId": target.project_id,
            "prNumber": number,
            "title": title,
            "url": url,
            "state": state,
            "isDraft": is_draft,
            "authorLogin": author,
            "updatedAt": updated,
            "checks": checks,
            "checksStatus": checks_status,
            "additions": additions,
            "deletions": deletions,
            "headRefName": head,
        }),
        updated: updated_key,
    }))
}

/// `searchIssuesResponseSchema` (its pull request form) and `ghApiSearchPullRequests`'s items:
/// the rows, and the total.
fn search_items(chunk: &[&Target], stdout: &[u8]) -> Option<(Vec<Issue>, i64)> {
    let raw = read(stdout)?;
    let total = whole(raw.get("total_count")?)?;
    let mut parsed = Vec::new();
    for item in raw.get("items")?.as_array()? {
        let item = item.as_object()?;
        let text = |key: &str| item.get(key).and_then(Value::as_str);
        let number = whole(item.get("number")?)?;
        let (title, url, state) = (text("title")?, text("html_url")?, text("state")?);
        let is_draft = match item.get("draft") {
            None => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => return None,
        };
        let author = login(item.get("user"))?;
        let pull = match item.get("pull_request") {
            None => None,
            Some(Value::Object(pull)) => Some(nullable(pull, "merged_at")?),
            Some(_) => return None,
        };
        let (updated, repository) = (
            optional(item, "updated_at")?,
            optional(item, "repository_url")?,
        );
        parsed.push((
            number, title, url, state, is_draft, author, pull, updated, repository,
        ));
    }
    let mut rows = Vec::new();
    for (number, title, url, state, is_draft, author, pull, updated, repository) in parsed {
        let Some(merged) = pull else {
            continue;
        };
        let Some(project_id) = project_of(chunk, repository.as_deref())? else {
            continue;
        };
        let updated_key = updated.clone().unwrap_or_default();
        if !updated_key.is_ascii() {
            return None;
        }
        rows.push(Issue {
            value: json!({
                "projectId": project_id,
                "prNumber": number,
                "title": title,
                "url": url,
                "state": pr_state(state, merged.as_deref()),
                "isDraft": is_draft,
                "authorLogin": author,
                "updatedAt": updated,
                "checks": [],
                "checksStatus": "none",
                "additions": null,
                "deletions": null,
                "headRefName": null,
            }),
            updated: updated_key,
        });
    }
    Some((rows, total))
}

/// The page, or the original's refusal of a project that does not resolve (with
/// `ORGANON_NEXT_HOST_REST_2=1`); `None` for the original to answer.
async fn answer(ctx: Ctx, call: Call) -> Option<Result<Value, Answer>> {
    let input = super::input::object(&call)?;
    let search = search(&input)?;
    let filters = filters(&input)?;
    if !filters.defer_checks {
        return None;
    }
    let targets = match resolved_targets(&ctx, &search).await? {
        Ok(targets) if !targets.is_empty() => targets,
        Err(failure) if ctx.next_host_rest_2 => return Some(Err(failure.answer(&call.path))),
        _ => return None,
    };
    let page = search.page;
    let normalized: Vec<Normalized> = targets
        .iter()
        .map(|t| normalize(&search.query, &t.owner, &t.name, true))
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
        return Some(Ok(json!({
            "pullRequests": [],
            "totalCount": 0,
            "hasNextPage": false,
            "page": page,
            "repoMismatch": repos.join(", "),
        })));
    }
    let env = crate::git_env::tool_env().await;
    if let Some(Normalized::Direct(number)) = normalized
        .iter()
        .find(|n| matches!(n, Normalized::Direct(_)))
    {
        // These ask GitHub who the viewer is and which teams they are in: the original's.
        if filters.reviewers.is_some() || filters.review.is_some() || filters.viewer.is_some() {
            return None;
        }
        // `Number.parseInt` loses digits past 15; `String()` of it is not the input then.
        if number.len() > 15 {
            return None;
        }
        let number = number.parse::<u64>().ok()?.to_string();
        let mut found = Vec::new();
        for target in direct {
            let repo = format!("{}/{}", target.owner, target.name);
            let args = [
                "pr",
                "view",
                &number,
                "--repo",
                &repo,
                "--json",
                PR_VIEW_FIELDS,
            ];
            let out = run(&args, &env, &target.path).await?;
            found.extend(viewed(
                target,
                &out,
                filters.authors.as_deref(),
                filters.merged_only,
            )?);
        }
        let total = found.len();
        return Some(Ok(json!({
            "pullRequests": by_update(found),
            "totalCount": total,
            "hasNextPage": false,
            "page": page,
        })));
    }
    let authors = filters.authors.as_ref().map(|list| {
        list.iter()
            .map(|a| format!("author:{a}"))
            .collect::<Vec<_>>()
            .join(" ")
    });
    let reviewers = filters.reviewers.as_ref().map(|list| {
        list.iter()
            .map(|r| format!("review-requested:{r}"))
            .collect::<Vec<_>>()
            .join(" ")
    });
    let first = match &normalized[0] {
        Normalized::Text(query) | Normalized::Direct(query) => query.as_str(),
        Normalized::Mismatch => "",
    };
    let effective = [
        first,
        authors.as_deref().unwrap_or(""),
        reviewers.as_deref().unwrap_or(""),
        filters.review.unwrap_or(""),
        filters.viewer.unwrap_or(""),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    let state = if filters.merged_only {
        "is:merged"
    } else if search.include_closed {
        ""
    } else {
        "is:open"
    };
    let qualifiers = ["is:pr", state, effective.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let (mut rows, mut total, mut next) = (Vec::new(), 0_i64, false);
    for chunk in chunks(&targets, &qualifiers) {
        let mut q: Vec<String> = chunk
            .iter()
            .map(|t| format!("repo:{}/{}", t.owner, t.name))
            .collect();
        q.push(qualifiers.clone());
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
        rows.extend(items);
        total += count;
        next |= (page as f64) * (search.limit as f64) < (count as f64).min(SEARCH_RESULT_LIMIT);
    }
    if total.unsigned_abs() > MAX_SAFE as u64 {
        return None;
    }
    Some(Ok(json!({
        "pullRequests": by_update(rows),
        "totalCount": total,
        "hasNextPage": next,
        "page": page,
        "checksDeferred": true,
    })))
}

pub async fn search_pull_requests(ctx: Ctx, call: Call) -> Answer {
    match answer(ctx, call).await {
        Some(Ok(value)) => Answer::Value(Output::json(value)),
        Some(Err(refused)) => refused,
        None => Answer::Original,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch host database with these projects: (id, folder).
    fn projects_db(projects: &[(&str, &str)], extra: &[(&str, &str)]) -> (tempfile::TempDir, Ctx) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let db = dir.path().join("host.db");
        let conn = rusqlite::Connection::open(&db).unwrap_or_else(|e| panic!("{e}"));
        conn.execute_batch(
            "create table projects (id text primary key, repo_path text, remote_name text, deleted_at integer);",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        for (id, folder) in projects {
            conn.execute(
                "insert into projects (id, repo_path) values (?1, ?2)",
                [id, folder],
            )
            .unwrap_or_else(|e| panic!("{e}"));
        }
        let db = db.to_string_lossy().into_owned();
        let mut pairs = vec![("HOST_DB_PATH", db.as_str())];
        pairs.extend_from_slice(extra);
        (dir, super::super::tests::ctx(&pairs))
    }

    fn refusal(answer: Answer) -> Value {
        match answer {
            Answer::Error(shape, meta) => json!({ "shape": shape, "meta": meta }),
            Answer::Original => json!("original"),
            Answer::Value(_) => panic!("answered"),
        }
    }

    fn ask(project: &str, batch: Option<&[&str]>) -> Call {
        let mut input = json!({ "projectId": project, "deferChecks": true });
        if let Some(ids) = batch {
            input["projectIds"] = json!(ids);
        }
        Call {
            path: "workspaceCreation.searchPullRequests".into(),
            input: Some(json!({ "json": input })),
        }
    }

    #[tokio::test]
    async fn a_project_that_does_not_resolve_is_refused_as_the_original_refuses_it() {
        let folders = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let plain = folders.path().join("plain");
        let repo = folders.path().join("repo");
        std::fs::create_dir_all(&plain).unwrap_or_else(|e| panic!("{e}"));
        std::fs::create_dir_all(&repo).unwrap_or_else(|e| panic!("{e}"));
        let init = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&repo)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .status();
        assert!(init.is_ok_and(|s| s.success()));
        // A folder this process may not open, and one that is gone: real errors, unmarked.
        let blocked = folders.path().join("blocked");
        std::fs::create_dir_all(&blocked).unwrap_or_else(|e| panic!("{e}"));
        let mode = |bits| {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&blocked, std::fs::Permissions::from_mode(bits))
                .unwrap_or_else(|e| panic!("{e}"));
        };
        mode(0o000);
        let blocked_path = blocked.to_string_lossy().into_owned();
        let deleted = folders
            .path()
            .join("deleted")
            .to_string_lossy()
            .into_owned();
        let plain = plain.to_string_lossy().into_owned();
        let repo_root = std::fs::canonicalize(&repo)
            .unwrap_or_else(|e| panic!("{e}"))
            .to_string_lossy()
            .into_owned();
        let repo = repo.to_string_lossy().into_owned();
        let projects = [
            ("plain", plain.as_str()),
            ("repo", repo.as_str()),
            ("empty", ""),
            ("blocked", blocked_path.as_str()),
            ("deleted", deleted.as_str()),
        ];
        let flag = [("ORGANON_NEXT_HOST_REST_2", "1")];

        let (_off_dir, off) = projects_db(&projects, &[]);
        assert_eq!(
            refusal(search_pull_requests(off, ask("plain", None)).await),
            json!("original")
        );

        let (_dir, on) = projects_db(&projects, &flag);
        let refused = |answer| {
            let r = refusal(answer);
            (
                r["shape"]["data"]["code"].clone(),
                r["shape"]["message"].clone(),
            )
        };
        assert_eq!(
            refused(search_pull_requests(on.clone(), ask("plain", None)).await),
            (
                json!("BAD_REQUEST"),
                json!(format!("Failed to inspect git repository at {plain}"))
            )
        );
        assert_eq!(
            refused(search_pull_requests(on.clone(), ask("repo", None)).await),
            (
                json!("BAD_REQUEST"),
                json!(format!("Repository at {repo_root} has no GitHub remote."))
            )
        );
        // Which of the two, for the page's empty state: the formatter copies the cause.
        let unavailable = |answer| {
            let r = refusal(answer);
            (
                r["shape"]["data"]["githubRepoUnavailable"].clone(),
                r["meta"].get("data.githubRepoUnavailable").cloned(),
            )
        };
        assert_eq!(
            unavailable(search_pull_requests(on.clone(), ask("plain", None)).await),
            (
                json!({ "kind": "NOT_A_GIT_REPOSITORY", "projectId": "plain" }),
                None
            )
        );
        assert_eq!(
            unavailable(search_pull_requests(on.clone(), ask("repo", None)).await),
            (
                json!({ "kind": "NO_GITHUB_REMOTE", "projectId": "repo" }),
                None
            )
        );
        for (id, folder) in [("blocked", &blocked_path), ("deleted", &deleted)] {
            let answer = search_pull_requests(on.clone(), ask(id, None)).await;
            let r = refusal(answer);
            assert_eq!(
                r["shape"]["message"],
                json!(format!("Failed to inspect git repository at {folder}")),
                "{id}"
            );
            assert_eq!(
                r["shape"]["data"]["githubRepoUnavailable"],
                json!(null),
                "{id}"
            );
            assert_eq!(
                r["meta"]["data.githubRepoUnavailable"],
                json!(["undefined"]),
                "{id}"
            );
        }
        mode(0o755);
        // A batch where nothing resolves throws its first failure, in the order asked.
        assert_eq!(
            refused(search_pull_requests(on.clone(), ask("repo", Some(&["repo", "plain"]))).await),
            (
                json!("BAD_REQUEST"),
                json!(format!("Repository at {repo_root} has no GitHub remote."))
            )
        );
        let not_setup = refusal(search_pull_requests(on.clone(), ask("gone", None)).await);
        assert_eq!(
            not_setup["shape"]["message"],
            json!("Project is not set up on this host")
        );
        assert_eq!(
            not_setup["shape"]["data"]["code"],
            json!("PRECONDITION_FAILED")
        );
        assert_eq!(not_setup["shape"]["data"]["httpStatus"], json!(412));
        assert_eq!(
            not_setup["shape"]["data"]["projectNotSetup"],
            json!({ "kind": "PROJECT_NOT_SETUP", "projectId": "gone" })
        );
        assert!(not_setup["meta"].get("data.projectNotSetup").is_none());
        assert_eq!(
            not_setup["meta"]["data.teardownFailure"],
            json!(["undefined"])
        );
        assert_eq!(
            not_setup["meta"]["data.githubRepoUnavailable"],
            json!(["undefined"])
        );
        // The issue search keeps every refusal the original's.
        let issues = Call {
            path: "workspaceCreation.searchGitHubIssues".into(),
            input: Some(json!({ "json": { "projectId": "plain" } })),
        };
        assert!(matches!(
            super::super::issue_search::search_github_issues(on.clone(), issues).await,
            Answer::Original
        ));
        let empty = refusal(search_pull_requests(on, ask("empty", None)).await);
        assert_eq!(
            empty["shape"]["data"]["projectNotSetup"]["projectId"],
            json!("empty")
        );
    }

    fn target(id: &str, owner: &str, name: &str) -> Target {
        Target {
            project_id: id.into(),
            owner: owner.into(),
            name: name.into(),
            path: "/x".into(),
        }
    }

    #[test]
    fn logins_are_read_as_github_login_schema_reads_them() {
        assert_eq!(github_login(" @Octo-Cat "), Some("Octo-Cat".into()));
        assert_eq!(
            github_login("dependabot[BOT]"),
            Some("dependabot[BOT]".into())
        );
        for bad in [
            "",
            "-a",
            "a-",
            "a--b",
            "@",
            "a_b",
            "[bot]",
            &"a".repeat(40),
            "ä",
        ] {
            assert_eq!(github_login(bad), None, "{bad:?}");
        }
        assert_eq!(github_login(&"a".repeat(39)).map(|l| l.len()), Some(39));
    }

    #[test]
    fn refinements_and_unknown_values_refuse_the_input() {
        let f = |v: Value| filters(v.as_object().unwrap());
        assert!(
            f(json!({"author": "ann,bo", "review": "approved", "deferChecks": true})).is_some()
        );
        for bad in [
            json!({"viewerRelationship": "authored", "author": "ann"}),
            json!({"reviewer": "ann", "review": "team-review-requested"}),
            json!({"review": "maybe"}),
            json!({"author": ""}),
            json!({"author": (0..21).map(|i| format!("u{i}")).collect::<Vec<_>>().join(",")}),
            json!({"deferChecks": "yes"}),
        ] {
            assert!(f(bad.clone()).is_none(), "{bad}");
        }
    }

    #[test]
    fn search_items_keep_pull_requests_and_read_their_state() {
        let a = target("pa", "a", "b");
        let out = br#"{"total_count":3,"items":[
            {"number":1,"title":"t1","html_url":"u1","state":"closed","pull_request":{"merged_at":"2026-01-01T00:00:00Z"},"updated_at":"2026-01-02T00:00:00Z"},
            {"number":2,"title":"t2","html_url":"u2","state":"CLOSED","draft":true,"user":{"login":"ann"},"pull_request":{"merged_at":null}},
            {"number":3,"title":"an issue","html_url":"u3","state":"open"}]}"#;
        let (rows, total) = search_items(&[&a], out).unwrap();
        assert_eq!(total, 3);
        let rows = by_update(rows);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["state"], "merged");
        assert_eq!(
            rows[1],
            json!({"projectId":"pa","prNumber":2,"title":"t2","url":"u2","state":"closed","isDraft":true,"authorLogin":"ann","updatedAt":null,"checks":[],"checksStatus":"none","additions":null,"deletions":null,"headRefName":null})
        );
        for bad in [
            r#"{"total_count":1,"items":[{"number":1,"title":"t","html_url":"u","state":"open","pull_request":null}]}"#,
            r#"{"total_count":1,"items":[{"number":1,"title":"t","html_url":"u","state":"open","draft":null}]}"#,
        ] {
            assert!(search_items(&[&a], bad.as_bytes()).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_viewed_pull_request_carries_its_checks_and_filters() {
        let a = target("pa", "a", "b");
        let out = br#"{"number":7,"title":"t","url":"u","state":"OPEN","isDraft":false,"author":{"login":"Ann"},"mergedAt":null,"updatedAt":"2026-01-01T00:00:00Z",
            "statusCheckRollup":[{"__typename":"CheckRun","name":"ci","status":"COMPLETED","conclusion":"SUCCESS","startedAt":"0001-01-01T00:00:00Z","completedAt":"0001-01-01T00:00:00Z"}],
            "reviewDecision":"","reviewRequests":[{"slug":"core"}],"latestReviews":[{"author":{"login":"bo"},"state":"APPROVED"}],"additions":3,"deletions":1,"headRefName":"feat"}"#;
        let row = viewed(&a, out, Some(&["ann".into()]), false)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.value,
            json!({"projectId":"pa","prNumber":7,"title":"t","url":"u","state":"open","isDraft":false,"authorLogin":"Ann","updatedAt":"2026-01-01T00:00:00Z","checks":[{"name":"ci","status":"success","url":null}],"checksStatus":"success","additions":3,"deletions":1,"headRefName":"feat"})
        );
        assert!(matches!(
            viewed(&a, out, Some(&["bo".into()]), false),
            Some(None)
        ));
        assert!(matches!(viewed(&a, out, None, true), Some(None)));
        let bad =
            br#"{"number":7,"title":"t","url":"u","state":"OPEN","statusCheckRollup":[null]}"#;
        assert!(viewed(&a, bad, None, false).is_none());
    }
}
