//! `pullRequests.createForWorkspace` (trpc/router/pull-requests/procedures/create-for-workspace.ts):
//! a GitHub pull request from the workspace's branch to its recorded base, or the default branch,
//! then the workspace's link refreshed so the Ship panel need not wait for the next sweep.

use percent_encoding::utf8_percent_encode;
use serde_json::{Map, Value, json};

use super::github::{CLIENT, PATH_VALUE, authorization, bare_token};
use super::workspace::find_workspace;
use super::{Answer, Ctx, read_db};
use crate::js;
use crate::trpc::{Call, Output, procedure_error};

const REFUSED: &str = "GitHub refused to create the pull request.";
/// `localCredentialRemedy("missing")`.
const NO_LOGIN: &str = "No GitHub login on this machine (the Organon integration doesn't cover this). Run `gh auth login`.";

/// `credentials.getToken("github.com")`; tests never reach a real login.
#[cfg(not(test))]
async fn token() -> Option<String> {
    crate::git_env::github_token().await
}

#[cfg(test)]
async fn token() -> Option<String> {
    Some("fake-token".into())
}

struct Input {
    workspace_id: String,
    title: String,
    body: Option<String>,
    draft: bool,
}

/// zod's `createInputSchema`; `None` for input it refuses.
fn input(call: &Call) -> Option<Input> {
    let input = super::input::object(call)?;
    let title = js::trim(input.get("title")?.as_str()?).to_owned();
    let body = match input.get("body") {
        None => None,
        Some(Value::String(body)) => Some(body.clone()),
        Some(_) => return None,
    };
    let draft = match input.get("draft") {
        None => false,
        Some(Value::Bool(draft)) => *draft,
        Some(_) => return None,
    };
    Some(Input {
        workspace_id: input.get("workspaceId")?.as_str()?.to_owned(),
        title: Some(title).filter(|t| !t.is_empty())?,
        body,
        draft,
    })
}

pub async fn create_for_workspace(ctx: Ctx, call: Call) -> Answer {
    let path = call.path.as_str();
    let refuse = |code: &str, message: &str| {
        let (shape, meta) = procedure_error(code, message, path);
        Answer::Error(shape, meta)
    };
    let Some(input) = input(&call) else {
        return Answer::Refused;
    };
    let id = input.workspace_id.clone();
    let Some(row) = read_db(&ctx, move |c| find_workspace(c, &id)).await else {
        return Answer::Refused;
    };
    let project_id = row
        .as_ref()
        .and_then(|r| r.get("projectId"))
        .and_then(Value::as_str)
        .filter(|p| !p.is_empty())
        .map(str::to_owned);
    let Some(project_id) = project_id else {
        return refuse(
            "BAD_REQUEST",
            "Workspace has no linked project, so there is no repository to open a pull request on",
        );
    };
    // A folder without git is refused as not a repository, where the original finds no branch.
    let worktree = match super::git::git_worktree(&ctx, input.workspace_id.clone(), path).await {
        Ok(worktree) => worktree,
        Err(Some(answer)) => return answer,
        Err(None) => return Answer::Refused,
    };

    let git = |args: Vec<String>| {
        let worktree = worktree.clone();
        async move {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let out = super::git::git(&worktree, &args).await.unwrap_or_default();
            js::trim(&out).to_owned()
        }
    };
    let head = git(vec![
        "rev-parse".into(),
        "--abbrev-ref".into(),
        "HEAD".into(),
    ])
    .await;
    if head.is_empty() || head == "HEAD" {
        return refuse(
            "BAD_REQUEST",
            "Cannot create a pull request from a detached HEAD",
        );
    }
    let configured = git(vec!["config".into(), format!("branch.{head}.base")]).await;
    let default = super::git::default_branch(&worktree).await;
    let base = Some(configured)
        .filter(|b| !b.is_empty())
        .or(default.filter(|b| !b.is_empty()))
        .unwrap_or_default();
    let base = js::trim(base.strip_prefix("origin/").unwrap_or(&base)).to_owned();
    if base.is_empty() {
        return refuse(
            "BAD_REQUEST",
            "Could not determine a base branch for the pull request",
        );
    }
    if base == head {
        let message =
            format!("Branch {head} is the base branch — nothing to open a pull request from");
        return refuse("BAD_REQUEST", &message);
    }

    let repo = match super::issue_search::resolve(&ctx, &project_id).await {
        Some(Ok(repo)) => repo,
        Some(Err(unresolved)) => return unresolved.answer(path),
        None => return Answer::Refused,
    };
    let Some(token) = token().await else {
        return refuse("PRECONDITION_FAILED", NO_LOGIN);
    };
    let mut body = json!({
        "title": input.title, "head": head, "base": base, "draft": input.draft,
    });
    if let Some(text) = input.body.filter(|b| !b.is_empty()) {
        body["body"] = json!(text);
    }
    let [owner, name] = [&repo.owner, &repo.name].map(|part| utf8_percent_encode(part, PATH_VALUE));
    let Some(client) = CLIENT.as_ref() else {
        return refuse("INTERNAL_SERVER_ERROR", REFUSED);
    };
    let sent = client
        .post(format!("{}/repos/{owner}/{name}/pulls", ctx.github_api_url))
        .header("accept", "application/vnd.github.v3+json")
        .header("authorization", authorization(bare_token(&token)))
        .header("content-type", "application/json; charset=utf-8")
        .body(body.to_string())
        .send()
        .await;
    // shortcut: a network failure is worded with the fallback, where Octokit wraps fetch's own
    // message; port that when someone needs the cause on screen.
    let Ok(response) = sent else {
        return refuse("INTERNAL_SERVER_ERROR", REFUSED);
    };
    let status = response.status().as_u16();
    let is_json = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().contains("json"));
    let text = response.text().await.unwrap_or_default();
    let data = if is_json {
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    } else {
        Value::String(text)
    };
    let created = (200..300)
        .contains(&status)
        .then(|| {
            Some((
                data.get("number")?.as_u64()?,
                data.get("html_url")?.as_str()?,
            ))
        })
        .flatten();
    let Some((number, url)) = created else {
        return rejection(status, &data, path);
    };

    // The pull request exists now: a failed refresh is logged and the sweep links it later.
    if let Some(runtime) = super::pull_request_runtime(&ctx) {
        runtime
            .refresh_by_workspaces(vec![input.workspace_id])
            .await;
    }
    Answer::Value(Output::json(json!({ "number": number, "url": url })))
}

