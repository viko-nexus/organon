//! `issues.getContent` (trpc/router/issues/procedures/get-content.ts, wave 5-2): one issue, read
//! with the user's `gh` in the login shell's environment, as `execGh` runs it.
//!
//! Rust answers the issue, a `gh` that exits with an error, and a missing `gh`. The rest goes to
//! the original, which then asks `gh` itself: input its zod refuses, a project not set up here
//! or with no GitHub remote (its errors), `gh` past its time or its output limit, and output
//! the original's schema refuses (a `ZodError`'s text is the original's to write).

use std::process::Stdio;
use std::time::Duration;

use serde_json::{Map, Value, json};

use super::{Answer, Ctx};
use crate::git_env::Env;
use crate::trpc::{Call, Output, procedure_error};

/// `Number.MAX_SAFE_INTEGER`: zod's `int()` refuses past it.
const MAX_SAFE: i64 = 9_007_199_254_740_991;
/// `execGh`'s limits: 10 seconds, and 10 MB on each of stdout and stderr.
const GH_TIMEOUT: Duration = Duration::from_secs(10);
pub(super) const GH_MAX_OUTPUT: usize = 10 * 1024 * 1024;
const FIELDS: &str = "number,title,body,url,state,author,createdAt,updatedAt";

pub(super) enum Gh {
    /// `gh` ran to its end.
    Exited(std::process::Output),
    /// No `gh` on the environment's `PATH`: Node's `spawn gh ENOENT`.
    Missing,
    /// It could not start for another reason, or ran past its time.
    Failed,
}

/// `execFile("gh", args, { env, timeout: 10_000 })`. The host's own secrets are left out, as
/// they are for git.
pub(super) async fn gh(args: &[&str], env: &Env) -> Gh {
    gh_in(args, env, None).await
}

/// As `gh`, run in `cwd` when given (`execGh`'s `cwd` option).
pub(super) async fn gh_in(args: &[&str], env: &Env, cwd: Option<&str>) -> Gh {
    gh_timed(args, env, cwd, GH_TIMEOUT).await
}

/// As `gh_in`, with `execGh`'s `timeout` option.
pub(super) async fn gh_timed(args: &[&str], env: &Env, cwd: Option<&str>, timeout: Duration) -> Gh {
    let mut command = tokio::process::Command::new("gh");
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    command
        .args(args)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    for key in crate::git_binary::PRIVATE_ENV {
        command.env_remove(key);
    }
    match tokio::time::timeout(timeout, command.output()).await {
        Ok(Ok(output)) => Gh::Exited(output),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => Gh::Missing,
        _ => Gh::Failed,
    }
}

/// `ghIssueContentSchema.parse` and the answer the original builds from it; `None` where the
/// schema refuses. Numbers that are not safe integers and states outside ASCII go to the
/// original too: JavaScript writes and lower-cases those its own way.
fn issue_content(stdout: &[u8]) -> Option<Output> {
    let text = std::str::from_utf8(stdout).ok()?;
    let data: Map<String, Value> = serde_json::from_str(crate::js::trim(text)).ok()?;
    let string = |key: &str| data.get(key).and_then(Value::as_str);
    // `.optional()`: absent is `undefined`; `null` or another type is refused.
    let optional = |key: &str| match data.get(key) {
        None => Some(None),
        Some(Value::String(s)) => Some(Some(s.as_str())),
        Some(_) => None,
    };
    let number = data
        .get("number")
        .and_then(Value::as_i64)
        .filter(|n| n.unsigned_abs() <= MAX_SAFE.unsigned_abs())?;
    let (title, url, state) = (string("title")?, string("url")?, string("state")?);
    let body = match data.get("body") {
        None | Some(Value::Null) => "",
        Some(Value::String(s)) => s,
        Some(_) => return None,
    };
    let author = match data.get("author") {
        None => Value::Null,
        Some(Value::Object(a)) => json!(a.get("login").and_then(Value::as_str)?),
        Some(_) => return None,
    };
    let (created, updated) = (optional("createdAt")?, optional("updatedAt")?);
    if !state.is_ascii() {
        return None;
    }
    let mut output = Output::json(json!({
        "number": number,
        "title": title,
        "body": body,
        "url": url,
        "state": state.to_ascii_lowercase(),
        "author": author,
        "createdAt": created,
        "updatedAt": updated,
    }));
    for (key, value) in [("createdAt", created), ("updatedAt", updated)] {
        if value.is_none() {
            output = output.with_undefined(key);
        }
    }
    Some(output)
}

