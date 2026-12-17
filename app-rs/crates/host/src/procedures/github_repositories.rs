//! `project.listGitHubRepositories` (trpc/router/project/utils/github-repositories.ts, phase 13
//! wave 6): the repositories the user's `gh` login can reach, for "Clone from GitHub".
//!
//! Rust answers a full list. Any failure goes to the original, which then asks `gh` itself and
//! writes the error.

use serde_json::{Value, json};

use super::Answer;
use super::issues::{GH_MAX_OUTPUT, Gh, gh};
use crate::trpc::Output;

const PER_PAGE: usize = 100;

/// `parseGitHubRepositories` for one page; `None` where its schema refuses.
fn page(stdout: &[u8]) -> Option<Vec<Value>> {
    let entries: Vec<Value> = serde_json::from_slice(stdout).ok()?;
    entries
        .iter()
        .map(|entry| {
            let text = |key: &str| entry.get(key).and_then(Value::as_str);
            let (name, url) = (text("full_name")?, text("clone_url")?);
            reqwest::Url::parse(url).ok()?;
            Some(json!({ "fullName": name, "cloneUrl": url }))
        })
        .collect()
}

pub async fn list() -> Answer {
    let env = crate::git_env::tool_env().await;
    let mut repositories = Vec::new();
    for number in 1.. {
        let asked = format!("page={number}");
        let args = [
            "api",
            "--method",
            "GET",
            "user/repos",
            "-f",
            "affiliation=owner,collaborator,organization_member",
            "-f",
            "sort=updated",
            "-f",
            "per_page=100",
            "-f",
            &asked,
            "--jq",
            "map({full_name, clone_url})",
        ];
        let entries = match gh(&args, &env).await {
            Gh::Exited(out) if out.status.success() && out.stdout.len() <= GH_MAX_OUTPUT => {
                page(&out.stdout)
            }
            _ => None,
        };
        let Some(entries) = entries else {
            return Answer::Original;
        };
        let last = entries.len() < PER_PAGE;
        repositories.extend(entries);
        if last {
            break;
        }
    }
    Answer::Value(Output::json(Value::Array(repositories)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_read_as_the_schema_reads_it() {
        assert_eq!(
            page(br#"[{"full_name":"a/b","clone_url":"https://github.com/a/b.git","x":1}]"#),
            Some(vec![
                json!({ "fullName": "a/b", "cloneUrl": "https://github.com/a/b.git" })
            ])
        );
        assert_eq!(page(b"[]\n"), Some(vec![]));
        for refused in [
            "",
            "{}",
            r#"[{"full_name":"a/b"}]"#,
            r#"[{"full_name":"a/b","clone_url":"nope"}]"#,
        ] {
            assert_eq!(page(refused.as_bytes()), None, "{refused}");
        }
    }
}