/// `actionRejectionError(error, REFUSED)` for Octokit's `RequestError` from a GitHub answer.
fn rejection(status: u16, data: &Value, path: &str) -> Answer {
    let message = error_message(data);
    let message = if message.is_empty() {
        REFUSED
    } else {
        &message
    };
    let code = match status {
        405 | 409 => "CONFLICT",
        401 => "UNAUTHORIZED",
        403 => "FORBIDDEN",
        404 => "NOT_FOUND",
        422 => "BAD_REQUEST",
        _ => "INTERNAL_SERVER_ERROR",
    };
    let (shape, meta) = procedure_error(code, message, path);
    Answer::Error(shape, meta)
}

/// `toErrorMessage` (@octokit/request): GitHub's message, its errors and its documentation link.
fn error_message(data: &Value) -> String {
    let object: &Map<String, Value> = match data {
        Value::String(text) => return text.clone(),
        Value::Object(object) if object.contains_key("message") => object,
        other => return format!("Unknown error: {other}"),
    };
    let message = match &object["message"] {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let suffix = match object.get("documentation_url") {
        Some(Value::String(url)) => format!(" - {url}"),
        Some(other) => format!(" - {other}"),
        None => String::new(),
    };
    match object.get("errors") {
        Some(Value::Array(errors)) => {
            let errors: Vec<String> = errors.iter().map(Value::to_string).collect();
            format!("{message}: {}{suffix}", errors.join(", "))
        }
        _ => format!("{message}{suffix}"),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
    }

    /// A fake GitHub that records each create and answers the next of `answers`.
    async fn github(answers: Vec<(u16, Value)>) -> (String, Arc<Mutex<Vec<(String, Value)>>>) {
        use axum::{Json, extract::State, http::StatusCode, routing::post};
        type Shared = (
            Arc<Mutex<Vec<(String, Value)>>>,
            Arc<Mutex<Vec<(u16, Value)>>>,
        );
        let seen: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
        let state: Shared = (seen.clone(), Arc::new(Mutex::new(answers)));
        let app = axum::Router::new()
            .route(
                "/repos/{owner}/{repo}/pulls",
                post(
                    |State((seen, answers)): State<Shared>,
                     headers: axum::http::HeaderMap,
                     Json(body): Json<Value>| async move {
                        let auth = headers["authorization"].to_str().unwrap().to_owned();
                        seen.lock().unwrap().push((auth, body));
                        let (status, answer) = answers.lock().unwrap().remove(0);
                        (StatusCode::from_u16(status).unwrap(), Json(answer))
                    },
                ),
            )
            .with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{addr}"), seen)
    }

    fn error_of(answer: Answer) -> (Value, Value) {
        match answer {
            Answer::Error(shape, _) => (shape["data"]["code"].clone(), shape["message"].clone()),
            _ => panic!("no error"),
        }
    }

    #[tokio::test]
    async fn a_pull_request_opens_from_the_branch_to_its_base() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "one"]);
        git(
            &repo,
            &["remote", "add", "origin", "https://github.com/acme/app.git"],
        );
        git(&repo, &["checkout", "-q", "-b", "feature"]);
        git(&repo, &["config", "branch.feature.base", "origin/develop"]);
        let db = root.join("host.db");
        let migrations = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../app/packages/host-service/drizzle");
        crate::migrate::migrate(&db, &migrations, None, 1).unwrap();
        let repo_text = repo.to_str().unwrap();
        rusqlite::Connection::open(&db)
            .unwrap()
            .execute_batch(&format!(
                "insert into projects (id, name, repo_path, created_at) values ('p', 'App', '{repo_text}', 1);
                 insert into workspaces (id, project_id, worktree_path, branch, name, type, created_at, updated_at)
                   values ('w', 'p', '{repo_text}', 'feature', 'W', 'local', 1, 1),
                          ('lone', null, '{repo_text}', 'feature', 'L', 'local', 1, 1);"
            ))
            .unwrap();
        let exists = json!({"message": "Validation Failed", "errors": [{"resource": "PullRequest",
            "code": "custom", "message": "A pull request already exists"}],
            "documentation_url": "https://docs.github.com/rest"});
        let (api, seen) = github(vec![
            (
                201,
                json!({"number": 7, "html_url": "https://github.com/acme/app/pull/7"}),
            ),
            (422, exists),
        ])
        .await;
        let db_text = db.display().to_string();
        let ctx = super::super::tests::ctx(&[
            ("HOST_DB_PATH", &db_text),
            ("ORGANON_GITHUB_API_URL", &api),
        ]);
        let call = |input: Value| Call {
            path: "pullRequests.createForWorkspace".into(),
            input: Some(json!({ "json": input })),
        };
        let create = |title: &str, extra: Value| {
            let mut input = json!({"workspaceId": "w", "title": title});
            for (key, value) in extra.as_object().unwrap() {
                input[key] = value.clone();
            }
            create_for_workspace(ctx.clone(), call(input))
        };

        let made = create("  Ship it  ", json!({"body": "Why", "draft": true})).await;
        let Answer::Value(Output::Value { json: made, .. }) = made else {
            panic!("not answered");
        };
        assert_eq!(
            made,
            json!({"number": 7, "url": "https://github.com/acme/app/pull/7"})
        );
        assert_eq!(
            seen.lock().unwrap()[0],
            (
                "token fake-token".to_owned(),
                json!({"title": "Ship it", "head": "feature", "base": "develop", "draft": true, "body": "Why"})
            )
        );
        // GitHub's refusal, worded as Octokit words it.
        assert_eq!(
            error_of(create("Again", json!({})).await),
            (
                json!("BAD_REQUEST"),
                json!(
                    "Validation Failed: {\"resource\":\"PullRequest\",\"code\":\"custom\",\"message\":\"A pull request already exists\"} - https://docs.github.com/rest"
                )
            )
        );
        assert!(matches!(create("   ", json!({})).await, Answer::Refused));
        let lone = create_for_workspace(
            ctx.clone(),
            call(json!({"workspaceId": "lone", "title": "t"})),
        );
        assert_eq!(
            error_of(lone.await).1,
            "Workspace has no linked project, so there is no repository to open a pull request on"
        );
        git(&repo, &["config", "branch.feature.base", "feature"]);
        assert_eq!(
            error_of(create("t", json!({})).await).1,
            "Branch feature is the base branch — nothing to open a pull request from"
        );
        git(&repo, &["config", "--unset", "branch.feature.base"]);
        assert_eq!(
            error_of(create("t", json!({})).await).1,
            "Could not determine a base branch for the pull request"
        );
        git(&repo, &["checkout", "-q", "--detach"]);
        assert_eq!(
            error_of(create("t", json!({})).await).1,
            "Cannot create a pull request from a detached HEAD"
        );
        assert_eq!(seen.lock().unwrap().len(), 2, "GitHub was asked twice");
    }
}
