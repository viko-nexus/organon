//! The prompt's GitHub links as naming context (7-10d, `naming-links.ts`): the title and body of
//! at most two issues or pull requests the prompt links, through this host's GitHub calls.

use std::future::Future;
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;

use super::super::Ctx;
use crate::js;

const MAX_LINKS: usize = 2;
pub(super) const LOOKUP_TIMEOUT: Duration = Duration::from_secs(3);
const TITLE_MAX: usize = 300;
const BODY_MAX: usize = 1_200;

/// JavaScript's `\w` is ASCII only.
static URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"https://github\.com/([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+)/(?:pull|issues)/([0-9]+)")
        .expect("pattern")
});

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Reference {
    owner: String,
    repo: String,
    number: u64,
    /// How the prompt wrote it, so the model can connect the two.
    label: String,
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// `/(?<![\w/])#(\d+)\b/g`: `#123` with no word or `/` before it and no word after it.
fn bare_numbers(prompt: &str) -> Vec<(&str, &str)> {
    let mut found = Vec::new();
    for (at, _) in prompt.match_indices('#') {
        if prompt[..at]
            .chars()
            .next_back()
            .is_some_and(|c| is_word(c) || c == '/')
        {
            continue;
        }
        let rest = &prompt[at + 1..];
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits == 0 || rest[digits..].chars().next().is_some_and(is_word) {
            continue;
        }
        found.push((&prompt[at..at + 1 + digits], &rest[..digits]));
    }
    found
}

/// `findGitHubReferences`: full github.com URLs, and `#123` when the project has a GitHub repo to
/// resolve it against; each issue once, in the order first seen, the last label kept.
pub(super) fn find_references(prompt: &str, repo: Option<(&str, &str)>) -> Vec<Reference> {
    let mut found: Vec<Reference> = Vec::new();
    let mut set = |reference: Reference| {
        // `.` and `..` would make the API path another one, which the token is sent to.
        if [&reference.owner, &reference.repo]
            .iter()
            .any(|part| *part == "." || *part == "..")
        {
            return;
        }
        let same = |r: &&mut Reference| {
            (r.owner.as_str(), r.repo.as_str(), r.number)
                == (
                    reference.owner.as_str(),
                    reference.repo.as_str(),
                    reference.number,
                )
        };
        match found.iter_mut().find(same) {
            Some(slot) => *slot = reference,
            None => found.push(reference),
        }
    };
    for captures in URL.captures_iter(prompt) {
        // shortcut: a number past u64 is skipped, where the original asks GitHub for its float.
        let Ok(number) = captures[3].parse() else {
            continue;
        };
        set(Reference {
            owner: captures[1].to_owned(),
            repo: captures[2].to_owned(),
            number,
            label: captures[0].to_owned(),
        });
    }
    if let Some((owner, name)) = repo {
        for (label, digits) in bare_numbers(prompt) {
            let Ok(number) = digits.parse() else {
                continue;
            };
            set(Reference {
                owner: owner.to_owned(),
                repo: name.to_owned(),
                number,
                label: label.to_owned(),
            });
        }
    }
    found.truncate(MAX_LINKS);
    found
}

/// `resolveNamingLinks`: each lookup that answers within `timeout`, as `<label>: <title>` and
/// its body; `None` when none does. The token read counts in that time, as the original reads
/// it inside each lookup's race: naming never waits on GitHub longer.
pub(super) async fn resolve(
    ctx: &Ctx,
    token: impl Future<Output = Option<String>>,
    references: &[Reference],
    timeout: Duration,
) -> Option<String> {
    if references.is_empty() {
        return None;
    }
    let deadline = tokio::time::Instant::now() + timeout;
    let token = tokio::time::timeout_at(deadline, token)
        .await
        .ok()
        .flatten()?;
    let lookups = references.iter().map(|reference| {
        let token = token.as_str();
        async move {
            let lookup = super::super::github::issue(
                ctx,
                token,
                &reference.owner,
                &reference.repo,
                reference.number,
            );
            let data = tokio::time::timeout_at(deadline, lookup)
                .await
                .ok()
                .flatten()?;
            let title = data.get("title")?.as_str()?;
            let body = data
                .get("body")
                .and_then(|b| b.as_str())
                .filter(|b| !b.is_empty())
                .map(|b| format!("\n{}", js::slice_utf16(b, BODY_MAX)))
                .unwrap_or_default();
            Some(format!(
                "{}: {}{body}",
                reference.label,
                js::slice_utf16(title, TITLE_MAX)
            ))
        }
    });
    let lines: Vec<String> = futures_util::future::join_all(lookups)
        .await
        .into_iter()
        .flatten()
        .collect();
    println!(
        "[naming-links] resolved {}/{}",
        lines.len(),
        references.len()
    );
    (!lines.is_empty()).then(|| lines.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(prompt: &str, repo: Option<(&str, &str)>) -> Vec<(String, u64, String)> {
        find_references(prompt, repo)
            .into_iter()
            .map(|r| (format!("{}/{}", r.owner, r.repo), r.number, r.label))
            .collect()
    }

    #[test]
    fn references_are_found_as_the_original_finds_them() {
        let repo = Some(("acme", "app"));
        assert_eq!(
            labels("see https://github.com/a-b/c.d/pull/12 and #7", repo),
            [
                (
                    "a-b/c.d".into(),
                    12,
                    "https://github.com/a-b/c.d/pull/12".into()
                ),
                ("acme/app".into(), 7, "#7".into()),
            ]
        );
        // No repo: bare numbers name nothing.
        assert_eq!(labels("fix #7", None), []);
        // A word or `/` before, or a word after, is no reference.
        assert_eq!(
            labels("a#1 x/#2 #3a #4_ #5", repo),
            [("acme/app".into(), 5, "#5".into())]
        );
        // The same issue twice keeps its first place and its last label; at most two.
        assert_eq!(
            labels("#9 https://github.com/acme/app/issues/9 #1 #2", repo),
            [
                ("acme/app".into(), 9, "#9".into()),
                ("acme/app".into(), 1, "#1".into()),
            ]
        );
        assert_eq!(labels("https://github.com/é/x/pull/1", repo), []);
        // A path part GitHub forbids would ask another API path with the token.
        assert_eq!(
            labels(
                "https://github.com/../x/pull/1 https://github.com/a/./pull/2 https://github.com/a/.github/issues/3",
                None
            ),
            [(
                "a/.github".into(),
                3,
                "https://github.com/a/.github/issues/3".into()
            )]
        );
        assert_eq!(labels("#4", Some(("..", "x"))), []);
    }

    /// A token read past the budget skips the links, and nothing is asked of GitHub.
    #[tokio::test]
    async fn a_slow_token_read_skips_the_links() {
        let ctx = Ctx::from_env(|key| {
            (key == "ORGANON_GITHUB_API_URL").then(|| "http://127.0.0.1:9".to_owned())
        });
        let slow = async {
            tokio::time::sleep(Duration::from_secs(2)).await;
            Some("fake-token".to_owned())
        };
        let references = find_references("#7", Some(("acme", "app")));
        let began = std::time::Instant::now();
        let links = resolve(&ctx, slow, &references, Duration::from_millis(100)).await;
        assert_eq!(links, None);
        assert!(
            began.elapsed() < Duration::from_secs(1),
            "{:?}",
            began.elapsed()
        );
    }
}
