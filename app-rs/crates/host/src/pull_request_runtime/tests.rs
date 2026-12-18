//! Ports of runtime/pull-requests/pull-requests.test.ts: the runtime against a migrated host
//! database, a fake `gh` and API, and fake git reads.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicUsize;

use serde_json::{Value, json};

use super::transport::{Api, Fake};
use super::*;
use crate::git::WorkspaceUpstream;

#[derive(Default)]
struct FakeGit {
    refs: Mutex<HashMap<PathBuf, WorkspaceRefs>>,
    gone: Mutex<HashSet<PathBuf>>,
    reads: AtomicUsize,
}

impl FakeGit {
    fn set(&self, worktree: &str, branch: &str, sha: &str, upstream: Option<(&str, &str, &str)>) {
        let refs = WorkspaceRefs {
            branch: Some(branch.into()),
            head_sha: Some(sha.into()),
            upstream: upstream.map(|(owner, name, branch)| WorkspaceUpstream {
                owner: owner.into(),
                name: name.into(),
                branch: branch.into(),
            }),
        };
        lock(&self.refs).insert(PathBuf::from(worktree), refs);
    }
}

impl Git for FakeGit {
    fn exists(&self, path: &Path) -> bool {
        !lock(&self.gone).iter().any(|gone| path.starts_with(gone))
    }

    fn refs(&self, worktree: PathBuf) -> BoxFuture<'static, anyhow::Result<WorkspaceRefs>> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        let refs = lock(&self.refs).get(&worktree).cloned();
        Box::pin(async move { refs.ok_or_else(|| anyhow::anyhow!("no refs")) })
    }

    fn origin_url(&self, _: PathBuf) -> BoxFuture<'static, Option<String>> {
        Box::pin(async { Some("git@github.com:acme/web.git".into()) })
    }

    fn default_branch(&self, _: PathBuf) -> BoxFuture<'static, Option<String>> {
        Box::pin(async { Some("main".into()) })
    }
}

struct Harness {
    _dir: tempfile::TempDir,
    db: PathBuf,
    github: Arc<Fake>,
    git: Arc<FakeGit>,
    runtime: Arc<Runtime>,
}

fn harness() -> Harness {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = dir.path().join("host.db");
    let migrations =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../app/packages/host-service/drizzle");
    crate::migrate::migrate(&db, &migrations, None, 1).expect("migrated");
    let path = db.to_string_lossy().into_owned();
    let ctx = Ctx::from_env(|key| (key == "HOST_DB_PATH").then(|| path.clone()));
    let github = Fake::new();
    let git = Arc::new(FakeGit::default());
    let runtime = Runtime::new(ctx, github.clone(), git.clone());
    let h = Harness {
        _dir: dir,
        db,
        github,
        git,
        runtime,
    };
    h.sql(
        "insert into projects (id, repo_path, created_at, repo_provider, repo_owner, repo_name, \
         repo_url, remote_name) values ('p1', '/repo', 1, 'github', 'acme', 'web', \
         'https://github.com/acme/web', 'origin')",
    );
    h
}

impl Harness {
    fn conn(&self) -> Connection {
        crate::db::open_read_write(&self.db).expect("open")
    }

    fn sql(&self, sql: &str) {
        self.conn().execute_batch(sql).expect(sql);
    }

    /// A workspace in project `p1` on `branch`, tracking `acme/web` `branch` when `upstream`.
    fn workspace(&self, id: &str, branch: &str, upstream: Option<(&str, &str, &str)>) {
        let (owner, repo, tracked) =
            upstream.map_or((None, None, None), |(o, r, b)| (Some(o), Some(r), Some(b)));
        self.conn()
            .execute(
                "insert into workspaces (id, project_id, worktree_path, branch, created_at, \
                 head_sha, upstream_owner, upstream_repo, upstream_branch) \
                 values (?1, 'p1', ?2, ?3, 1, ?4, ?5, ?6, ?7)",
                params![
                    id,
                    format!("/w/{id}"),
                    branch,
                    format!("sha-{id}"),
                    owner,
                    repo,
                    tracked
                ],
            )
            .expect("workspace");
        self.git
            .set(&format!("/w/{id}"), branch, &format!("sha-{id}"), upstream);
    }

    fn link_of(&self, workspace: &str) -> Option<i64> {
        self.conn()
            .query_row(
                "select pr.pr_number from workspaces w left join pull_requests pr \
                 on w.pull_request_id = pr.id where w.id = ?1",
                [workspace],
                |r| r.get(0),
            )
            .expect("workspace row")
    }

    fn pull_request(&self, number: i64) -> Value {
        self.conn()
            .query_row(
                "select state, review_decision, checks_status, checks_json, merged_at, head_sha, \
                 title from pull_requests where pr_number = ?1",
                [number],
                |r| {
                    Ok(json!({
                        "state": r.get::<_, String>(0)?,
                        "review": r.get::<_, Option<String>>(1)?,
                        "checksStatus": r.get::<_, String>(2)?,
                        "checks": serde_json::from_str::<Value>(&r.get::<_, String>(3)?).unwrap_or(Value::Null),
                        "mergedAt": r.get::<_, Option<i64>>(4)?,
                        "headSha": r.get::<_, String>(5)?,
                        "title": r.get::<_, String>(6)?,
                    }))
                },
            )
            .unwrap_or(Value::Null)
    }

    fn history(&self, workspace: &str) -> Vec<i64> {
        let conn = self.conn();
        let mut statement = conn
            .prepare(
                "select pr.pr_number from workspace_pull_requests wpr join pull_requests pr \
                 on wpr.pull_request_id = pr.id where wpr.workspace_id = ?1 order by pr.pr_number",
            )
            .expect("prepare");
        statement
            .query_map([workspace], |r| r.get(0))
            .expect("query")
            .collect::<rusqlite::Result<_>>()
            .expect("rows")
    }

    /// A pull request row of acme/web.
    fn seed_pr(
        &self,
        id: &str,
        number: i64,
        branch: &str,
        sha: &str,
        state: &str,
        merged_at: Option<i64>,
    ) {
        self.conn()
            .execute(
                "insert into pull_requests (id, project_id, repo_provider, repo_owner, repo_name, \
                 pr_number, url, title, state, is_draft, head_branch, head_sha, review_decision, \
                 checks_status, checks_json, merged_at, last_fetched_at, created_at, updated_at) \
                 values (?1, 'p1', 'github', 'acme', 'web', ?2, 'u', 'old', ?3, 0, ?4, ?5, \
                 'approved', 'success', '[{\"name\":\"ci\",\"status\":\"success\",\"url\":null}]', \
                 ?6, 1, 1, 1)",
                params![id, number, state, branch, sha, merged_at],
            )
            .expect("pull request");
    }

