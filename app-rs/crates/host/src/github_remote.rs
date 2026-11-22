//! Port of `parseGitHubRemote` from `app/packages/shared/src/github-remote.ts`.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitHubRemote {
    pub owner: String,
    pub name: String,
    pub url: String,
}

static PATTERNS: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    // INFALLIBLE: constant patterns, covered by the tests below.
    let compile = |pattern: &str| Regex::new(pattern).expect("valid GitHub remote pattern");
    [
        compile(r"^git@github\.com:(?<owner>[^/]+)/(?<name>[^/]+?)(?:\.git)?$"),
        compile(r"^ssh://git@github\.com/(?<owner>[^/]+)/(?<name>[^/]+?)(?:\.git)?$"),
        compile(
            r"^https://(?:[^@/?#\\]+@)?github\.com/(?<owner>[^/?#\\]+)/(?<name>[^/?#\\]+?)(?:\.git)?/?$",
        ),
    ]
});

/// JavaScript's `String.prototype.trim` also strips U+FEFF, which Rust's `trim` keeps.
fn js_trim(value: &str) -> &str {
    value.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

pub fn parse_github_remote(remote_url: &str) -> Option<GitHubRemote> {
    let trimmed = js_trim(remote_url);
    PATTERNS.iter().find_map(|pattern| {
        let captures = pattern.captures(trimmed)?;
        let owner = captures.name("owner")?.as_str();
        let name = captures.name("name")?.as_str();
        if owner.is_empty() || name.is_empty() {
            return None;
        }
        Some(GitHubRemote {
            owner: owner.to_owned(),
            name: name.to_owned(),
            url: format!("https://github.com/{owner}/{name}"),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acme_foo() -> GitHubRemote {
        GitHubRemote {
            owner: "acme".into(),
            name: "foo".into(),
            url: "https://github.com/acme/foo".into(),
        }
    }

    // Cases from app/packages/shared/src/github-remote.test.ts.
    #[test]
    fn accepts_https_remotes_with_userinfo_and_drops_it() {
        for url in [
            "https://someone@github.com/acme/foo.git",
            "https://someone:ghp_x@github.com/acme/foo",
        ] {
            assert_eq!(parse_github_remote(url), Some(acme_foo()), "{url}");
        }
    }

    #[test]
    fn rejects_https_remotes_with_query_fragment_or_backslash() {
        for url in [
            "https://example.com?next=@github.com/acme/foo.git",
            "https://example.com#@github.com/acme/foo",
            "https://example.com\\@github.com/acme/foo",
            "https://github.com/acme?next/foo",
            "https://github.com/acme/foo#bar",
        ] {
            assert_eq!(parse_github_remote(url), None, "{url}");
        }
    }

    #[test]
    fn accepts_ssh_forms_and_surrounding_whitespace() {
        for url in [
            "git@github.com:acme/foo.git",
            "ssh://git@github.com/acme/foo",
            "  https://github.com/acme/foo/\n",
            "\u{feff}git@github.com:acme/foo",
        ] {
            assert_eq!(parse_github_remote(url), Some(acme_foo()), "{url:?}");
        }
    }

    #[test]
    fn rejects_other_hosts() {
        assert_eq!(parse_github_remote("git@gitlab.com:acme/foo.git"), None);
    }
}