pub async fn get_content(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = super::input::object(&call) else {
        return Answer::Original;
    };
    let (Some(project_id), Some(number)) = (
        input
            .get("projectId")
            .and_then(Value::as_str)
            .map(str::to_owned),
        input
            .get("issueNumber")
            .and_then(Value::as_i64)
            .filter(|n| (1..=MAX_SAFE).contains(n)),
    ) else {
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
    let issue = number.to_string();
    let target = format!("{}/{}", repo.owner, repo.name);
    let args = ["issue", "view", &issue, "--repo", &target, "--json", FIELDS];
    let failed = |detail: &str| {
        let message = format!("Failed to fetch issue #{number}: {detail}");
        let (shape, meta) = procedure_error("INTERNAL_SERVER_ERROR", &message, &call.path);
        Answer::Error(shape, meta)
    };
    match gh(&args, &crate::git_env::tool_env().await).await {
        Gh::Missing => failed("spawn gh ENOENT"),
        Gh::Failed => Answer::Original,
        Gh::Exited(out) if out.stdout.len() > GH_MAX_OUTPUT || out.stderr.len() > GH_MAX_OUTPUT => {
            Answer::Original
        }
        // Node's `execFile` error: the command, then stderr as UTF-8.
        Gh::Exited(out) if !out.status.success() => match String::from_utf8(out.stderr) {
            Ok(stderr) => failed(&format!("Command failed: gh {}\n{stderr}", args.join(" "))),
            Err(_) => Answer::Original,
        },
        Gh::Exited(out) => issue_content(&out.stdout).map_or(Answer::Original, Answer::Value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content(text: &str) -> Option<Output> {
        issue_content(text.as_bytes())
    }

    #[test]
    fn an_issue_is_answered_as_the_original_builds_it() {
        let full = r#" {"number":1,"title":"T","body":"B","url":"u","state":"OPEN","author":{"login":"octo","id":"x"},"createdAt":"c","updatedAt":"d","extra":1}
"#;
        assert_eq!(
            content(full),
            Some(Output::json(
                json!({ "number": 1, "title": "T", "body": "B", "url": "u",
                "state": "open", "author": "octo", "createdAt": "c", "updatedAt": "d" })
            ))
        );
        let bare = r#"{"number":2,"title":"T","body":null,"url":"u","state":"Closed"}"#;
        assert_eq!(
            content(bare),
            Some(
                Output::json(json!({ "number": 2, "title": "T", "body": "", "url": "u",
                    "state": "closed", "author": null, "createdAt": null, "updatedAt": null }))
                .with_undefined("createdAt")
                .with_undefined("updatedAt")
            )
        );
    }

    #[test]
    fn what_the_schema_refuses_goes_to_the_original() {
        for refused in [
            "",
            "not json",
            "[1]",
            r#"{"title":"T","url":"u","state":"open"}"#,
            r#"{"number":1.5,"title":"T","url":"u","state":"open"}"#,
            r#"{"number":1,"title":"T","url":"u","state":"open","author":null}"#,
            r#"{"number":1,"title":"T","url":"u","state":"open","author":{}}"#,
            r#"{"number":1,"title":"T","url":"u","state":"open","createdAt":null}"#,
            r#"{"number":1,"title":"T","url":"u","state":"open","body":5}"#,
            r#"{"number":1,"title":"T","url":"u","state":"ÖPEN"}"#,
        ] {
            assert!(content(refused).is_none(), "{refused}");
        }
    }

    #[tokio::test]
    async fn gh_runs_on_the_given_path_only() -> std::io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        let script = dir.path().join("gh");
        std::fs::write(
            &script,
            "#!/bin/sh\necho \"$1 $2\"; echo oops >&2; exit 3\n",
        )?;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
        let env = |path: &str| Env::from([("PATH".to_owned(), path.to_owned())]);
        let Gh::Exited(out) = gh(&["issue", "view"], &env(&dir.path().to_string_lossy())).await
        else {
            panic!("gh did not run");
        };
        assert_eq!(out.status.code(), Some(3));
        assert_eq!(out.stdout, b"issue view\n");
        assert_eq!(out.stderr, b"oops\n");
        let empty = tempfile::tempdir()?;
        assert!(matches!(
            gh(&["api"], &env(&empty.path().to_string_lossy())).await,
            Gh::Missing
        ));
        Ok(())
    }
}
