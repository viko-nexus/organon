//! The PR steps of `workspaces.create`: `fetchPrMetadata` (workspaces.ts), and
//! `materializePrBranch`, `normalizePrBranchTracking` and `deleteMaterializedPrBranchIfSafe`
//! (pr-branch-materialize.ts) for a PR from the project's own repository. A fork's PR needs a
//! remote of its own, and stays the original's.

use std::time::Duration;

use serde_json::{Map, Value};

use super::super::git_write::run;
use super::super::issues::{Gh, gh_timed};
use crate::git_env::Env;
use crate::js;

/// `fetchPrMetadata`'s `execGh` timeout.
const VIEW_TIMEOUT: Duration = Duration::from_secs(30);
const VIEW_FIELDS: &str = "number,url,title,headRefName,headRefOid,baseRefName,headRepositoryOwner,headRepository,isCrossRepository,state";

/// What `create` reads of `fetchPrMetadata`'s answer.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PrMetadata {
    pub number: u64,
    /// `None` where gh gave no string: `input.name ?? prMetadata.title ?? NEW_WORKSPACE_NAME`.
    pub title: Option<String>,
    pub head_ref_name: String,
    pub head_ref_oid: String,
    pub base_ref_name: String,
    pub is_cross_repository: bool,
}

/// `fetchPrMetadata`: `gh pr view` in the project. `None` for the original: gh failed (its
/// error text is the original's to write), or answered a shape the original reads another way.
pub(super) async fn view(env: &Env, repo: &str, number: u64) -> Option<PrMetadata> {
    let number = number.to_string();
    let args = ["pr", "view", &number, "--json", VIEW_FIELDS];
    match gh_timed(&args, env, Some(repo), VIEW_TIMEOUT).await {
        Gh::Exited(out) if out.status.success() => parse_view(&out.stdout),
        _ => None,
    }
}

pub(super) fn parse_view(stdout: &[u8]) -> Option<PrMetadata> {
    let text = std::str::from_utf8(stdout).ok()?;
    let data: Map<String, Value> = serde_json::from_str(js::trim(text)).ok()?;
    let string = |key: &str| data.get(key).and_then(Value::as_str).map(str::to_owned);
    // `parsed.state.toLowerCase()` throws on anything else.
    string("state")?;
    let title = match data.get("title") {
        None | Some(Value::Null) => None,
        Some(Value::String(t)) => Some(t.clone()),
        Some(_) => return None,
    };
    let base_ref_name = match data.get("baseRefName") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(b)) => b.clone(),
        Some(_) => return None,
    };
    Some(PrMetadata {
        number: data.get("number")?.as_u64()?,
        title,
        head_ref_name: string("headRefName")?,
        head_ref_oid: string("headRefOid")?,
        base_ref_name,
        is_cross_repository: data.get("isCrossRepository")?.as_bool()?,
    })
}

/// Why the PR's branch was not prepared: the original's `CONFLICT` (a `PrBranchConflictError`)
/// or `INTERNAL_SERVER_ERROR`, with its message.
#[derive(Debug, PartialEq)]
pub(super) struct Failed {
    pub conflict: bool,
    pub message: String,
}

fn internal(message: String) -> Failed {
    Failed {
        conflict: false,
        message,
    }
}

fn conflict(message: String) -> Failed {
    Failed {
        conflict: true,
        message,
    }
}

/// `normalizeOid`.
pub(super) fn same_oid(a: &str, b: &str) -> bool {
    js::trim(a).to_lowercase() == js::trim(b).to_lowercase()
}

/// `revParseCommit`.
async fn rev_parse_commit(env: &Env, repo: &str, reference: &str) -> Result<String, String> {
    let out = run(
        env,
        repo,
        &["rev-parse", "--verify", &format!("{reference}^{{commit}}")],
    )
    .await?;
    let oid = js::trim(&out);
    if oid.len() < 40 || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!(
            "Expected {reference} to resolve to a commit, got \"{oid}\""
        ));
    }
    Ok(oid.to_owned())
}

/// `getLocalBranchHead`.
pub(super) async fn local_head(env: &Env, repo: &str, branch: &str) -> Option<String> {
    rev_parse_commit(env, repo, &format!("refs/heads/{branch}"))
        .await
        .ok()
}

/// `assertRefMatchesExpectedOid`.
async fn expect_head(env: &Env, repo: &str, reference: &str, head: &str) -> Result<String, String> {
    let oid = rev_parse_commit(env, repo, reference).await?;
    if !same_oid(&oid, head) {
        return Err(format!(
            "Fetched PR head {oid} did not match GitHub headRefOid {head}"
        ));
    }
    Ok(oid)
}

/// `PrBranchSource` for a same-repository PR: tracked on the project's remote.
struct Source {
    start_point: String,
    merge_ref: String,
    warning: Option<String>,
}

/// `resolvePrBranchSource` for a PR that is not cross-repository: the head branch, else the
/// `refs/pull/<n>/head` ref when that branch could not be fetched. `--` keeps a remote name git
/// would read as an option a name.
async fn resolve_source(
    env: &Env,
    repo: &str,
    remote: &str,
    pr: &PrMetadata,
) -> Result<Source, String> {
    let head = &pr.head_ref_name;
    let tracking = format!("refs/remotes/{remote}/{head}");
    let spec = format!("+refs/heads/{head}:{tracking}");
    let fetched = run(
        env,
        repo,
        &["fetch", "--no-tags", "--quiet", "--", remote, &spec],
    )
    .await;
    let synthetic = format!("refs/pull/{}/head", pr.number);
    let warning = match fetched {
        Ok(_) => {
            return Ok(Source {
                start_point: expect_head(env, repo, &tracking, &pr.head_ref_oid).await?,
                merge_ref: format!("refs/heads/{head}"),
                warning: None,
            });
        }
        Err(e) => format!(
            "The PR head branch \"{head}\" was unavailable from {remote}, so Organon fetched {synthetic} instead. Original error: {e}"
        ),
    };
    let fetch_ref = format!("refs/organon/pr-fetch/{}/head", pr.number);
    let spec = format!("+{synthetic}:{fetch_ref}");
    run(
        env,
        repo,
        &["fetch", "--no-tags", "--quiet", "--", remote, &spec],
    )
    .await?;
    Ok(Source {
        start_point: expect_head(env, repo, &fetch_ref, &pr.head_ref_oid).await?,
        merge_ref: synthetic,
        warning: Some(warning),
    })
}