    fn link(&self, workspace: &str, pull_request: &str) {
        self.conn()
            .execute(
                "update workspaces set pull_request_id = ?2 where id = ?1",
                params![workspace, pull_request],
            )
            .expect("link");
    }

    /// The workspace moved to `branch`, pushed to acme/web.
    fn move_to(&self, workspace: &str, branch: &str, sha: &str) {
        self.conn()
            .execute(
                "update workspaces set branch = ?2, head_sha = ?3, upstream_branch = ?2 where id = ?1",
                params![workspace, branch, sha],
            )
            .expect("move");
        self.git.set(
            &format!("/w/{workspace}"),
            branch,
            sha,
            Some(("acme", "web", branch)),
        );
    }

    fn merged_at(&self, number: i64) -> Option<i64> {
        self.pull_request(number)["mergedAt"].as_i64()
    }

    async fn refresh(&self, workspace: &str) {
        self.runtime
            .refresh_by_workspaces(vec![workspace.into()])
            .await;
    }

    async fn sweep(&self) {
        self.runtime.refresh_eligible_projects().await;
    }

    fn gh(&self, args: &[&str], body: Value) {
        self.github.answer_gh(args, Ok(body.to_string()));
    }

    fn gh_fails(&self, args: &[&str], failure: Failure) {
        self.github.answer_gh(args, Err(failure));
    }

    /// The head lookup of `owner:branch` on acme/web answers these pull requests.
    fn heads(&self, owner: &str, branch: &str, prs: Value) {
        let head = format!("head={owner}:{branch}");
        self.gh(&head_args(&head), prs);
    }

    /// Reviews, checks and merge queue of a pull request.
    fn details(&self, number: i64, sha: &str, reviews: Value, runs: Value, queued: bool) {
        self.gh(&reviews_args(number), reviews);
        self.gh(
            &checks_args(sha, "check-runs"),
            json!({ "check_runs": runs }),
        );
        self.gh(&checks_args(sha, "statuses"), json!([]));
        let entry = if queued {
            json!({"id": "q"})
        } else {
            Value::Null
        };
        self.gh(
            &queue_args(number),
            json!({"data": {"repository": {"pullRequest": {"mergeQueueEntry": entry}}}}),
        );
    }
}

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn head_args(head: &str) -> Vec<&'static str> {
    vec![
        "api",
        "--method",
        "GET",
        "repos/acme/web/pulls",
        "-f",
        "state=all",
        "-f",
        leak(head.into()),
        "-f",
        "sort=updated",
        "-f",
        "direction=desc",
        "-f",
        "per_page=10",
    ]
}

fn reviews_args(number: i64) -> Vec<&'static str> {
    vec![
        "api",
        "--method",
        "GET",
        leak(format!("repos/acme/web/pulls/{number}/reviews")),
        "-f",
        "per_page=100",
    ]
}

fn checks_args(sha: &str, kind: &str) -> Vec<&'static str> {
    vec![
        "api",
        "--method",
        "GET",
        leak(format!("repos/acme/web/commits/{sha}/{kind}")),
        "-f",
        "per_page=100",
    ]
}

fn queue_args(number: i64) -> Vec<&'static str> {
    vec![
        "api",
        "graphql",
        "-f",
        leak(format!(
            "query={}",
            "query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){pullRequest(number:$number){mergeQueueEntry{id}}}}"
        )),
        "-f",
        "owner=acme",
        "-f",
        "name=web",
        "-F",
        leak(format!("number={number}")),
    ]
}

fn open_args() -> Vec<&'static str> {
    vec![
        "api",
        "--method",
        "GET",
        "repos/acme/web/pulls",
        "-f",
        "state=open",
        "-f",
        "sort=updated",
        "-f",
        "direction=desc",
        "-f",
        "per_page=100",
        "--jq",
        super::query::OPEN_PULL_REQUESTS_JQ,
    ]
}

fn number_args(number: i64) -> Vec<&'static str> {
    vec![
        "api",
        "--method",
        "GET",
        leak(format!("repos/acme/web/pulls/{number}")),
    ]
}

/// A REST pull request of acme/web (or `owner`'s fork) on `branch`.
fn pr(number: i64, branch: &str, sha: &str, state: &str, merged_at: Option<&str>) -> Value {
    pr_from("acme", number, branch, sha, state, merged_at)
}

fn pr_from(
    owner: &str,
    number: i64,
    branch: &str,
    sha: &str,
    state: &str,
    merged_at: Option<&str>,
) -> Value {
    json!({
        "number": number, "title": format!("PR {number}"),
        "html_url": format!("https://github.com/acme/web/pull/{number}"),
        "state": state, "merged_at": merged_at, "draft": false,
        "updated_at": "2026-01-01T00:00:00Z",
        "head": {"ref": branch, "sha": sha, "repo": {"name": "web", "owner": {"login": owner}}},
        "base": {"repo": {"full_name": "acme/web"}}
    })
}

fn green(name: &str) -> Value {
    json!({"name": name, "status": "completed", "conclusion": "success", "details_url": "u",
           "completed_at": "2026-01-01T00:00:00Z"})
}

fn unreachable() -> Failure {
    Failure {
        exit_code: Some(1),
        stderr: Some("error connecting to api.github.com\ncheck your internet connection".into()),
        ..Failure::other("Command failed: gh api")
    }
}

fn http(status: u16, message: &str) -> Failure {
    Failure {
        exit_code: Some(1),
        stderr: Some(format!("gh: {message} (HTTP {status})")),
        ..Failure::other("Command failed: gh api")
    }
}

#[tokio::test]
async fn a_sweep_links_a_branch_to_its_pull_request_with_review_and_checks() {
    let h = harness();
    h.workspace("w1", "feat", Some(("acme", "web", "feat")));
    h.heads("acme", "feat", json!([pr(7, "feat", "s7", "open", None)]));
    let approved = json!([{"user": {"login": "ann"}, "state": "APPROVED", "submitted_at": "2026-01-01T00:00:00Z"}]);
    h.details(7, "s7", approved, json!([green("ci")]), false);
    h.sweep().await;
    assert_eq!(h.link_of("w1"), Some(7));
    assert_eq!(
        h.pull_request(7),
        json!({"state": "open", "review": "approved", "checksStatus": "success",
               "checks": [{"name": "ci", "status": "success", "url": "u"}],
               "mergedAt": null, "headSha": "s7", "title": "PR 7"})
    );
    assert_eq!(h.history("w1"), vec![7]);
    let snapshot = h
        .runtime
        .pull_requests_by_workspaces(vec!["w1".into()])
        .await;
    let snapshot = snapshot.expect("read");
    assert_eq!(snapshot[0]["pullRequest"]["number"], json!(7));
    assert_eq!(
        snapshot[0]["pullRequest"]["reviewDecision"],
        json!("approved")
    );
    assert!(
        snapshot[0]["lastFetchedAt"]
            .as_str()
            .is_some_and(|t| t.ends_with('Z'))
    );
    assert_eq!(h.runtime.github_status(), None);
}

