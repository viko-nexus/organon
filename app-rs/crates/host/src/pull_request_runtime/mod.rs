//! The pull request runtime (runtime/pull-requests/pull-requests.ts, phase 13 step 6-4c): keeps
//! each workspace's branch, HEAD and upstream in the database, finds the pull request of each
//! workspace's branch on GitHub, and keeps the rows of the pull requests workspaces have linked.
//!
//! Step 6-4c-1 ports it without switching it on: host-service still runs its own. Step 6-4c-2
//! starts this one instead and answers `pullRequests.getByWorkspaces` and
//! `refreshByWorkspaces` from it.

mod conditional_gh;
pub mod gate;
mod query;
pub mod transport;

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde_json::{Value, json};

use crate::git::WorkspaceRefs;
use crate::procedures::{Ctx, read_db, write_db};
use conditional_gh::ConditionalGh;
use gate::{Failure, Gate};
use query::{Check, HeadRef, NodeState, PullRequestNode, ReviewDecision};
pub use transport::{GitHub, System};

/// The sweep that catches what the git watcher missed, and the only one for workspaces no client
/// watches.
const SAFETY_NET: Duration = Duration::from_secs(5 * 60);
const PROJECT_REFRESH: Duration = Duration::from_secs(5 * 60);
/// Sweeps outlive this on purpose: they revalidate through `ConditionalGh`, and a 304 is free.
const LOOKUP_TTL_MS: i64 = 60_000;
/// Each failure in a row doubles a lookup's time in the cache, up to this.
const LOOKUP_MAX_TTL_MS: i64 = 30 * 60_000;
const MISSING_WORKTREE_PROBE: Duration = Duration::from_secs(30);
const PAST_PULL_REQUEST_BATCH: usize = 8;
const PAST_PULL_REQUEST_STATES: [&str; 3] = ["open", "draft", "queued"];

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn warn(message: &str, detail: impl std::fmt::Display) {
    eprintln!("[pull-request-runtime] {message}: {detail}");
}

/// Runs its closure when dropped, unless disarmed: cleanup that also runs when a task panics.
struct OnDrop<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> OnDrop<F> {
    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl<F: FnOnce()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        if let Some(run) = self.0.take() {
            run();
        }
    }
}

/// Epoch milliseconds; tests move it forward.
#[derive(Clone, Default)]
pub struct Clock(Arc<AtomicI64>);

impl Clock {
    pub fn now(&self) -> i64 {
        let system = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        system + self.0.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    fn advance(&self, ms: i64) {
        self.0.fetch_add(ms, Ordering::Relaxed);
    }
}

/// The git reads the runtime makes; tests swap them for a fake.
pub trait Git: Send + Sync {
    /// `existsSync`.
    fn exists(&self, path: &Path) -> bool;
    fn refs(&self, worktree: PathBuf) -> BoxFuture<'static, anyhow::Result<WorkspaceRefs>>;
    /// `git remote get-url origin`, trimmed; `None` when it fails.
    fn origin_url(&self, repo: PathBuf) -> BoxFuture<'static, Option<String>>;
    /// `resolveDefaultBranchName`: `origin/HEAD`'s branch, `main` when unset, `None` when the
    /// folder is gone.
    fn default_branch(&self, repo: PathBuf) -> BoxFuture<'static, Option<String>>;
}

pub struct RealGit;

impl Git for RealGit {
    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn refs(&self, worktree: PathBuf) -> BoxFuture<'static, anyhow::Result<WorkspaceRefs>> {
        Box::pin(async move { crate::git::read_workspace_refs(&worktree).await })
    }

    fn origin_url(&self, repo: PathBuf) -> BoxFuture<'static, Option<String>> {
        Box::pin(async move {
            if !repo.is_dir() {
                return None;
            }
            let out = crate::git::git(&repo, &["remote", "get-url", "origin"])
                .await
                .ok()?;
            Some(crate::js::trim(&out).to_owned())
        })
    }

    fn default_branch(&self, repo: PathBuf) -> BoxFuture<'static, Option<String>> {
        Box::pin(async move {
            if !repo.is_dir() {
                return None;
            }
            let args = ["symbolic-ref", "refs/remotes/origin/HEAD", "--short"];
            Some(match crate::git::git(&repo, &args).await {
                Ok(out) => {
                    let out = crate::js::trim(&out);
                    out.strip_prefix("origin/").unwrap_or(out).to_owned()
                }
                Err(_) => "main".into(),
            })
        })
    }
}

#[derive(Clone, Debug)]
struct WorkspaceRow {
    id: String,
    project_id: Option<String>,
    worktree_path: String,
    branch: Option<String>,
    head_sha: Option<String>,
    upstream_owner: Option<String>,
    upstream_repo: Option<String>,
    upstream_branch: Option<String>,
    pull_request_id: Option<String>,
    suppressed_pull_request_id: Option<String>,
    archived_at: Option<i64>,
}

const WORKSPACE_COLUMNS: &str = "id, project_id, worktree_path, branch, head_sha, upstream_owner, \
     upstream_repo, upstream_branch, pull_request_id, suppressed_pull_request_id, archived_at";

impl WorkspaceRow {
    fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            worktree_path: row.get(2)?,
            branch: row.get(3)?,
            head_sha: row.get(4)?,
            upstream_owner: row.get(5)?,
            upstream_repo: row.get(6)?,
            upstream_branch: row.get(7)?,
            pull_request_id: row.get(8)?,
            suppressed_pull_request_id: row.get(9)?,
            archived_at: row.get(10)?,
        })
    }

    fn select(conn: &Connection, filter: &str, values: Vec<String>) -> rusqlite::Result<Vec<Self>> {
        let sql = format!("select {WORKSPACE_COLUMNS} from workspaces {filter}");
        let mut statement = conn.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(values), Self::read)?;
        rows.collect()
    }
}

/// The repository a project's pull requests live in.
#[derive(Clone, Debug)]
struct Repo {
    owner: String,
    name: String,
    /// `None` when the repository could not be opened; turns the default-branch guard off.
    default_branch: Option<String>,
}

#[derive(Clone, Debug)]
struct PullRequestRow {
    id: String,
    project_id: String,
    pr_number: i64,
    state: String,
    head_sha: String,
    review_decision: Option<String>,
    checks_status: Option<String>,
    checks_json: Option<String>,
    merged_at: Option<i64>,
    last_fetched_at: Option<i64>,
}

const PULL_REQUEST_COLUMNS: &str = "id, project_id, pr_number, state, head_sha, review_decision, \
     checks_status, checks_json, merged_at, last_fetched_at";

impl PullRequestRow {
    fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            pr_number: row.get(2)?,
            state: row.get(3)?,
            head_sha: row.get(4)?,
            review_decision: row.get(5)?,
            checks_status: row.get(6)?,
            checks_json: row.get(7)?,
            merged_at: row.get(8)?,
            last_fetched_at: row.get(9)?,
        })
    }

    fn by_number(conn: &Connection, repo: &Repo, number: i64) -> rusqlite::Result<Option<Self>> {
        let sql = format!(
            "select {PULL_REQUEST_COLUMNS} from pull_requests where repo_provider = 'github' \
             and repo_owner = ?1 and repo_name = ?2 and pr_number = ?3 limit 1"
        );
        conn.query_row(&sql, params![repo.owner, repo.name, number], Self::read)
            .optional()
    }

    fn by_id(conn: &Connection, id: &str) -> rusqlite::Result<Option<Self>> {
        let sql = format!("select {PULL_REQUEST_COLUMNS} from pull_requests where id = ?1 limit 1");
        conn.query_row(&sql, [id], Self::read).optional()
    }
}