/// `configureTrackingFromSource` without a fork remote: `branch.<b>.remote` and `.merge`.
async fn configure_tracking(
    env: &Env,
    repo: &str,
    branch: &str,
    remote: &str,
    source: &Source,
) -> Result<(), String> {
    run(
        env,
        repo,
        &["config", &format!("branch.{branch}.remote"), remote],
    )
    .await?;
    run(
        env,
        repo,
        &[
            "config",
            &format!("branch.{branch}.merge"),
            &source.merge_ref,
        ],
    )
    .await?;
    if let Some(warning) = &source.warning {
        eprintln!("[workspaces.create] {warning}");
    }
    Ok(())
}

fn points_elsewhere(branch: &str, oid: &str, head: &str) -> Failed {
    conflict(format!(
        "Local branch \"{branch}\" exists and points at {oid}, not PR head {head}"
    ))
}

/// `normalizePrBranchTracking`: the local branch at the PR's head, tracking its source.
pub(super) async fn normalize_tracking(
    env: &Env,
    repo: &str,
    branch: &str,
    remote: &str,
    pr: &PrMetadata,
) -> Result<(), Failed> {
    let source = resolve_source(env, repo, remote, pr)
        .await
        .map_err(internal)?;
    match local_head(env, repo, branch).await {
        None => Err(conflict(format!(
            "Local branch \"{branch}\" no longer exists while preparing PR #{}",
            pr.number
        ))),
        Some(oid) if !same_oid(&oid, &pr.head_ref_oid) => {
            Err(points_elsewhere(branch, &oid, &pr.head_ref_oid))
        }
        Some(_) => configure_tracking(env, repo, branch, remote, &source)
            .await
            .map_err(internal),
    }
}

/// `materializePrBranch`: the local branch at the PR's head, made when missing. `Ok(true)` when
/// this made it (`createdBranch`).
pub(super) async fn materialize(
    env: &Env,
    repo: &str,
    branch: &str,
    remote: &str,
    pr: &PrMetadata,
) -> Result<bool, Failed> {
    let head = pr.head_ref_oid.as_str();
    let source = resolve_source(env, repo, remote, pr)
        .await
        .map_err(internal)?;
    if let Some(oid) = local_head(env, repo, branch).await {
        if !same_oid(&oid, head) {
            return Err(points_elsewhere(branch, &oid, head));
        }
        configure_tracking(env, repo, branch, remote, &source)
            .await
            .map_err(internal)?;
        return Ok(false);
    }
    let made = run(
        env,
        repo,
        &["branch", "--no-track", "--", branch, &source.start_point],
    )
    .await;
    if let Err(e) = made {
        // Made by someone else meanwhile.
        return match local_head(env, repo, branch).await {
            Some(oid) if same_oid(&oid, head) => {
                configure_tracking(env, repo, branch, remote, &source)
                    .await
                    .map_err(internal)?;
                Ok(false)
            }
            Some(oid) => Err(points_elsewhere(branch, &oid, head)),
            None => Err(internal(e)),
        };
    }
    if let Err(e) = configure_tracking(env, repo, branch, remote, &source).await {
        return Err(match delete_if_safe(env, repo, branch, head).await {
            Ok(_) => internal(e),
            Err(cleanup) => internal(format!(
                "Failed to materialize PR branch \"{branch}\": {e}. Failed to roll back created branch: {cleanup}"
            )),
        });
    }
    Ok(true)
}

/// `deleteMaterializedPrBranchIfSafe`: only while the branch is still at the PR's head.
pub(super) async fn delete_if_safe(
    env: &Env,
    repo: &str,
    branch: &str,
    head: &str,
) -> Result<bool, String> {
    match local_head(env, repo, branch).await {
        Some(oid) if same_oid(&oid, head) => {
            run(env, repo, &["branch", "-D", "--", branch]).await?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_is_read_as_the_original_reads_it() {
        let full = br#"{"number":7,"url":"u","title":"Fix it","headRefName":"fix/it","headRefOid":"ab","baseRefName":"main","headRepositoryOwner":{"login":"me"},"headRepository":{"name":"r"},"isCrossRepository":false,"state":"OPEN"}"#;
        assert_eq!(
            parse_view(full),
            Some(PrMetadata {
                number: 7,
                title: Some("Fix it".into()),
                head_ref_name: "fix/it".into(),
                head_ref_oid: "ab".into(),
                base_ref_name: "main".into(),
                is_cross_repository: false,
            })
        );
        let bare = br#"{"number":7,"headRefName":"h","headRefOid":"ab","isCrossRepository":true,"state":"open"}"#;
        let bare = parse_view(bare).unwrap();
        assert_eq!((bare.title, bare.base_ref_name), (None, String::new()));
        // `state.toLowerCase()` would throw, and a string is not JSON the original reads.
        let stateless =
            br#"{"number":7,"headRefName":"h","headRefOid":"ab","isCrossRepository":false}"#;
        assert_eq!(parse_view(stateless), None);
        assert_eq!(parse_view(b"not json"), None);
    }
}