#[tokio::test]
async fn a_queued_pull_request_is_stored_as_queued() {
    let h = harness();
    h.workspace("w1", "feat", Some(("acme", "web", "feat")));
    h.heads("acme", "feat", json!([pr(7, "feat", "s7", "open", None)]));
    h.details(7, "s7", json!([]), json!([]), true);
    h.sweep().await;
    assert_eq!(h.pull_request(7)["state"], json!("queued"));
    assert_eq!(h.pull_request(7)["review"], json!("pending"));
    assert_eq!(h.pull_request(7)["checksStatus"], json!("none"));
}

const MERGED_AT: i64 = 1_777_629_600_000; // 2026-05-01T10:00:00Z

/// A merged (or closed) pull request 42 on `fix` behind workspace `ws`.
fn closed_pull_request(merged_at: Option<&str>) -> Harness {
    let h = harness();
    h.workspace("ws", "fix", Some(("acme", "web", "fix")));
    h.heads(
        "acme",
        "fix",
        json!([pr(42, "fix", "abc", "closed", merged_at)]),
    );
    h.details(42, "abc", json!([]), json!([]), false);
    h
}

#[tokio::test]
async fn a_merge_seen_days_later_takes_githubs_merge_time() {
    let h = closed_pull_request(Some("2026-05-01T10:00:00Z"));
    h.refresh("ws").await;
    assert_eq!(h.pull_request(42)["state"], json!("merged"));
    assert_eq!(h.merged_at(42), Some(MERGED_AT));

    // An open row that merged, and a row stamped at observation time, both take it too.
    for stored in [None, Some(5)] {
        let h = closed_pull_request(Some("2026-05-01T10:00:00Z"));
        h.seed_pr(
            "pr-existing",
            42,
            "fix",
            "abc",
            if stored.is_some() { "merged" } else { "open" },
            stored,
        );
        h.link("ws", "pr-existing");
        h.refresh("ws").await;
        assert_eq!(h.merged_at(42), Some(MERGED_AT));
    }
}

#[tokio::test]
async fn an_unreadable_merge_time_keeps_the_stored_one_or_the_time_it_was_seen() {
    let h = closed_pull_request(Some("not-a-date"));
    h.seed_pr("pr-existing", 42, "fix", "abc", "merged", Some(777));
    h.link("ws", "pr-existing");
    h.refresh("ws").await;
    assert_eq!(h.merged_at(42), Some(777));

    let h = closed_pull_request(Some("not-a-date"));
    let before = h.runtime.clock.now();
    h.refresh("ws").await;
    assert_eq!(h.pull_request(42)["state"], json!("merged"));
    assert!(
        h.merged_at(42)
            .is_some_and(|m| m >= before && m <= h.runtime.clock.now())
    );

    let h = closed_pull_request(None);
    h.refresh("ws").await;
    assert_eq!(h.pull_request(42)["state"], json!("closed"));
    assert_eq!(h.merged_at(42), None);
}

fn checkout(
    number: i64,
    sha: &str,
    fork: Option<(Option<&str>, Option<&str>)>,
) -> CheckoutPullRequest {
    CheckoutPullRequest {
        number,
        url: format!("https://github.com/acme/web/pull/{number}"),
        title: format!("PR {number}"),
        state: "open".into(),
        is_draft: false,
        merged_at: None,
        head_ref_name: "feature".into(),
        head_ref_oid: sha.into(),
        head_repository_owner: fork.and_then(|f| f.0).map(str::to_owned),
        head_repository_name: fork.and_then(|f| f.1).map(str::to_owned),
        is_cross_repository: fork.is_some(),
    }
}

fn upstream_of(h: &Harness, workspace: &str) -> Value {
    h.conn()
        .query_row(
            "select upstream_owner, upstream_repo, upstream_branch, head_sha, suppressed_pull_request_id \
             from workspaces where id = ?1",
            [workspace],
            |r| {
                Ok(json!([r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?,
                          r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?,
                          r.get::<_, Option<String>>(4)?]))
            },
        )
        .expect("workspace")
}

#[tokio::test]
async fn a_checkout_links_its_pull_request_and_records_the_forks_upstream() {
    let h = harness();
    h.workspace("ws", "feature", None);
    let id = h
        .runtime
        .link_checkout(
            "ws".into(),
            "p1".into(),
            checkout(9, "fsha", Some((Some(" fork "), Some("web")))),
        )
        .await;
    assert!(id.is_some());
    assert_eq!(h.link_of("ws"), Some(9));
    assert_eq!(
        upstream_of(&h, "ws"),
        json!(["fork", "web", "feature", "fsha", null])
    );
    assert_eq!(h.history("ws"), vec![9]);
    assert_eq!(h.pull_request(9)["state"], json!("open"));
    assert_eq!(h.pull_request(9)["checksStatus"], json!("none"));
}

#[tokio::test]
async fn a_checkout_from_a_deleted_fork_keeps_its_link_while_head_matches() {
    let h = harness();
    h.workspace("ws", "feature", None);
    h.runtime
        .link_checkout(
            "ws".into(),
            "p1".into(),
            checkout(9, "sha-ws", Some((None, None))),
        )
        .await;
    assert_eq!(
        upstream_of(&h, "ws"),
        json!([null, null, null, "sha-ws", null])
    );
    h.sweep().await;
    assert_eq!(h.link_of("ws"), Some(9));
    // HEAD moved on: the link without an upstream goes.
    h.git.set("/w/ws", "feature", "other", None);
    h.refresh("ws").await;
    assert_eq!(h.link_of("ws"), None);
    assert_eq!(h.history("ws"), vec![9]);
}

#[tokio::test]
async fn a_checkout_takes_the_callers_merge_time_else_keeps_or_stamps_one() {
    let h = harness();
    h.workspace("ws", "feature", None);
    let mut merged = checkout(9, "s", None);
    merged.state = "merged".into();
    merged.merged_at = Some("2026-05-01T10:00:00Z".into());
    h.runtime
        .link_checkout("ws".into(), "p1".into(), merged.clone())
        .await;
    assert_eq!(h.merged_at(9), Some(MERGED_AT));

    merged.merged_at = None;
    h.runtime
        .link_checkout("ws".into(), "p1".into(), merged.clone())
        .await;
    assert_eq!(h.merged_at(9), Some(MERGED_AT));

    let h = harness();
    h.workspace("ws", "feature", None);
    let before = h.runtime.clock.now();
    h.runtime
        .link_checkout("ws".into(), "p1".into(), merged)
        .await;
    assert!(h.merged_at(9).is_some_and(|m| m >= before));
}