/// What `upsertPullRequestRow` writes, past the row it found.
struct Fields {
    project_id: String,
    url: String,
    title: String,
    state: String,
    is_draft: bool,
    head_branch: String,
    head_sha: String,
    /// GitHub's `merged_at`; `None` when the source had none.
    merged_at: Option<i64>,
    review_decision: Option<String>,
    checks_status: String,
    checks_json: String,
    last_fetched_at: Option<i64>,
}

/// `upsertPullRequestRow`: the row's id. GitHub's merge time wins; the stored one stands in when
/// the source had none, and a merged row with neither takes the time it was seen merged.
fn upsert(
    tx: &Connection,
    repo: &Repo,
    number: i64,
    existing: Option<&PullRequestRow>,
    fields: Fields,
    now: i64,
) -> rusqlite::Result<String> {
    let merged_at = fields
        .merged_at
        .or(existing.and_then(|e| e.merged_at))
        .or((fields.state == "merged").then_some(now));
    let id = match existing {
        Some(row) => row.id.clone(),
        None => crate::js::random_uuid()
            .ok_or_else(|| rusqlite::Error::InvalidParameterName("no random source".into()))?,
    };
    let values = params![
        id,
        fields.project_id,
        repo.owner,
        repo.name,
        number,
        fields.url,
        fields.title,
        fields.state,
        fields.is_draft,
        fields.head_branch,
        fields.head_sha,
        fields.review_decision,
        fields.checks_status,
        fields.checks_json,
        merged_at,
        fields.last_fetched_at,
        now,
    ];
    if existing.is_some() {
        tx.execute(
            "update pull_requests set project_id = ?2, repo_provider = 'github', repo_owner = ?3, \
             repo_name = ?4, pr_number = ?5, url = ?6, title = ?7, state = ?8, is_draft = ?9, \
             head_branch = ?10, head_sha = ?11, review_decision = ?12, checks_status = ?13, \
             checks_json = ?14, merged_at = ?15, last_fetched_at = ?16, error = null, \
             updated_at = ?17 where id = ?1",
            values,
        )?;
    } else {
        tx.execute(
            "insert into pull_requests (id, project_id, repo_provider, repo_owner, repo_name, \
             pr_number, url, title, state, is_draft, head_branch, head_sha, review_decision, \
             checks_status, checks_json, merged_at, last_fetched_at, error, created_at, updated_at) \
             values (?1, ?2, 'github', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, \
             ?16, null, ?17, ?17)",
            values,
        )?;
    }
    Ok(id)
}

/// The history row of a link; the first link of a pull request keeps its time.
fn record_link(
    tx: &Connection,
    workspace_id: &str,
    pull_request_id: &str,
    now: i64,
) -> rusqlite::Result<()> {
    tx.execute(
        "insert into workspace_pull_requests (workspace_id, pull_request_id, linked_at) \
         values (?1, ?2, ?3) on conflict do nothing",
        params![workspace_id, pull_request_id, now],
    )?;
    Ok(())
}

fn set_link(
    tx: &Connection,
    workspace_id: &str,
    pull_request_id: Option<&str>,
) -> rusqlite::Result<()> {
    tx.execute(
        "update workspaces set pull_request_id = ?2 where id = ?1 and archived_at is null",
        params![workspace_id, pull_request_id],
    )?;
    Ok(())
}

fn placeholders(count: usize) -> String {
    vec!["?"; count].join(", ")
}

/// Review, checks and merge-queue state of one pull request head.
#[derive(Clone)]
struct Details {
    review: ReviewDecision,
    checks: Vec<Check>,
    /// `None` when it cannot be queued (closed, draft) or the lookup failed.
    in_merge_queue: Option<bool>,
}

type Answer<T> = Shared<BoxFuture<'static, Result<T, Failure>>>;

struct Lookup<T: Clone> {
    id: u64,
    answer: Answer<T>,
    fetched_at: i64,
    failures: u32,
    fingerprint: Option<String>,
}

type Lookups<T> = Arc<Mutex<HashMap<String, Lookup<T>>>>;

struct SyncState {
    running: Shared<BoxFuture<'static, ()>>,
    rerun: bool,
    bypass: bool,
}

/// A checkout's pull request, as workspace creation passes it (`CheckoutPullRequestMetadata`).
#[derive(Clone, Debug)]
pub struct CheckoutPullRequest {
    pub number: i64,
    pub url: String,
    pub title: String,
    /// `open`, `closed` or `merged`.
    pub state: String,
    pub is_draft: bool,
    pub merged_at: Option<String>,
    pub head_ref_name: String,
    pub head_ref_oid: String,
    pub head_repository_owner: Option<String>,
    pub head_repository_name: Option<String>,
    pub is_cross_repository: bool,
}

pub struct Runtime {
    ctx: Ctx,
    github: Arc<dyn GitHub>,
    gh: ConditionalGh,
    git: Arc<dyn Git>,
    clock: Clock,
    gate: Mutex<Gate>,
    hold_recovery: Mutex<Option<tokio::task::AbortHandle>>,
    syncs: Mutex<HashMap<String, SyncState>>,
    projects_in_flight: Mutex<HashMap<String, Shared<BoxFuture<'static, ()>>>>,
    heads: Lookups<Option<PullRequestNode>>,
    details: Lookups<Details>,
    open: Lookups<Vec<PullRequestNode>>,
    numbers: Lookups<Option<PullRequestNode>>,
    next_lookup: AtomicU64,
    /// Workspaces whose folder is gone: no git is run for them until it is back.
    missing: Mutex<HashMap<String, String>>,
    probe: Mutex<Option<tokio::task::AbortHandle>>,
    timers: Mutex<Vec<tokio::task::AbortHandle>>,
}

impl Runtime {
    pub fn new(ctx: Ctx, github: Arc<dyn GitHub>, git: Arc<dyn Git>) -> Arc<Self> {
        Arc::new(Self {
            gh: ConditionalGh::new(github.clone()),
            ctx,
            github,
            git,
            clock: Clock::default(),
            gate: Mutex::default(),
            hold_recovery: Mutex::default(),
            syncs: Mutex::default(),
            projects_in_flight: Mutex::default(),
            heads: Lookups::default(),
            details: Lookups::default(),
            open: Lookups::default(),
            numbers: Lookups::default(),
            next_lookup: AtomicU64::new(0),
            missing: Mutex::default(),
            probe: Mutex::default(),
            timers: Mutex::default(),
        })
    }

    /// The runtime host-service would start: the user's `gh`, the API, and git.
    pub fn system(ctx: Ctx) -> Arc<Self> {
        let api_url = ctx.github_api_url.clone();
        Self::new(ctx, Arc::new(System { api_url }), Arc::new(RealGit))
    }

    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> Option<T> {
        read_db(&self.ctx, read).await
    }

