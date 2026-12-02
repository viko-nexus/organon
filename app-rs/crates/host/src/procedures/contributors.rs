//! `workspaceCreation.getRepoContributors`
//! (trpc/router/workspace-creation/procedures/get-repo-contributors.ts, wave 5-4b, first part):
//! the people who committed to a project's GitHub repository, for the pull request page's author
//! filter, read with the user's `gh` as `execGh` runs it.
//!
//! Rust answers what `gh api .../contributors` returns. Everything else goes to the original,
//! which then asks `gh` itself and falls back to Octokit: input its zod refuses, a project not
//! set up here or with no GitHub remote (its errors), `gh` missing, failing, past its time or
//! its output limit, and output its schema refuses. A list is kept 5 minutes per repository, as
//! the original keeps it; a call Rust forwards fills the original's list, not Rust's.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::issues::{Gh, gh};
use super::{Answer, Ctx};
use crate::trpc::{Call, Output};

/// `REPO_CONTRIBUTORS_CACHE_TTL_MS`.
const KEEP: Duration = Duration::from_secs(5 * 60);
/// `execGh`'s default output limit.
const GH_MAX_OUTPUT: usize = 10 * 1024 * 1024;

static LISTS: LazyLock<Mutex<HashMap<String, (Instant, Value)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// `execGh`'s value (trimmed stdout, `{}` when empty, JSON when it parses, else the text), then
/// `Array.isArray(raw) ? z.array(ghContributorSchema).parse(raw) : []`, without the bots. `None`
/// where the schema throws, or where Rust cannot tell how `JSON.parse` reads the text.
fn contributors(stdout: &[u8]) -> Option<Value> {
    let text = crate::js::trim(std::str::from_utf8(stdout).ok()?);
    let raw: Value = match serde_json::from_str(text) {
        Ok(raw) => raw,
        // Text `JSON.parse` might still read (deep nesting, a lone surrogate escape).
        Err(_) if text.starts_with('[') || text.starts_with('{') => return None,
        Err(_) => return Some(json!([])),
    };
    let Value::Array(items) = raw else {
        return Some(json!([]));
    };
    let mut logins = Vec::new();
    for item in &items {
        let item = item.as_object()?;
        let login = item.get("login")?.as_str()?;
        let kind = match item.get("type") {
            None => None,
            Some(Value::String(kind)) => Some(kind.as_str()),
            Some(_) => return None,
        };
        if kind != Some("Bot") {
            logins.push(json!({ "login": login }));
        }
    }
    Some(Value::Array(logins))
}

pub async fn get_repo_contributors(ctx: Ctx, call: Call) -> Answer {
    let Some(project_id) = super::input::object(&call).and_then(|input| {
        input
            .get("projectId")
            .and_then(Value::as_str)
            .map(str::to_owned)
    }) else {
        return Answer::Original;
    };
    let Some(Some((path, remote))) = super::pull_requests::live_project(&ctx, project_id).await
    else {
        return Answer::Original;
    };
    if path.is_empty() {
        return Answer::Original;
    }
    let Ok(Some(repo)) = super::pull_requests::github_repo(&path, remote.as_deref()).await else {
        return Answer::Original;
    };
    let key = format!("{}/{}", repo.owner.to_lowercase(), repo.name.to_lowercase());
    if let Some((at, list)) = LISTS.lock().unwrap().get(&key)
        && at.elapsed() < KEEP
    {
        return Answer::Value(Output::json(list.clone()));
    }
    let started = Instant::now();
    let endpoint = format!("repos/{}/{}/contributors", repo.owner, repo.name);
    let args = ["api", &endpoint, "-X", "GET", "-f", "per_page=100"];
    let Gh::Exited(out) = gh(&args, &crate::git_env::tool_env().await).await else {
        return Answer::Original;
    };
    if !out.status.success() || out.stdout.len() > GH_MAX_OUTPUT || out.stderr.len() > GH_MAX_OUTPUT
    {
        return Answer::Original;
    }
    let Some(list) = contributors(&out.stdout) else {
        return Answer::Original;
    };
    LISTS.lock().unwrap().insert(key, (started, list.clone()));
    Answer::Value(Output::json(list))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Option<Value> {
        contributors(text.as_bytes())
    }

    #[test]
    fn people_are_listed_and_bots_left_out() {
        assert_eq!(
            read(
                r#"[{"login":"ann","type":"User","id":1},{"login":"dependabot[bot]","type":"Bot"},{"login":"bo"}]"#
            ),
            Some(json!([{ "login": "ann" }, { "login": "bo" }]))
        );
    }

    #[test]
    fn what_is_not_a_list_answers_an_empty_one() {
        for text in [
            "",
            "  \n",
            "{}",
            r#"{"message":"x"}"#,
            "not json",
            "42",
            r#""s""#,
        ] {
            assert_eq!(read(text), Some(json!([])), "{text:?}");
        }
    }

    #[test]
    fn what_the_schema_refuses_goes_to_the_original() {
        for text in [
            r#"[{"type":"User"}]"#,
            r#"[{"login":1}]"#,
            r#"[{"login":"a","type":null}]"#,
            r#"["a"]"#,
            r#"[{"login":"\ud800"}]"#,
            "[1,",
        ] {
            assert_eq!(read(text), None, "{text:?}");
        }
        assert_eq!(contributors(&[0xff, b'[']), None);
    }
}