#[tokio::test]
async fn an_unlinked_pull_request_stays_unlinked_but_another_one_links() {
    let h = harness();
    h.workspace("ws", "feat", Some(("acme", "web", "feat")));
    h.heads("acme", "feat", json!([pr(7, "feat", "s7", "open", None)]));
    h.details(7, "s7", json!([]), json!([]), false);
    h.sweep().await;
    assert_eq!(h.link_of("ws"), Some(7));
    h.runtime.unlink("ws".into()).await;
    assert_eq!(h.link_of("ws"), None);
    h.refresh("ws").await;
    assert_eq!(h.link_of("ws"), None);

    h.heads("acme", "feat", json!([pr(8, "feat", "s8", "open", None)]));
    h.details(8, "s8", json!([]), json!([]), false);
    h.refresh("ws").await;
    assert_eq!(h.link_of("ws"), Some(8));

    // An explicit checkout of the suppressed one clears the suppression.
    h.runtime.unlink("ws".into()).await;
    h.runtime
        .link_checkout("ws".into(), "p1".into(), checkout(8, "s8", None))
        .await;
    assert_eq!(upstream_of(&h, "ws")[4], Value::Null);
    assert_eq!(h.link_of("ws"), Some(8));
}

#[tokio::test]
async fn failed_lookups_keep_what_is_known() {
    // Review and checks stay when their lookup fails.
    let h = harness();
    h.workspace("ws", "feat", Some(("acme", "web", "feat")));
    h.seed_pr("pr7", 7, "feat", "s7", "open", None);
    h.link("ws", "pr7");
    h.heads("acme", "feat", json!([pr(7, "feat", "s7", "open", None)]));
    h.gh_fails(&reviews_args(7), http(502, "Server Error"));
    h.sweep().await;
    let row = h.pull_request(7);
    assert_eq!(
        (row["review"].clone(), row["checksStatus"].clone()),
        (json!("approved"), json!("success"))
    );
    assert_eq!(row["title"], json!("PR 7"));
    assert_eq!(h.link_of("ws"), Some(7));

    // The link stays when the head lookup fails, through gh and the API.
    let h = harness();
    h.workspace("ws", "feat", Some(("acme", "web", "feat")));
    h.seed_pr("pr7", 7, "feat", "s7", "open", None);
    h.link("ws", "pr7");
    h.gh_fails(&head_args("head=acme:feat"), http(502, "Server Error"));
    h.sweep().await;
    assert_eq!(h.link_of("ws"), Some(7));
    assert_eq!(h.runtime.github_status(), None);
}

#[tokio::test]
async fn a_branch_whose_case_drifted_links_through_the_open_sweep() {
    let h = harness();
    h.workspace("ws", "Feat", Some(("acme", "web", "Feat")));
    h.heads("acme", "Feat", json!([]));
    h.gh(&open_args(), json!([pr(5, "feat", "s5", "open", None)]));
    h.details(5, "s5", json!([]), json!([]), false);
    h.sweep().await;
    assert_eq!(h.link_of("ws"), Some(5));

    // A failed sweep keeps the link.
    let h = harness();
    h.workspace("ws", "Feat", Some(("acme", "web", "Feat")));
    h.seed_pr("pr5", 5, "feat", "s5", "open", None);
    h.link("ws", "pr5");
    h.heads("acme", "Feat", json!([]));
    h.gh_fails(&open_args(), http(502, "Server Error"));
    h.sweep().await;
    assert_eq!(h.link_of("ws"), Some(5));
}

#[tokio::test]
async fn distinct_case_variant_branches_link_to_their_own_pull_requests() {
    let h = harness();
    h.workspace("lower", "feat", Some(("acme", "web", "feat")));
    h.workspace("upper", "Feat", Some(("acme", "web", "Feat")));
    h.heads("acme", "feat", json!([pr(1, "feat", "s1", "open", None)]));
    h.heads("acme", "Feat", json!([pr(2, "Feat", "s2", "open", None)]));
    h.details(1, "s1", json!([]), json!([]), false);
    h.details(2, "s2", json!([]), json!([]), false);
    h.sweep().await;
    assert_eq!((h.link_of("lower"), h.link_of("upper")), (Some(1), Some(2)));
    h.sweep().await;
    assert_eq!((h.link_of("lower"), h.link_of("upper")), (Some(1), Some(2)));
}

#[tokio::test]
async fn an_unreachable_github_holds_every_lookup_until_a_probe_gets_through() {
    let h = harness();
    h.workspace("ws", "feat", Some(("acme", "web", "feat")));
    h.seed_pr("pr7", 7, "feat", "s7", "open", None);
    h.link("ws", "pr7");
    h.gh_fails(&head_args("head=acme:feat"), unreachable());
    h.sweep().await;
    // No API fallback for a transport failure: it would hang the same way.
    let calls = h.github.take_calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(
        h.runtime.github_status().map(|s| s["reason"].clone()),
        Some(json!("unreachable"))
    );
    assert_eq!(h.link_of("ws"), Some(7));

    // While held, a sweep asks GitHub nothing.
    h.runtime.clock.advance(61_000 - 1_000);
    h.sweep().await;
    assert!(h.github.take_calls().is_empty());

    // An explicit refresh goes through, and its success reopens the gate.
    h.heads("acme", "feat", json!([pr(7, "feat", "s7", "open", None)]));
    h.details(7, "s7", json!([]), json!([]), false);
    h.refresh("ws").await;
    assert_eq!(h.runtime.github_status(), None);
    assert_eq!(h.pull_request(7)["title"], json!("PR 7"));
}

#[tokio::test]
async fn concurrent_failures_of_one_outage_open_one_hold() {
    let h = harness();
    for (id, branch) in [("a", "one"), ("b", "two"), ("c", "three")] {
        h.workspace(id, branch, Some(("acme", "web", branch)));
        h.gh_fails(&head_args(&format!("head=acme:{branch}")), unreachable());
    }
    h.sweep().await;
    let status = h.runtime.github_status().expect("held");
    assert_eq!(
        status["until"]
            .as_i64()
            .zip(status["since"].as_i64())
            .map(|(u, s)| u - s),
        Some(60_000)
    );
}