    async fn write<T: Send + 'static>(
        &self,
        write: impl FnOnce(&rusqlite::Transaction<'_>) -> rusqlite::Result<T> + Send + 'static,
    ) -> Option<T> {
        let written = write_db(&self.ctx, write).await;
        if written.is_none() {
            warn("database write failed", "see the host log");
        }
        written
    }

    /// One sweep now, then the git watcher's changes and the five-minute sweeps.
    pub fn start(self: &Arc<Self>) {
        let mut timers = lock(&self.timers);
        if !timers.is_empty() {
            return;
        }
        let this = self.clone();
        timers.push(
            tokio::spawn(async move {
                futures_util::join!(
                    this.sync_workspace_branches(),
                    this.refresh_eligible_projects()
                );
            })
            .abort_handle(),
        );
        let this = self.clone();
        timers.push(
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(SAFETY_NET).await;
                    this.sync_workspace_branches().await;
                }
            })
            .abort_handle(),
        );
        let this = self.clone();
        timers.push(
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(PROJECT_REFRESH).await;
                    this.refresh_eligible_projects().await;
                }
            })
            .abort_handle(),
        );
    }

    pub fn stop(&self) {
        self.gh.clear();
        lock(&self.timers).drain(..).for_each(|t| t.abort());
        if let Some(t) = lock(&self.probe).take() {
            t.abort();
        }
        if let Some(t) = lock(&self.hold_recovery).take() {
            t.abort();
        }
        lock(&self.missing).clear();
    }

    /// The git watcher saw a change in this workspace.
    pub fn changed(self: &Arc<Self>, workspace_id: &str) {
        drop(self.enqueue(workspace_id.to_owned(), false));
    }

    /// A new worktree is git-idle, so nothing else would sync it before the sweep.
    pub fn created(self: &Arc<Self>, workspace_id: &str) {
        drop(self.enqueue(workspace_id.to_owned(), false));
    }

    /// `getPullRequestsByWorkspaces`: each workspace's linked pull request as stored.
    pub async fn pull_requests_by_workspaces(&self, ids: Vec<String>) -> Option<Vec<Value>> {
        if ids.is_empty() {
            return Some(Vec::new());
        }
        self.read(move |conn| {
            let sql = format!(
                "select workspaces.id, pull_requests.url, pull_requests.pr_number, \
                 pull_requests.title, pull_requests.state, pull_requests.review_decision, \
                 pull_requests.checks_status, pull_requests.checks_json, pull_requests.merged_at, \
                 pull_requests.last_fetched_at, pull_requests.error from workspaces \
                 left join pull_requests on workspaces.pull_request_id = pull_requests.id \
                 where workspaces.id in ({})",
                placeholders(ids.len())
            );
            let mut statement = conn.prepare(&sql)?;
            let rows = statement.query_map(params_from_iter(&ids), |row| {
                let url: Option<String> = row.get(1)?;
                let number: Option<i64> = row.get(2)?;
                let title: Option<String> = row.get(3)?;
                let state: Option<String> = row.get(4)?;
                let review: Option<String> = row.get(5)?;
                let checks_status: Option<String> = row.get(6)?;
                let checks_json: Option<String> = row.get(7)?;
                let merged_at: Option<i64> = row.get(8)?;
                let fetched: Option<i64> = row.get(9)?;
                let error: Option<String> = row.get(10)?;
                let pull_request = match (url.filter(|u| !u.is_empty()), number) {
                    (Some(url), Some(number)) => json!({
                        "url": url,
                        "number": number,
                        "title": title.unwrap_or_default(),
                        "state": query::coerce_state(state.as_deref()),
                        "reviewDecision": query::coerce_review(review.as_deref()),
                        "checksStatus": query::coerce_checks_status(checks_status.as_deref()),
                        "checks": query::parse_checks_json(checks_json.as_deref()),
                        "mergedAt": merged_at,
                    }),
                    _ => Value::Null,
                };
                Ok(json!({
                    "workspaceId": row.get::<_, String>(0)?,
                    "pullRequest": pull_request,
                    "error": error,
                    "lastFetchedAt": fetched.filter(|f| *f != 0).map(crate::js::iso_string),
                }))
            })?;
            rows.collect()
        })
        .await
    }

    /// `getGithubStatus`: why links stopped updating, while they have.
    pub fn github_status(&self) -> Option<Value> {
        lock(&self.gate).status(self.clock.now()).map(|h| h.json())
    }

    /// `refreshPullRequestsByWorkspaces`: read each workspace's refs again and look up its pull
    /// request past the caches.
    pub async fn refresh_by_workspaces(self: &Arc<Self>, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        let filter = format!("where id in ({})", placeholders(ids.len()));
        let rows = self
            .read(move |conn| WorkspaceRow::select(conn, &filter, ids))
            .await
            .unwrap_or_default();
        let syncs = rows
            .into_iter()
            .filter(|w| w.archived_at.is_none() && w.project_id.is_some())
            .map(|w| self.enqueue(w.id, true));
        futures_util::future::join_all(syncs).await;
    }

    /// "Remove PR Link": the sweep does not link this pull request again while its branch matches.
    pub async fn unlink(&self, workspace_id: String) {
        self.write(move |tx| {
            let current: Option<Option<String>> = tx
                .query_row(
                    "select pull_request_id from workspaces where id = ?1",
                    [&workspace_id],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(Some(pull_request_id)) = current {
                tx.execute(
                    "update workspaces set pull_request_id = null, suppressed_pull_request_id = ?2 \
                     where id = ?1",
                    params![workspace_id, pull_request_id],
                )?;
            }
            Ok(())
        })
        .await;
    }

    /// `linkWorkspaceToCheckoutPullRequest`: the pull request a workspace was checked out from.
    pub async fn link_checkout(
        self: &Arc<Self>,
        workspace_id: String,
        project_id: String,
        pr: CheckoutPullRequest,
    ) -> Option<String> {
        let Some(repo) = self.project_repository(&project_id).await else {
            warn(
                "checkout link skipped; project repo metadata unavailable",
                format!("{project_id} {workspace_id} #{}", pr.number),
            );
            return None;
        };
        let now = self.clock.now();
        self.write(move |tx| {
            let existing = PullRequestRow::by_number(tx, &repo, pr.number)?;
            let state = match pr.state.as_str() {
                "merged" => "merged",
                "closed" => "closed",
                _ if pr.is_draft => "draft",
                _ => "open",
            };
            let checks =
                query::parse_checks_json(existing.as_ref().and_then(|e| e.checks_json.as_deref()));
            let fields = Fields {
                project_id: project_id.clone(),
                url: pr.url.clone(),
                title: pr.title.clone(),
                state: state.into(),
                is_draft: pr.is_draft,
                head_branch: pr.head_ref_name.clone(),
                head_sha: pr.head_ref_oid.clone(),
                merged_at: query::parse_merged_at(pr.merged_at.as_deref()),
                review_decision: query::coerce_review(
                    existing.as_ref().and_then(|e| e.review_decision.as_deref()),
                )
                .map(str::to_owned),
                checks_status: query::coerce_checks_status(
                    existing.as_ref().and_then(|e| e.checks_status.as_deref()),
                )
                .to_owned(),
                checks_json: Value::Array(checks).to_string(),
                last_fetched_at: Some(
                    existing
                        .as_ref()
                        .and_then(|e| e.last_fetched_at)
                        .unwrap_or(now),
                ),
            };
            let id = upsert(tx, &repo, pr.number, existing.as_ref(), fields, now)?;
            let upstream = if pr.is_cross_repository {
                let owner = pr
                    .head_repository_owner
                    .as_deref()
                    .map(crate::js::trim)
                    .filter(|o| !o.is_empty());
                let name = pr
                    .head_repository_name
                    .as_deref()
                    .map(crate::js::trim)
                    .filter(|n| !n.is_empty());
                owner.zip(name).map(|(o, n)| (o.to_owned(), n.to_owned()))
            } else {
                Some((repo.owner.clone(), repo.name.clone()))
            };
            let branch = upstream.as_ref().map(|_| pr.head_ref_name.clone());
            let (owner, name) = upstream.unzip();
            // An explicit checkout link overrides an earlier "Remove PR Link".
            tx.execute(
                "update workspaces set pull_request_id = ?2, suppressed_pull_request_id = null, \
                 head_sha = ?3, upstream_owner = ?4, upstream_repo = ?5, upstream_branch = ?6 \
                 where id = ?1",
                params![workspace_id, id, pr.head_ref_oid, owner, name, branch],
            )?;
            record_link(tx, &workspace_id, &id, now)?;
            Ok(id)
        })
        .await
    }

    /// Every workspace that is not a session or archived, one at a time through its queue.
    async fn sync_workspace_branches(self: &Arc<Self>) {
        let rows = self
            .read(|conn| WorkspaceRow::select(conn, "", Vec::new()))
            .await
            .unwrap_or_default();
        for row in rows {
            if row.project_id.is_some() && row.archived_at.is_none() {
                self.enqueue(row.id, false).await;
            }
        }
    }

    /// At most one sync runs per workspace and one more waits; a refresh past the caches sticks
    /// to the one that waits.
    fn enqueue(self: &Arc<Self>, id: String, bypass: bool) -> Shared<BoxFuture<'static, ()>> {
        let mut syncs = lock(&self.syncs);
        if let Some(state) = syncs.get_mut(&id) {
            state.rerun = true;
            state.bypass |= bypass;
            return state.running.clone();
        }
        let this = self.clone();
        let key = id.clone();
        let task = tokio::spawn(async move {
            // Lets the next change start a sync even if this one panics.
            let mut done = OnDrop(Some({
                let (this, key) = (this.clone(), key.clone());
                move || {
                    lock(&this.syncs).remove(&key);
                }
            }));
            let mut bypass = bypass;
            loop {
                this.sync_one(&key, bypass).await;
                let mut syncs = lock(&this.syncs);
                if let Some(state) = syncs.get_mut(&key).filter(|s| s.rerun) {
                    state.rerun = false;
                    bypass = std::mem::take(&mut state.bypass);
                    continue;
                }
                // Under the same lock as the check: a rerun asked for now finds no entry and
                // starts its own sync.
                syncs.remove(&key);
                done.disarm();
                break;
            }
        });
        let running = async move {
            let _ = task.await;
        }
        .boxed()
        .shared();
        syncs.insert(
            id,
            SyncState {
                running: running.clone(),
                rerun: false,
                bypass: false,
            },
        );
        running
    }

    async fn sync_one(self: &Arc<Self>, id: &str, bypass: bool) {
        let filter = "where id = ?1".to_owned();
        let found = self
            .read({
                let id = id.to_owned();
                move |conn| WorkspaceRow::select(conn, &filter, vec![id])
            })
            .await
            .and_then(|rows| rows.into_iter().next());
        let Some(workspace) = found else {
            self.forget_missing(id);
            return;
        };
        let Some(project_id) = workspace
            .project_id
            .clone()
            .filter(|_| workspace.archived_at.is_none())
        else {
            self.forget_missing(id);
            return;
        };
        // A watcher event refreshes only when the row changed; an explicit refresh always does.
        let changed = self.sync_row(&workspace).await;
        if changed || bypass {
            self.refresh_project(project_id, bypass, Some(vec![workspace.id]))
                .await;
        }
    }

    /// `syncWorkspaceRow`: true when the row was written; a failed write counts as no change.
    async fn sync_row(self: &Arc<Self>, workspace: &WorkspaceRow) -> bool {
        let worktree = PathBuf::from(&workspace.worktree_path);
        if !self.git.exists(&worktree) {
            self.note_missing(&workspace.id, &workspace.worktree_path);
            return false;
        }
        self.note_present(&workspace.id);
        // A folder without git has no refs (D-77), until it gets a `.git`.
        if workspace.branch.is_none() && !self.git.exists(&worktree.join(".git")) {
            return false;
        }
        let refs = match self.git.refs(worktree).await {
            Ok(refs) => refs,
            Err(error) => {
                warn(
                    "failed to sync workspace branch",
                    format!("{} {}: {error}", workspace.id, workspace.worktree_path),
                );
                return false;
            }
        };
        let Some(branch) = refs.branch else {
            return false;
        };
        let (owner, repo, upstream_branch) = match refs.upstream {
            Some(u) => (Some(u.owner), Some(u.name), Some(u.branch)),
            None => (None, None, None),
        };
        let keeps_link = owner.is_some()
            || self
                .head_matches(workspace.pull_request_id.clone(), refs.head_sha.clone())
                .await;
        let pull_request_id = workspace.pull_request_id.clone().filter(|_| keeps_link);
        if Some(&branch) == workspace.branch.as_ref()
            && refs.head_sha == workspace.head_sha
            && owner == workspace.upstream_owner
            && repo == workspace.upstream_repo
            && upstream_branch == workspace.upstream_branch
            && pull_request_id == workspace.pull_request_id
        {
            return false;
        }
        let moved = Some(&branch) != workspace.branch.as_ref();
        let now = self.clock.now();
        let id = workspace.id.clone();
        let head_sha = refs.head_sha;
        // Guarded: the workspace can be archived while its refs were read; a tombstone is frozen.
        self.write(move |tx| {
            tx.execute(
                "update workspaces set branch = ?2, head_sha = ?3, upstream_owner = ?4, \
                 upstream_repo = ?5, upstream_branch = ?6, pull_request_id = ?7, \
                 updated_at = case when ?8 then ?9 else updated_at end \
                 where id = ?1 and archived_at is null",
                params![
                    id,
                    branch,
                    head_sha,
                    owner,
                    repo,
                    upstream_branch,
                    pull_request_id,
                    moved,
                    now
                ],
            )
        })
        .await
        .is_some()
    }

    async fn head_matches(
        &self,
        pull_request_id: Option<String>,
        head_sha: Option<String>,
    ) -> bool {
        let (Some(id), Some(sha)) = (
            pull_request_id.filter(|i| !i.is_empty()),
            head_sha.filter(|s| !s.is_empty()),
        ) else {
            return false;
        };
        let row = self
            .read(move |conn| PullRequestRow::by_id(conn, &id))
            .await
            .flatten();
        row.is_some_and(|r| r.head_sha.to_lowercase() == crate::js::trim(&sha).to_lowercase())
    }

    fn note_missing(self: &Arc<Self>, id: &str, path: &str) {
        let mut missing = lock(&self.missing);
        if missing.contains_key(id) {
            return;
        }
        missing.insert(id.to_owned(), path.to_owned());
        warn(
            "worktree missing on disk; pausing branch sync until it reappears",
            format!("{id} {path}"),
        );
        let mut probe = lock(&self.probe);
        if probe.is_none() {
            let this = Arc::downgrade(self);
            let task = tokio::spawn(async move {
                loop {
                    tokio::time::sleep(MISSING_WORKTREE_PROBE).await;
                    let Some(this) = this.upgrade() else { return };
                    let back: Vec<String> = lock(&this.missing)
                        .iter()
                        .filter(|(_, path)| this.git.exists(Path::new(path)))
                        .map(|(id, _)| id.clone())
                        .collect();
                    for id in back {
                        drop(this.enqueue(id, false));
                    }
                }
            });
            *probe = Some(task.abort_handle());
        }
    }

    fn note_present(&self, id: &str) {
        let path = lock(&self.missing).get(id).cloned();
        if let Some(path) = path {
            self.forget_missing(id);
            warn(
                "worktree reappeared; resuming branch sync",
                format!("{id} {path}"),
            );
        }
    }

    fn forget_missing(&self, id: &str) {
        let mut missing = lock(&self.missing);
        if missing.remove(id).is_some()
            && missing.is_empty()
            && let Some(probe) = lock(&self.probe).take()
        {
            probe.abort();
        }
    }

    async fn refresh_eligible_projects(self: &Arc<Self>) {
        let rows = self
            .read(|conn| WorkspaceRow::select(conn, "", Vec::new()))
            .await
            .unwrap_or_default();
        let mut projects: Vec<String> = Vec::new();
        for row in rows.into_iter().filter(|r| r.archived_at.is_none()) {
            if let Some(project) = row.project_id
                && !projects.contains(&project)
            {
                projects.push(project);
            }
        }
        let refreshes = projects
            .into_iter()
            .map(|project| self.refresh_project(project, false, None));
        futures_util::future::join_all(refreshes).await;
    }

    /// Identical refreshes share the one in flight; a scoped one and a full one are different work.
    async fn refresh_project(
        self: &Arc<Self>,
        project_id: String,
        bypass: bool,
        scope: Option<Vec<String>>,
    ) {
        let key = match &scope {
            Some(ids) => {
                let mut ids = ids.clone();
                ids.sort();
                format!("{project_id}\0{}", ids.join(","))
            }
            None => project_id.clone(),
        };
        let running = {
            let mut in_flight = lock(&self.projects_in_flight);
            if let Some(running) = in_flight.get(&key) {
                running.clone()
            } else {
                let this = self.clone();
                let done = key.clone();
                let task = tokio::spawn(async move {
                    // Also when the refresh panics, or the project would never refresh again.
                    let _done = OnDrop(Some({
                        let this = this.clone();
                        move || {
                            lock(&this.projects_in_flight).remove(&done);
                        }
                    }));
                    this.perform_project_refresh(&project_id, bypass, scope)
                        .await;
                });
                let running = async move {
                    let _ = task.await;
                }
                .boxed()
                .shared();
                in_flight.insert(key, running.clone());
                running
            }
        };
        running.await;
    }

    async fn perform_project_refresh(
        self: &Arc<Self>,
        project_id: &str,
        bypass: bool,
        scope: Option<Vec<String>>,
    ) {
        let Some(repo) = self.project_repository(project_id).await else {
            return;
        };
        let workspaces: Vec<WorkspaceRow> = self
            .read({
                let project_id = project_id.to_owned();
                move |conn| WorkspaceRow::select(conn, "where project_id = ?1", vec![project_id])
            })
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|w| w.archived_at.is_none() && scope.as_ref().is_none_or(|s| s.contains(&w.id)))
            .collect();
        if workspaces.is_empty() {
            return;
        }

        let mut wanted: Vec<(String, HeadRef)> = Vec::new();
        for workspace in &workspaces {
            let branch = workspace
                .upstream_branch
                .as_ref()
                .or(workspace.branch.as_ref());
            if let (Some(key), Some(owner), Some(name), Some(branch)) = (
                effective_key(workspace, &repo),
                workspace.upstream_owner.as_ref().filter(|o| !o.is_empty()),
                workspace.upstream_repo.as_ref().filter(|r| !r.is_empty()),
                branch.filter(|b| !b.is_empty()),
            ) {
                let head = HeadRef {
                    owner: owner.clone(),
                    repo: name.clone(),
                    branch: branch.clone(),
                };
                match wanted.iter_mut().find(|(k, _)| *k == key) {
                    Some(entry) => entry.1 = head,
                    None => wanted.push((key, head)),
                }
            }
        }

        let (matched, failed) = self
            .fetch_repo_pull_requests(project_id, &repo, &wanted, bypass)
            .await;
        let refreshed: HashSet<String> = matched.values().map(|(id, _)| id.clone()).collect();
        let ids = workspaces.iter().map(|w| w.id.clone()).collect();
        self.refresh_past_pull_requests(&repo, ids, refreshed, bypass)
            .await;

        for workspace in workspaces {
            let Some(key) = effective_key(&workspace, &repo) else {
                // A checkout from GitHub's archived refs has no upstream: its link stays while
                // HEAD is still the pull request's head.
                if self
                    .head_matches(
                        workspace.pull_request_id.clone(),
                        workspace.head_sha.clone(),
                    )
                    .await
                {
                    continue;
                }
                if workspace.pull_request_id.is_some() {
                    self.write(move |tx| set_link(tx, &workspace.id, None))
                        .await;
                }
                continue;
            };
            let raw = matched.get(&key);
            let tracks_default = tracks_base_default_branch(&workspace, &repo);
            // A head=<default> pull request that is merged or closed is a past promotion, never
            // the default-branch workspace's own work.
            let past_promotion = raw.is_some_and(|(_, open)| !open) && tracks_default;
            if tracks_default {
                self.forget_past_promotion_links(&workspace.id, project_id, &repo)
                    .await;
            }
            let suppressed = raw
                .is_some_and(|(id, _)| Some(id) == workspace.suppressed_pull_request_id.as_ref());
            match raw.filter(|_| !suppressed && !past_promotion) {
                Some((id, _)) => {
                    let (id, now) = (id.clone(), self.clock.now());
                    self.write(move |tx| {
                        set_link(tx, &workspace.id, Some(&id))?;
                        // Every pass, so links older than the history table get their row too.
                        record_link(tx, &workspace.id, &id, now)
                    })
                    .await;
                }
                None if failed.contains(&key) => {}
                None if workspace.pull_request_id.is_some() => {
                    self.write(move |tx| set_link(tx, &workspace.id, None))
                        .await;
                }
                None => {}
            }
        }
    }

    /// `getProjectRepository`: the project's GitHub repository, from its row or from `origin`,
    /// which is then stored on the row.
    async fn project_repository(&self, project_id: &str) -> Option<Repo> {
        type Project = (
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        );
        let project: Project = self
            .read({
                let project_id = project_id.to_owned();
                move |conn| {
                    conn.query_row(
                        "select repo_path, repo_provider, repo_owner, repo_name, repo_url, remote_name \
                         from projects where id = ?1 and deleted_at is null limit 1",
                        [project_id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
                    )
                    .optional()
                }
            })
            .await
            .flatten()?;
        let (repo_path, provider, owner, name, url, remote) = project;
        let filled = |v: &Option<String>| v.as_ref().is_some_and(|v| !v.is_empty());
        let (owner, name) = if provider.as_deref() == Some("github")
            && filled(&owner)
            && filled(&name)
            && filled(&url)
            && filled(&remote)
        {
            (owner?, name?)
        } else {
            let remote_url = self.git.origin_url(PathBuf::from(&repo_path)).await?;
            let parsed = crate::github_remote::parse_github_remote(&remote_url)?;
            let (id, stored) = (project_id.to_owned(), parsed.clone());
            self.write(move |tx| {
                tx.execute(
                    "update projects set repo_provider = 'github', repo_owner = ?2, repo_name = ?3, \
                     repo_url = ?4, remote_name = 'origin' where id = ?1",
                    params![id, stored.owner, stored.name, stored.url],
                )
            })
            .await;
            (parsed.owner, parsed.name)
        };
        let default_branch = self.git.default_branch(PathBuf::from(repo_path)).await;
        Some(Repo {
            owner,
            name,
            default_branch,
        })
    }

    /// Drops head=<default> pull requests this workspace picked up only after they had closed
    /// (past promotions such as main -> staging). One linked while open keeps its history row.
    async fn forget_past_promotion_links(&self, workspace_id: &str, project_id: &str, repo: &Repo) {
        let Some(default_branch) = repo.default_branch.clone() else {
            return;
        };
        let (workspace_id, project_id, owner, name) = (
            workspace_id.to_owned(),
            project_id.to_owned(),
            repo.owner.clone(),
            repo.name.clone(),
        );
        self.write(move |tx| {
            let stale: Vec<String> = {
                let mut statement = tx.prepare(
                    "select wpr.pull_request_id, wpr.linked_at, pr.merged_at \
                     from workspace_pull_requests wpr \
                     inner join pull_requests pr on wpr.pull_request_id = pr.id \
                     inner join workspaces w on wpr.workspace_id = w.id \
                     where wpr.workspace_id = ?1 and w.archived_at is null and pr.project_id = ?2 \
                     and pr.repo_owner = ?3 and pr.repo_name = ?4 and pr.head_branch = ?5 \
                     and pr.state not in ('open', 'draft')",
                )?;
                let rows = statement.query_map(
                    params![workspace_id, project_id, owner, name, default_branch],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<i64>>(2)?)),
                )?;
                rows.filter_map(Result::ok)
                    .filter(|(_, linked, merged)| merged.is_none_or(|m| m <= *linked))
                    .map(|(id, ..)| id)
                    .collect()
            };
            for id in stale {
                tx.execute(
                    "delete from workspace_pull_requests where workspace_id = ?1 and pull_request_id = ?2",
                    params![workspace_id, id],
                )?;
            }
            Ok(())
        })
        .await;
    }

    /// `fetchFromGitHub`: `gh` first, then the API unless `gh` could not reach GitHub, behind the
    /// gate. A probe (an explicit refresh) goes through a hold: its success reopens the gate.
    async fn from_github<T, G, A, AF>(
        self: &Arc<Self>,
        what: &str,
        probe: bool,
        via_gh: G,
        via_api: A,
    ) -> Result<T, Failure>
    where
        G: Future<Output = Result<T, Failure>>,
        A: FnOnce() -> AF,
        AF: Future<Output = Result<T, Failure>>,
    {
        if !probe {
            lock(&self.gate).assert_reachable(self.clock.now())?;
        }
        match via_gh.await {
            Ok(value) => {
                lock(&self.gate).record_success();
                return Ok(value);
            }
            Err(error) if gate::is_unreachable(&error) => {
                self.note_failure(&error);
                return Err(error);
            }
            Err(error) => warn(
                &format!("gh {what} failed; falling back to the API"),
                &error,
            ),
        }
        match via_api().await {
            Ok(value) => {
                lock(&self.gate).record_success();
                Ok(value)
            }
            Err(error) => {
                self.note_failure(&error);
                Err(error)
            }
        }
    }

    /// Trips the gate on a failure of this host's own, says so once per hold, and refreshes
    /// every project the moment the hold ends.
    fn note_failure(self: &Arc<Self>, error: &Failure) {
        let tripped = lock(&self.gate).record_failure(error, self.clock.now());
        let Some(tripped) = tripped.filter(|t| t.opened) else {
            return;
        };
        warn(
            &format!(
                "GitHub {}; holding GitHub lookups for {}s",
                tripped.reason.as_str(),
                (tripped.hold_ms as f64 / 1000.0).round()
            ),
            error,
        );
        let this = Arc::downgrade(self);
        let wait = Duration::from_millis((tripped.hold_ms + 1_000).max(0) as u64);
        let task = tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            if let Some(this) = this.upgrade() {
                this.refresh_eligible_projects().await;
            }
        });
        if let Some(old) = lock(&self.hold_recovery).replace(task.abort_handle()) {
            old.abort();
        }
    }

    /// `cachedGitHubFetch`: a lookup shared until its time is up, failures included, so polling
    /// does not storm GitHub; each failure in a row doubles that time. A lookup the gate held
    /// never reached GitHub and is dropped at once. A new fingerprint is a new lookup.
    fn cached<T, F>(
        &self,
        cache: &Lookups<T>,
        key: String,
        bypass: bool,
        fingerprint: Option<String>,
        fetch: F,
    ) -> Answer<T>
    where
        T: Clone + Send + Sync + 'static,
        F: FnOnce() -> BoxFuture<'static, Result<T, Failure>>,
    {
        let now = self.clock.now();
        let mut lookups = lock(cache);
        let current = lookups.get(&key).filter(|l| l.fingerprint == fingerprint);
        if let Some(lookup) = current
            && !bypass
        {
            let ttl = (LOOKUP_TTL_MS << lookup.failures.min(20)).min(LOOKUP_MAX_TTL_MS);
            if now - lookup.fetched_at < ttl {
                return lookup.answer.clone();
            }
        }
        let failures = current.map_or(0, |l| l.failures);
        let id = self.next_lookup.fetch_add(1, Ordering::Relaxed);
        let work = fetch();
        let (shared_cache, clock, entry_key) = (cache.clone(), self.clock.clone(), key.clone());
        let task = tokio::spawn(async move {
            let result = work.await;
            let mut lookups = lock(&shared_cache);
            if let Some(lookup) = lookups.get_mut(&entry_key).filter(|l| l.id == id) {
                match &result {
                    Ok(_) => lookup.failures = 0,
                    Err(error) if error.held => {
                        lookups.remove(&entry_key);
                    }
                    Err(_) => {
                        // From the failure: one that outlived its own backoff is not retried at once.
                        lookup.fetched_at = clock.now();
                        lookup.failures += 1;
                    }
                }
            }
            result
        });
        let answer = async move {
            task.await
                .unwrap_or_else(|e| Err(Failure::other(format!("lookup stopped: {e}"))))
        }
        .boxed()
        .shared();
        lookups.insert(
            key,
            Lookup {
                id,
                answer: answer.clone(),
                fetched_at: now,
                failures,
                fingerprint,
            },
        );
        answer
    }

    async fn by_head(
        self: &Arc<Self>,
        repo: &Repo,
        head: &HeadRef,
        bypass: bool,
    ) -> Result<Option<PullRequestNode>, Failure> {
        // The branch keeps its case: two case variants must not share an answer.
        let key = [
            repo.owner.to_lowercase(),
            repo.name.to_lowercase(),
            head.owner.to_lowercase(),
            head.repo.to_lowercase(),
            head.branch.clone(),
        ]
        .join("/");
        let (this, repo, head) = (self.clone(), repo.clone(), head.clone());
        let fetch = move || -> BoxFuture<'static, _> {
            Box::pin(async move {
                this.from_github(
                    "PR head lookup",
                    bypass,
                    query::by_head_gh(&this.gh, &repo.owner, &repo.name, &head),
                    || query::by_head_api(this.github.as_ref(), &repo.owner, &repo.name, &head),
                )
                .await
            })
        };
        self.cached(&self.heads, key, bypass, None, fetch).await
    }

    /// Review, checks and merge-queue state, one entry per pull request with its head as the
    /// fingerprint: a push fetches again at once, approvals on the same head ride the cache.
    async fn details(
        self: &Arc<Self>,
        repo: &Repo,
        node: &PullRequestNode,
        bypass: bool,
    ) -> Result<Details, Failure> {
        let key = format!(
            "{}/{}#{}",
            repo.owner.to_lowercase(),
            repo.name.to_lowercase(),
            node.number
        );
        let (this, repo, node) = (self.clone(), repo.clone(), node.clone());
        let fingerprint = Some(node.head_ref_oid.clone());
        let fetch = move || -> BoxFuture<'static, _> {
            Box::pin(async move {
                let (owner, name, number, sha) =
                    (&repo.owner, &repo.name, node.number, &node.head_ref_oid);
                let (gh, api, state) = (&this.gh, this.github.as_ref(), node.state);
                let (review, checks) = this
                    .from_github(
                        "PR review/check lookup",
                        bypass,
                        async move {
                            futures_util::try_join!(
                                query::review_gh(gh, owner, name, number, state),
                                query::checks_gh(gh, owner, name, sha),
                            )
                        },
                        move || async move {
                            futures_util::try_join!(
                                query::review_api(api, owner, name, number, state),
                                query::checks_api(api, owner, name, sha),
                            )
                        },
                    )
                    .await?;
                // Its own error boundary: only open, non-draft pull requests can be queued, and
                // older GitHub Enterprise schemas have no `mergeQueueEntry`.
                let mut in_merge_queue = None;
                if node.state == NodeState::Open && !node.is_draft {
                    match this
                        .from_github(
                            "PR merge-queue lookup",
                            bypass,
                            query::merge_queue_gh(gh, owner, name, number),
                            move || query::merge_queue_api(api, owner, name, number),
                        )
                        .await
                    {
                        Ok(queued) => in_merge_queue = Some(queued),
                        Err(error) => warn(
                            "failed to fetch PR merge-queue state",
                            format!("{owner}/{name}#{number}: {error}"),
                        ),
                    }
                }
                Ok(Details {
                    review,
                    checks,
                    in_merge_queue,
                })
            })
        };
        self.cached(&self.details, key, bypass, fingerprint, fetch)
            .await
    }

    /// One shallow page of a repository's open pull requests, only when a head lookup missed.
    async fn open_pull_requests(
        self: &Arc<Self>,
        repo: &Repo,
        bypass: bool,
    ) -> Result<Vec<PullRequestNode>, Failure> {
        let key = format!("{}/{}", repo.owner.to_lowercase(), repo.name.to_lowercase());
        let (this, repo) = (self.clone(), repo.clone());
        let fetch = move || -> BoxFuture<'static, _> {
            Box::pin(async move {
                this.from_github(
                    "open-PR sweep",
                    bypass,
                    query::open_gh(&this.gh, &repo.owner, &repo.name),
                    || query::open_api(this.github.as_ref(), &repo.owner, &repo.name),
                )
                .await
            })
        };
        self.cached(&self.open, key, bypass, None, fetch).await
    }

    async fn fetch_repo_pull_requests(
        self: &Arc<Self>,
        project_id: &str,
        repo: &Repo,
        wanted: &[(String, HeadRef)],
        bypass: bool,
    ) -> (HashMap<String, (String, bool)>, HashSet<String>) {
        let mut matched = HashMap::new();
        let mut failed = HashSet::new();
        if wanted.is_empty() {
            return (matched, failed);
        }
        let lookups = wanted.iter().map(|(key, head)| async move {
            (
                key.clone(),
                head.clone(),
                self.by_head(repo, head, bypass).await,
            )
        });
        let mut latest: Vec<(String, PullRequestNode)> = Vec::new();
        for (key, head, answer) in futures_util::future::join_all(lookups).await {
            match answer {
                Ok(Some(node)) if node.key().as_ref() == Some(&key) => latest.push((key, node)),
                Ok(_) => {}
                Err(error) => {
                    failed.insert(key);
                    warn(
                        "failed to fetch PR by head",
                        format!(
                            "{project_id} {}/{} {}:{}: {error}",
                            repo.owner, repo.name, head.owner, head.branch
                        ),
                    );
                }
            }
        }

        // GitHub's `head=` filter is case-sensitive on the branch: a workspace whose branch
        // casing drifted from the pull request's finds it in one sweep of the open ones.
        let unmatched: Vec<&String> = wanted
            .iter()
            .map(|(key, _)| key)
            .filter(|key| !latest.iter().any(|(k, _)| k == *key) && !failed.contains(*key))
            .collect();
        if !unmatched.is_empty() {
            match self.open_pull_requests(repo, bypass).await {
                Ok(nodes) => {
                    let mut by_lower: HashMap<String, &PullRequestNode> = HashMap::new();
                    for node in &nodes {
                        if let Some(key) = node.key() {
                            // Sorted by update, newest first: the first one per key wins.
                            by_lower.entry(key.to_lowercase()).or_insert(node);
                        }
                    }
                    for key in unmatched {
                        if let Some(node) = by_lower.get(&key.to_lowercase()) {
                            latest.push((key.clone(), (*node).clone()));
                        }
                    }
                }
                Err(error) => {
                    // As failed lookups, so links are kept through a passing failure.
                    failed.extend(unmatched.into_iter().cloned());
                    warn(
                        "open-PR sweep failed",
                        format!("{project_id} {}/{}: {error}", repo.owner, repo.name),
                    );
                }
            }
        }

        let now = self.clock.now();
        let details = latest.iter().map(|(_, node)| async move {
            match self.details(repo, node, bypass).await {
                Ok(details) => Some((node.number, details)),
                Err(error) => {
                    warn(
                        "failed to fetch PR review/check state",
                        format!("{}/{}#{}: {error}", repo.owner, repo.name, node.number),
                    );
                    None
                }
            }
        });
        let details: HashMap<i64, Details> = futures_util::future::join_all(details)
            .await
            .into_iter()
            .flatten()
            .collect();

        for (key, node) in latest {
            let details = details.get(&node.number).cloned();
            let (repo_row, project) = (repo.clone(), project_id.to_owned());
            let is_open = node.state == NodeState::Open;
            let written = self
                .write(move |tx| {
                    let existing = PullRequestRow::by_number(tx, &repo_row, node.number)?;
                    // A failed lookup keeps the last state known rather than blanking it.
                    let (checks, review, in_queue) = match details {
                        Some(d) => (
                            query::checks_and_status(d.checks).0,
                            query::row_review(d.review),
                            d.in_merge_queue,
                        ),
                        None => (
                            query::parse_checks_json(
                                existing.as_ref().and_then(|e| e.checks_json.as_deref()),
                            ),
                            query::coerce_review(
                                existing.as_ref().and_then(|e| e.review_decision.as_deref()),
                            ),
                            None,
                        ),
                    };
                    let in_queue = in_queue.unwrap_or_else(|| {
                        query::coerce_state(existing.as_ref().map(|e| e.state.as_str())) == "queued"
                    });
                    let fields = Fields {
                        project_id: project,
                        url: node.url.clone(),
                        title: node.title.clone(),
                        state: query::row_state(node.state, node.is_draft, in_queue).into(),
                        is_draft: node.is_draft,
                        head_branch: node.head_ref_name.clone(),
                        head_sha: node.head_ref_oid.clone(),
                        merged_at: node.merged_at,
                        review_decision: review.map(str::to_owned),
                        checks_status: query::status_of(&checks).into(),
                        checks_json: Value::Array(checks).to_string(),
                        last_fetched_at: Some(now),
                    };
                    upsert(tx, &repo_row, node.number, existing.as_ref(), fields, now)
                })
                .await;
            match written {
                Some(id) => {
                    matched.insert(key, (id, is_open));
                }
                // The original's refresh stops at a failed write; its links stay as they were.
                None => {
                    failed.insert(key);
                }
            }
        }
        (matched, failed)
    }

    /// A head lookup reaches only the pull request on a workspace's current branch. The ones it
    /// linked before are looked up by number until GitHub reports them closed or merged.
    async fn refresh_past_pull_requests(
        self: &Arc<Self>,
        repo: &Repo,
        workspace_ids: Vec<String>,
        refreshed: HashSet<String>,
        bypass: bool,
    ) {
        let (owner, name) = (repo.owner.clone(), repo.name.clone());
        let ids: Vec<String> = self
            .read(move |conn| {
                let sql = format!(
                    "select distinct pr.id from workspace_pull_requests wpr \
                     inner join pull_requests pr on wpr.pull_request_id = pr.id \
                     where wpr.workspace_id in ({}) and pr.repo_provider = 'github' \
                     and pr.repo_owner = ? and pr.repo_name = ? and pr.state in ('open', 'draft', 'queued')",
                    placeholders(workspace_ids.len())
                );
                let mut values = workspace_ids;
                values.extend([owner, name]);
                let mut statement = conn.prepare(&sql)?;
                let rows = statement.query_map(params_from_iter(values), |r| r.get(0))?;
                rows.collect()
            })
            .await
            .unwrap_or_default();
        let ids: Vec<String> = ids
            .into_iter()
            .filter(|id| !refreshed.contains(id))
            .collect();
        for batch in ids.chunks(PAST_PULL_REQUEST_BATCH) {
            let lookups = batch
                .iter()
                .map(|id| self.refresh_past_pull_request(repo, id.clone(), bypass));
            futures_util::future::join_all(lookups).await;
        }
    }

    async fn refresh_past_pull_request(
        self: &Arc<Self>,
        repo: &Repo,
        row_id: String,
        bypass: bool,
    ) {
        let existing = {
            let id = row_id.clone();
            self.read(move |conn| PullRequestRow::by_id(conn, &id))
                .await
                .flatten()
        };
        let Some(existing) = existing else {
            return;
        };
        let number = existing.pr_number;
        let started_at = self.clock.now();
        let key = format!(
            "{}/{}#{number}",
            repo.owner.to_lowercase(),
            repo.name.to_lowercase()
        );
        let (this, lookup_repo) = (self.clone(), repo.clone());
        let fetch = move || -> BoxFuture<'static, _> {
            Box::pin(async move {
                this.from_github(
                    "PR number lookup",
                    bypass,
                    query::by_number_gh(&this.gh, &lookup_repo.owner, &lookup_repo.name, number),
                    || {
                        query::by_number_api(
                            this.github.as_ref(),
                            &lookup_repo.owner,
                            &lookup_repo.name,
                            number,
                        )
                    },
                )
                .await
            })
        };
        let node = match self.cached(&self.numbers, key, bypass, None, fetch).await {
            Ok(Some(node)) if node.number == number => node,
            Ok(_) => return,
            Err(error) => {
                warn(
                    "failed to fetch past PR by number",
                    format!("{}/{}#{number}: {error}", repo.owner, repo.name),
                );
                return;
            }
        };
        let (repo, now) = (repo.clone(), self.clock.now());
        self.write(move |tx| {
            // A lookup that started earlier may finish later: it never overwrites a newer one.
            let Some(latest) = PullRequestRow::by_id(tx, &row_id)? else {
                return Ok(());
            };
            if !PAST_PULL_REQUEST_STATES.contains(&latest.state.as_str())
                || latest.last_fetched_at.unwrap_or(0) > started_at
            {
                return Ok(());
            }
            let head_changed = latest.head_sha != node.head_ref_oid;
            let fields = Fields {
                project_id: latest.project_id.clone(),
                url: node.url,
                title: node.title,
                state: query::row_state(node.state, node.is_draft, false).into(),
                is_draft: node.is_draft,
                head_branch: node.head_ref_name,
                head_sha: node.head_ref_oid,
                merged_at: node.merged_at,
                review_decision: query::coerce_review(latest.review_decision.as_deref())
                    .map(str::to_owned),
                checks_status: if head_changed {
                    "none".into()
                } else {
                    query::coerce_checks_status(latest.checks_status.as_deref()).to_owned()
                },
                checks_json: if head_changed {
                    "[]".into()
                } else {
                    latest.checks_json.clone().unwrap_or_else(|| "[]".into())
                },
                last_fetched_at: Some(now),
            };
            upsert(tx, &repo, number, Some(&latest), fields, now).map(drop)
        })
        .await;
    }
}