#[tokio::test]
async fn gh_failing_while_github_answers_falls_back_to_the_api() {
    let h = harness();
    h.workspace("ws", "feat", Some(("acme", "web", "feat")));
    h.gh_fails(&head_args("head=acme:feat"), http(502, "Server Error"));
    let query = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    };
    h.github.answer_api(
        Api::Get {
            path: "/repos/acme/web/pulls".into(),
            query: query(&[
                ("state", "all"),
                ("head", "acme:feat"),
                ("sort", "updated"),
                ("direction", "desc"),
                ("per_page", "10"),
            ]),
        },
        Ok(json!([pr(7, "feat", "s7", "open", None)])),
    );
    h.details(7, "s7", json!([]), json!([]), false);
    h.sweep().await;
    assert_eq!(h.link_of("ws"), Some(7));

    // When the API fails too for want of a credential, that is a hold.
    let h = harness();
    h.workspace("ws", "feat", Some(("acme", "web", "feat")));
    h.gh_fails(&head_args("head=acme:feat"), http(401, "Bad credentials"));
    h.github.answer_api(
        Api::Get {
            path: "/repos/acme/web/pulls".into(),
            query: query(&[
                ("state", "all"),
                ("head", "acme:feat"),
                ("sort", "updated"),
                ("direction", "desc"),
                ("per_page", "10"),
            ]),
        },
        Err(Failure {
            no_token: true,
            ..Failure::other("No GitHub credential found")
        }),
    );
    h.sweep().await;
    assert_eq!(
        h.runtime.github_status().map(|s| s["reason"].clone()),
        Some(json!("auth"))
    );
}

#[tokio::test]
async fn a_rate_limit_holds_until_the_reset_and_keeps_the_links() {
    let h = harness();
    h.workspace("ws", "feat", Some(("acme", "web", "feat")));
    h.seed_pr("pr7", 7, "feat", "s7", "open", None);
    h.link("ws", "pr7");
    let reset = (h.runtime.clock.now() / 1000 + 600).to_string();
    let limited = Failure {
        status: Some(403),
        rate_limit_reset: Some(reset.into()),
        ..Failure::other("API rate limit exceeded for user ID 1.")
    };
    h.gh_fails(
        &head_args("head=acme:feat"),
        http(403, "API rate limit exceeded"),
    );
    let query = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    };
    h.github.answer_api(
        Api::Get {
            path: "/repos/acme/web/pulls".into(),
            query: query(&[
                ("state", "all"),
                ("head", "acme:feat"),
                ("sort", "updated"),
                ("direction", "desc"),
                ("per_page", "10"),
            ]),
        },
        Err(limited),
    );
    h.sweep().await;
    let status = h.runtime.github_status().expect("held");
    assert_eq!(status["reason"], json!("rate-limited"));
    let held_for = status["until"].as_i64().unwrap_or(0) - status["since"].as_i64().unwrap_or(0);
    assert!((600_000..=605_000).contains(&held_for), "{held_for}");
    assert_eq!(h.link_of("ws"), Some(7));
    h.github.take_calls();
    h.sweep().await;
    assert!(h.github.take_calls().is_empty());

    // The first sweep after the hold fetches instead of serving the held rejection.
    h.runtime.clock.advance(606_000);
    h.heads("acme", "feat", json!([pr(7, "feat", "s7", "open", None)]));
    h.details(7, "s7", json!([]), json!([]), false);
    h.sweep().await;
    assert_eq!(h.runtime.github_status(), None);
    assert_eq!(h.pull_request(7)["title"], json!("PR 7"));
}

#[tokio::test]
async fn failed_sweeps_back_off_and_reset_on_success() {
    let h = harness();
    h.workspace("ws", "Feat", Some(("acme", "web", "Feat")));
    h.heads("acme", "Feat", json!([]));
    h.gh_fails(&open_args(), http(502, "Server Error"));
    let sweeps = |calls: Vec<String>| calls.iter().filter(|c| c.contains("state=open")).count();
    h.sweep().await;
    assert_eq!(sweeps(h.github.take_calls()), 1);
    // Every lookup rides its cache for a minute; a failed one for two after one failure.
    h.runtime.clock.advance(61_000);
    h.sweep().await;
    assert_eq!(sweeps(h.github.take_calls()), 0);
    h.runtime.clock.advance(60_000);
    h.sweep().await;
    assert_eq!(sweeps(h.github.take_calls()), 1);
    h.gh(&open_args(), json!([]));
    h.runtime.clock.advance(240_001);
    h.sweep().await;
    assert_eq!(sweeps(h.github.take_calls()), 1);
    h.runtime.clock.advance(60_001);
    h.sweep().await;
    assert_eq!(sweeps(h.github.take_calls()), 1);
}

#[tokio::test]
async fn the_default_branch_guard() {
    let h = harness();
    // Branched off origin/main and never pushed: no key, so a head=main pull request is not its own.
    h.workspace("off-main", "feat", Some(("acme", "web", "main")));
    h.seed_pr("pr-sync", 1522, "main", "main-sha", "open", None);
    h.link("off-main", "pr-sync");
    // The default branch's own workspace links it.
    h.workspace("main", "main", Some(("acme", "web", "main")));
    h.heads(
        "acme",
        "main",
        json!([pr(1522, "main", "main-sha", "open", None)]),
    );
    h.details(1522, "main-sha", json!([]), json!([]), false);
    h.sweep().await;
    assert_eq!(h.link_of("off-main"), None);
    assert_eq!(h.link_of("main"), Some(1522));

    // Once merged, it is a past promotion: unlinked. It stays in the history, as it was linked
    // while open; one linked only after it merged goes.
    h.heads(
        "acme",
        "main",
        json!([pr(
            1522,
            "main",
            "main-sha",
            "closed",
            Some("2099-01-01T00:00:00Z")
        )]),
    );
    h.runtime.clock.advance(61_000);
    h.sweep().await;
    assert_eq!(h.link_of("main"), None);
    assert_eq!(h.history("main"), vec![1522]);
    h.sql(
        "update workspace_pull_requests set linked_at = 4070908800001 where workspace_id = 'main'",
    );
    h.runtime.clock.advance(61_000);
    h.sweep().await;
    assert!(h.history("main").is_empty());
}

#[tokio::test]
async fn a_fork_branch_named_main_still_links() {
    let h = harness();
    h.workspace("fork", "main", Some(("someone", "web", "main")));
    h.heads(
        "someone",
        "main",
        json!([pr_from("someone", 3, "main", "f3", "open", None)]),
    );
    h.details(3, "f3", json!([]), json!([]), false);
    h.sweep().await;
    assert_eq!(h.link_of("fork"), Some(3));
}

#[tokio::test]
async fn a_missing_worktree_runs_no_git_until_it_is_back() {
    let h = harness();
    h.workspace("ws", "feat", Some(("acme", "web", "feat")));
    lock(&h.git.gone).insert(PathBuf::from("/w/ws"));
    h.runtime.sync_workspace_branches().await;
    h.runtime.sync_workspace_branches().await;
    assert_eq!(h.git.reads.load(Ordering::Relaxed), 0);
    assert!(lock(&h.runtime.missing).contains_key("ws"));
    assert!(lock(&h.runtime.probe).is_some());
    lock(&h.git.gone).clear();
    h.heads("acme", "feat", json!([]));
    h.gh(&open_args(), json!([]));
    h.runtime.sync_workspace_branches().await;
    assert_eq!(h.git.reads.load(Ordering::Relaxed), 1);
    assert!(lock(&h.runtime.missing).is_empty());
    assert!(lock(&h.runtime.probe).is_none());
}