/// Only the base repository: a fork or `gh pr checkout` branch named `<default>` does not count.
fn tracks_base_default_branch(workspace: &WorkspaceRow, repo: &Repo) -> bool {
    let Some(default) = &repo.default_branch else {
        return false;
    };
    workspace
        .upstream_branch
        .as_ref()
        .or(workspace.branch.as_ref())
        == Some(default)
        && workspace
            .upstream_owner
            .as_ref()
            .is_some_and(|o| o.to_lowercase() == repo.owner.to_lowercase())
        && workspace
            .upstream_repo
            .as_ref()
            .is_some_and(|r| r.to_lowercase() == repo.name.to_lowercase())
}

/// `effectiveUpstreamKey`: a workspace that only tracks `origin/<default>` (branched off it,
/// never pushed) has no key; only the default branch's own workspace may take a head=<default>
/// pull request.
fn effective_key(workspace: &WorkspaceRow, repo: &Repo) -> Option<String> {
    if tracks_base_default_branch(workspace, repo) && workspace.branch != repo.default_branch {
        return None;
    }
    query::head_key(
        workspace.upstream_owner.as_deref(),
        workspace.upstream_repo.as_deref(),
        workspace
            .upstream_branch
            .as_deref()
            .or(workspace.branch.as_deref()),
    )
}

#[cfg(test)]
mod tests;