#[tokio::test]
async fn history_follows_past_pull_requests_by_number() {
    let h = harness();
    h.workspace("ws", "branch-a", Some(("acme", "web", "branch-a")));
    h.heads(
        "acme",
        "branch-a",
        json!([pr(101, "branch-a", "sa", "open", None)]),
    );
    h.details(101, "sa", json!([]), json!([green("ci")]), false);
    h.refresh("ws").await;
    h.move_to("ws", "branch-b", "sb");
    h.heads(
        "acme",
        "branch-b",
        json!([pr(102, "branch-b", "sb", "open", None)]),
    );
    h.details(102, "sb", json!([]), json!([]), false);
    // 101 closed after the workspace moved on, with a new head commit.
    h.gh(
        &number_args(101),
        pr(101, "branch-a", "sa2", "closed", None),
    );
    h.refresh("ws").await;
    assert_eq!(h.history("ws"), vec![101, 102]);
    assert_eq!(h.link_of("ws"), Some(102));
    let past = h.pull_request(101);
    assert_eq!(
        (
            past["state"].clone(),
            past["checksStatus"].clone(),
            past["checks"].clone()
        ),
        (json!("closed"), json!("none"), json!([]))
    );
    // Closed: it is not looked up again.
    h.github.take_calls();
    h.refresh("ws").await;
    assert!(
        !h.github
            .take_calls()
            .iter()
            .any(|c| c.ends_with("pulls/101"))
    );
}

#[tokio::test]
async fn a_past_pull_request_that_left_the_merge_queue_shows_as_open() {
    let h = harness();
    h.workspace("ws", "branch-b", Some(("acme", "web", "branch-b")));
    h.seed_pr("pr101", 101, "branch-a", "sa", "queued", None);
    h.sql("insert into workspace_pull_requests values ('ws', 'pr101', 1)");
    h.heads("acme", "branch-b", json!([]));
    h.gh(&open_args(), json!([]));
    h.gh(&number_args(101), pr(101, "branch-a", "sa", "open", None));
    h.sweep().await;
    let past = h.pull_request(101);
    assert_eq!(
        (past["state"].clone(), past["checksStatus"].clone()),
        (json!("open"), json!("success"))
    );
}

#[tokio::test]
async fn details_ride_the_cache_per_head_and_a_push_fetches_them_at_once() {
    let h = harness();
    h.workspace("ws", "feat", Some(("acme", "web", "feat")));
    h.heads("acme", "feat", json!([pr(7, "feat", "s7", "open", None)]));
    h.details(7, "s7", json!([]), json!([]), false);
    h.refresh("ws").await;
    assert_eq!(h.github.take_calls().len(), 5);
    h.runtime.clock.advance(61_000);
    h.sweep().await;
    // The head lookup's minute is up; the details' fingerprint is the same and their minute too,
    // so both go again.
    let calls = h.github.take_calls();
    assert!(
        calls.iter().any(|c| c.contains("head=acme:feat")),
        "{calls:?}"
    );
    h.sweep().await;
    assert!(h.github.take_calls().is_empty());

    h.heads("acme", "feat", json!([pr(7, "feat", "s8", "open", None)]));
    h.details(7, "s8", json!([]), json!([green("ci")]), false);
    h.refresh("ws").await;
    let calls = h.github.take_calls();
    assert!(
        calls.iter().any(|c| c.contains("commits/s8/check-runs")),
        "{calls:?}"
    );
    assert_eq!(h.pull_request(7)["checksStatus"], json!("success"));
    assert_eq!(lock(&h.runtime.details).len(), 1);
}

#[tokio::test]
async fn a_single_workspaces_refresh_fetches_only_its_own_ref() {
    let h = harness();
    h.workspace("a", "one", Some(("acme", "web", "one")));
    h.workspace("b", "two", Some(("acme", "web", "two")));
    h.seed_pr("pr2", 2, "two", "s2", "open", None);
    h.link("b", "pr2");
    h.heads("acme", "one", json!([pr(1, "one", "s1", "open", None)]));
    h.details(1, "s1", json!([]), json!([]), false);
    h.refresh("a").await;
    let calls = h.github.take_calls();
    assert!(
        !calls.iter().any(|c| c.contains("head=acme:two")),
        "{calls:?}"
    );
    assert_eq!((h.link_of("a"), h.link_of("b")), (Some(1), Some(2)));
}

#[tokio::test]
async fn a_created_workspace_is_synced_at_once() {
    let h = harness();
    h.conn()
        .execute(
            "insert into workspaces (id, project_id, worktree_path, branch, created_at) \
             values ('new', 'p1', '/w/new', 'feat', 1)",
            [],
        )
        .expect("workspace");
    h.git
        .set("/w/new", "feat", "sn", Some(("acme", "web", "feat")));
    h.heads("acme", "feat", json!([pr(4, "feat", "sn", "open", None)]));
    h.details(4, "sn", json!([]), json!([]), false);
    h.runtime.created("new");
    for _ in 0..100 {
        if h.link_of("new").is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(h.link_of("new"), Some(4));
}

/// What the original's runtime heard from its git watcher and event bus now comes through the
/// bridge, even when the original is not reached.
#[tokio::test]
async fn the_bridge_hands_git_changes_and_new_workspaces_to_the_runtime() {
    use crate::bridge::{Bridge, Message, WorkspaceChange};
    let h = harness();
    h.workspace("moved", "old", None);
    h.git
        .set("/w/moved", "feat", "sm", Some(("acme", "web", "feat")));
    h.heads("acme", "feat", json!([pr(5, "feat", "sm", "open", None)]));
    h.details(5, "sm", json!([]), json!([]), false);
    // A new worktree's row has no upstream yet.
    h.workspace("new", "next", None);
    h.git
        .set("/w/new", "next", "sn", Some(("acme", "web", "next")));
    h.heads("acme", "next", json!([pr(6, "next", "sn", "open", None)]));
    h.details(6, "sn", json!([]), json!([]), false);
    let bridge = Bridge::new("http://127.0.0.1:1", "s".into(), reqwest::Client::new());
    bridge.hand_pull_requests_to(&h.runtime);
    let sent = bridge
        .publish(&[
            Message::GitChanged {
                workspace_id: "moved".into(),
                paths: None,
            },
            Message::Workspace {
                workspace_id: "new".into(),
                change: WorkspaceChange::Created,
            },
        ])
        .await;
    assert!(sent.is_err(), "nothing listens on port 1");
    for _ in 0..200 {
        if h.link_of("moved").is_some() && h.link_of("new").is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!((h.link_of("moved"), h.link_of("new")), (Some(5), Some(6)));
}

#[tokio::test]
async fn sessions_archived_workspaces_and_plain_folders_are_left_alone() {
    let h = harness();
    h.conn()
        .execute_batch(
            "insert into workspaces (id, project_id, worktree_path, branch, created_at, archived_at) \
             values ('old', 'p1', '/w/old', 'feat', 1, 5);
             insert into workspaces (id, project_id, worktree_path, branch, created_at) \
             values ('plain', 'p1', '/w/plain', null, 1);",
        )
        .expect("workspaces");
    h.git.set("/w/old", "moved", "x", None);
    lock(&h.git.gone).insert(PathBuf::from("/w/plain/.git"));
    h.runtime.sync_workspace_branches().await;
    h.refresh("old").await;
    assert_eq!(h.git.reads.load(Ordering::Relaxed), 0);
    assert!(h.github.take_calls().is_empty());
}

/// One row as JSON, its columns by name.
fn rows(conn: &Connection, sql: &str) -> Value {
    let mut statement = conn.prepare(sql).expect(sql);
    let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
    let rows = statement
        .query_map([], |row| {
            let mut object = serde_json::Map::new();
            for (i, name) in names.iter().enumerate() {
                let value = match row.get_ref(i)? {
                    rusqlite::types::ValueRef::Null => Value::Null,
                    rusqlite::types::ValueRef::Integer(n) => json!(n),
                    rusqlite::types::ValueRef::Real(f) => json!(f),
                    rusqlite::types::ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                    rusqlite::types::ValueRef::Blob(_) => Value::Null,
                };
                object.insert(name.clone(), value);
            }
            Ok(Value::Object(object))
        })
        .expect(sql);
    Value::Array(rows.collect::<rusqlite::Result<_>>().expect(sql))
}

fn strings_of(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

fn answer_of(step: &Value) -> Result<String, Failure> {
    match step.get("error") {
        Some(error) => {
            let stderr = error["stderr"].as_str().unwrap_or_default().to_owned();
            Err(Failure {
                message: format!("Command failed: gh\n{stderr}"),
                stderr: Some(stderr),
                stdout: Some(String::new()),
                exit_code: error["exitCode"].as_i64().map(|c| c as i32),
                ..Failure::default()
            })
        }
        None => Ok(step["body"].to_string()),
    }
}

/// tests/pull_request_runtime: the scenario host-service's runtime ran for recording.json, step
/// by step, with the same database after each step, the same `gh` calls, and the same hold.
#[tokio::test]
async fn the_recorded_scenario_ends_as_host_service_left_it() {
    let scenario: Value = serde_json::from_str(include_str!(
        "../../tests/pull_request_runtime/scenario.json"
    ))
    .expect("scenario");
    let recording: Value = serde_json::from_str(include_str!(
        "../../tests/pull_request_runtime/recording.json"
    ))
    .expect("recording");
    let h = harness();
    let conn = h.conn();
    for p in scenario["pullRequests"].as_array().into_iter().flatten() {
        conn.execute(
            "insert into pull_requests (id, project_id, repo_provider, repo_owner, repo_name, pr_number, \
             url, title, state, is_draft, head_branch, head_sha, review_decision, checks_status, \
             checks_json, created_at, updated_at) values (?1, 'p1', 'github', 'acme', 'web', ?2, \
             'https://github.com/acme/web/pull/' || ?2, 'stored', ?3, 0, ?4, ?5, ?6, ?7, ?8, 1, 1)",
            params![
                p["id"].as_str(),
                p["number"].as_i64(),
                p["state"].as_str(),
                p["headBranch"].as_str(),
                p["headSha"].as_str(),
                p["reviewDecision"].as_str(),
                p["checksStatus"].as_str().unwrap_or("none"),
                p["checksJson"].as_str().unwrap_or("[]"),
            ],
        )
        .expect("pull request");
    }
    for w in scenario["workspaces"].as_array().into_iter().flatten() {
        let id = w["id"].as_str().unwrap_or_default();
        let upstream = strings_of(&w["upstream"]);
        conn.execute(
            "insert into workspaces (id, project_id, worktree_path, branch, created_at, head_sha, \
             upstream_owner, upstream_repo, upstream_branch, pull_request_id, \
             suppressed_pull_request_id, archived_at) values (?1, 'p1', '/w/' || ?1, ?2, 1, ?3, ?4, \
             ?5, ?6, ?7, ?8, ?9)",
            params![
                id,
                w["branch"].as_str(),
                w["headSha"].as_str(),
                upstream.first(),
                upstream.get(1),
                upstream.get(2),
                w["pullRequestId"].as_str(),
                w["suppressedPullRequestId"].as_str(),
                w["archivedAt"].as_i64(),
            ],
        )
        .expect("workspace");
        let refs = &w["refs"];
        let up = strings_of(&refs["upstream"]);
        h.git.set(
            &format!("/w/{id}"),
            refs["branch"].as_str().unwrap_or_default(),
            refs["headSha"].as_str().unwrap_or_default(),
            (up.len() == 3).then(|| {
                (
                    leak(up[0].clone()),
                    leak(up[1].clone()),
                    leak(up[2].clone()),
                )
            }),
        );
    }
    for link in scenario["links"].as_array().into_iter().flatten() {
        conn.execute(
            "insert into workspace_pull_requests (workspace_id, pull_request_id, linked_at) values (?1, ?2, 1)",
            params![link[0].as_str(), link[1].as_str()],
        )
        .expect("link");
    }
    for id in strings_of(&scenario["gone"]) {
        lock(&h.git.gone).insert(PathBuf::from(format!("/w/{id}")));
    }
    let canned = |answer: &Value| {
        let args = strings_of(&answer["args"]);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        h.github.answer_gh(&args, answer_of(answer));
    };
    scenario["gh"]
        .as_array()
        .into_iter()
        .flatten()
        .for_each(canned);

    let mut ids: Vec<String> = scenario["workspaces"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| w["id"].as_str().map(str::to_owned))
        .collect();
    ids.sort();
    let steps = scenario["steps"].as_array().cloned().unwrap_or_default();
    assert_eq!(steps.len(), recording.as_array().map_or(0, Vec::len));
    for (n, (step, recorded)) in steps
        .iter()
        .zip(recording.as_array().into_iter().flatten())
        .enumerate()
    {
        h.github.take_calls();
        match step["do"].as_str().unwrap_or_default() {
            "syncAll" => h.runtime.sync_workspace_branches().await,
            "sweep" => h.runtime.refresh_eligible_projects().await,
            "unlink" => {
                h.runtime
                    .unlink(step["id"].as_str().unwrap_or_default().into())
                    .await
            }
            "refresh" => {
                h.runtime
                    .refresh_by_workspaces(strings_of(&step["ids"]))
                    .await
            }
            "checkout" => {
                let pr = &step["pullRequest"];
                let text = |key: &str| pr[key].as_str().map(str::to_owned);
                let checkout = CheckoutPullRequest {
                    number: pr["number"].as_i64().unwrap_or_default(),
                    url: text("url").unwrap_or_default(),
                    title: text("title").unwrap_or_default(),
                    state: text("state").unwrap_or_default(),
                    is_draft: pr["isDraft"].as_bool().unwrap_or(false),
                    merged_at: text("mergedAt"),
                    head_ref_name: text("headRefName").unwrap_or_default(),
                    head_ref_oid: text("headRefOid").unwrap_or_default(),
                    head_repository_owner: text("headRepositoryOwner"),
                    head_repository_name: text("headRepositoryName"),
                    is_cross_repository: pr["isCrossRepository"].as_bool().unwrap_or(false),
                };
                let workspace = step["workspaceId"].as_str().unwrap_or_default().to_owned();
                h.runtime
                    .link_checkout(workspace, "p1".into(), checkout)
                    .await;
            }
            "gh" => canned(step),
            other => panic!("unknown step {other}"),
        }
        let calls = h.github.take_calls();
        let used_api = calls.iter().any(|c| c.starts_with("api "));
        let mut calls: Vec<String> = calls.into_iter().filter(|c| c.starts_with("gh ")).collect();
        calls.sort();
        let by_workspaces: Vec<Value> = h
            .runtime
            .pull_requests_by_workspaces(ids.clone())
            .await
            .expect("read")
            .into_iter()
            .map(|mut w| {
                w["lastFetchedAt"] = json!(!w["lastFetchedAt"].is_null());
                w
            })
            .collect();
        let conn = h.conn();
        let replayed = json!({
            "step": step["do"],
            "workspaces": rows(&conn, "select w.id, w.branch, w.head_sha, w.upstream_owner, w.upstream_repo, w.upstream_branch, pr.pr_number as pr, sp.pr_number as suppressed from workspaces w left join pull_requests pr on w.pull_request_id = pr.id left join pull_requests sp on w.suppressed_pull_request_id = sp.id order by w.id"),
            "pullRequests": rows(&conn, "select pr_number, state, is_draft, title, url, head_branch, head_sha, review_decision, checks_status, checks_json, merged_at, error from pull_requests order by pr_number"),
            "history": rows(&conn, "select wpr.workspace_id, pr.pr_number from workspace_pull_requests wpr join pull_requests pr on wpr.pull_request_id = pr.id order by 1, 2"),
            "byWorkspaces": by_workspaces,
            "github": h.runtime.github_status().map(|s| s["reason"].clone()),
            "calls": calls,
            "usedApi": used_api,
        });
        if &replayed != recorded {
            for key in [
                "workspaces",
                "pullRequests",
                "history",
                "byWorkspaces",
                "github",
                "calls",
                "usedApi",
            ] {
                assert_eq!(
                    serde_json::to_string_pretty(&replayed[key]).unwrap_or_default(),
                    serde_json::to_string_pretty(&recorded[key]).unwrap_or_default(),
                    "step {n} ({}) differs in {key}",
                    step["do"]
                );
            }
        }
    }
}

/// The user's real `gh`, read only: `TEST_GH_PULL=owner/name#number cargo test … -- --ignored`.
/// The second read sends the first one's ETag and must come back the same, from a 304.
#[tokio::test]
#[ignore = "reads GitHub with the user's gh"]
async fn real_gh_reads_a_pull_request_and_revalidates_it() {
    let target = std::env::var("TEST_GH_PULL").expect("TEST_GH_PULL=owner/name#number");
    let (repo, number) = target.split_once('#').expect("owner/name#number");
    let (owner, name) = repo.split_once('/').expect("owner/name");
    let number: i64 = number.parse().expect("number");
    /// Keeps whether `gh` answered 304.
    struct Watch(System, Arc<Mutex<Vec<bool>>>);
    impl GitHub for Watch {
        fn gh(&self, args: Vec<String>) -> BoxFuture<'static, Result<String, Failure>> {
            let (call, seen) = (self.0.gh(args), self.1.clone());
            Box::pin(async move {
                let answer = call.await;
                let not_modified = answer
                    .as_ref()
                    .err()
                    .and_then(|e| e.stdout.as_deref())
                    .is_some_and(|out| out.starts_with("HTTP/2.0 304"));
                lock(&seen).push(not_modified);
                answer
            })
        }
        fn api(&self, call: Api) -> BoxFuture<'static, Result<Value, Failure>> {
            self.0.api(call)
        }
    }
    let seen = Arc::new(Mutex::new(Vec::new()));
    let system = System {
        api_url: "https://api.github.com".into(),
    };
    let gh = ConditionalGh::new(Arc::new(Watch(system, seen.clone())));
    let first = query::by_number_gh(&gh, owner, name, number)
        .await
        .expect("first read");
    let second = query::by_number_gh(&gh, owner, name, number)
        .await
        .expect("second read");
    let first = first.expect("a pull request");
    assert_eq!(first.number, number);
    assert_eq!(Some(first), second);
    assert_eq!(*lock(&seen), [false, true]);
    let reviews = query::review_gh(&gh, owner, name, number, NodeState::Merged).await;
    assert!(reviews.is_ok(), "{reviews:?}");
}

/// The candidate check of 6-4c-2: on a copy of the user's host database, one sweep of this
/// runtime with the user's `gh` and git (reads only) must keep every link host-service wrote.
#[tokio::test]
#[ignore = "reads the user's repositories and GitHub"]
async fn a_sweep_on_a_copy_of_the_real_database_keeps_host_services_links() {
    let db = std::env::var("TEST_PR_DB").expect("TEST_PR_DB=copy of host.db");
    let links = || {
        let conn = crate::db::open_read_write(Path::new(&db)).expect("open");
        let mut statement = conn
            .prepare(
                "select w.id, pr.repo_owner || '/' || pr.repo_name || '#' || pr.pr_number, pr.state \
                 from workspaces w left join pull_requests pr on pr.id = w.pull_request_id \
                 where w.archived_at is null order by w.id",
            )
            .expect("prepare");
        statement
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })
            .expect("query")
            .collect::<rusqlite::Result<Vec<_>>>()
            .expect("rows")
    };
    let before = links();
    let path = db.clone();
    let ctx = Ctx::from_env(|key| (key == "HOST_DB_PATH").then(|| path.clone()));
    let runtime = Runtime::system(ctx);
    runtime.sync_workspace_branches().await;
    runtime.refresh_eligible_projects().await;
    let after = links();
    let changed: Vec<_> = before
        .iter()
        .zip(&after)
        .filter(|(b, a)| b.1 != a.1)
        .collect();
    eprintln!(
        "{} workspaces, {} linked, link changes: {changed:?}, held: {:?}",
        after.len(),
        after.iter().filter(|w| w.1.is_some()).count(),
        runtime.github_status()
    );
    assert_eq!(before.len(), after.len());
    assert!(changed.is_empty(), "links changed: {changed:?}");
}
