//! How the pull request runtime reads a failed GitHub call, and the hold it puts on every call
//! when the failure is this host's own (runtime/pull-requests/utils/github-availability and
//! github-errors). Unreachable, rate limited and a refused credential hold every lookup until
//! the hold ends or a call succeeds; other answers from GitHub are the caches' to back off.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

const BASE_BLOCK_MS: i64 = 60_000;
const MAX_BLOCK_MS: i64 = 30 * 60_000;
const RATE_LIMIT_DEFAULT_HOLD_MS: i64 = 5 * 60_000;
/// GitHub's window is an hour; a reset further out than that is a clock skew.
const RATE_LIMIT_MAX_HOLD_MS: i64 = 65 * 60_000;
/// Just past the reset, so the first call after it is not a second 403.
const RATE_LIMIT_RESET_SLACK_MS: i64 = 5_000;
const MAX_DETAIL_CHARS: usize = 200;

/// Codes that mean the request never reached GitHub.
const UNREACHABLE_CODES: [&str; 10] = [
    "ECONNREFUSED",
    "ECONNRESET",
    "ETIMEDOUT",
    "ENOTFOUND",
    "EAI_AGAIN",
    "EHOSTUNREACH",
    "ENETUNREACH",
    "UND_ERR_CONNECT_TIMEOUT",
    "UND_ERR_HEADERS_TIMEOUT",
    "UND_ERR_SOCKET",
];

// INFALLIBLE: constant patterns, covered by the tests below.
static UNREACHABLE_TEXT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)error connecting to|check your internet connection|no such host|dial tcp|i/o timeout|connect timeout|tls handshake timeout|network is unreachable|connection refused|connection reset|getaddrinfo",
    )
    .expect("valid pattern")
});
static RATE_LIMIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)rate limit").expect("valid pattern"));
static RESET_IN_TEXT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)x-ratelimit-reset[:=\s]+([0-9]{9,11})").expect("valid pattern")
});
static BAD_CREDENTIALS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)bad credentials|\bHTTP 401\b").expect("valid pattern"));
static NO_LOGIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)gh auth login|authentication required|not logged into any GitHub hosts")
        .expect("valid pattern")
});
static REQUEST_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^[A-Za-z]+ "[^"]*": "#).expect("valid pattern"));
static SOCKET_ERROR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:read|write|dial) (?:tcp|udp)\b.*: (.+)$").expect("valid pattern")
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Unreachable,
    RateLimited,
    Auth,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::RateLimited => "rate-limited",
            Self::Auth => "auth",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Unreachable => "GitHub is unreachable from this host",
            Self::RateLimited => "GitHub API rate limit exceeded for this host's credential",
            Self::Auth => "GitHub rejected this host's credential",
        }
    }
}

/// A failed GitHub call, with the fields the original reads off its errors: `gh`'s exit as
/// `execFile` reports it, Octokit's status and rate-limit header, a transport code.
#[derive(Clone, Debug, Default)]
pub struct Failure {
    pub message: String,
    pub stderr: Option<String>,
    pub stdout: Option<String>,
    /// `gh`'s exit code.
    pub exit_code: Option<i32>,
    /// `gh` was killed at its time limit.
    pub killed: bool,
    /// A transport code such as `ENOTFOUND`.
    pub code: Option<&'static str>,
    /// The HTTP status GitHub answered with.
    pub status: Option<u16>,
    /// The `x-ratelimit-reset` header.
    pub rate_limit_reset: Option<Box<str>>,
    /// No credential was found.
    pub no_token: bool,
    /// The gate held the call: nothing was asked of GitHub.
    pub held: bool,
}

impl Failure {
    pub fn other(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            ..Self::default()
        }
    }

    fn held(reason: Reason, retry_after_ms: i64) -> Self {
        Self {
            message: format!(
                "{}; skipping the lookup for {}s",
                reason.description(),
                (retry_after_ms + 999) / 1000
            ),
            held: true,
            ..Self::default()
        }
    }

    fn text(&self) -> String {
        [Some(self.message.as_str()), self.stderr.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// `isGitHubUnreachableError`.
pub fn is_unreachable(error: &Failure) -> bool {
    error
        .code
        .is_some_and(|code| UNREACHABLE_CODES.contains(&code))
        || error.killed
        || UNREACHABLE_TEXT.is_match(&error.text())
}

/// `isGithubRateLimitError`.
pub fn is_rate_limited(error: &Failure) -> bool {
    RATE_LIMIT.is_match(&error.text()) && matches!(error.status, None | Some(403 | 429))
}

/// JavaScript's `parseInt(text, 10)`: leading digits after optional space and sign.
fn parse_int(text: &str) -> Option<i64> {
    let text = crate::js::trim(text);
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    digits[..end].parse::<i64>().ok().map(|n| sign * n)
}

/// `parseRateLimitReset`, in epoch milliseconds.
pub fn rate_limit_reset_ms(error: &Failure) -> Option<i64> {
    if let Some(epoch) = error.rate_limit_reset.as_deref().and_then(parse_int)
        && epoch > 0
    {
        return Some(epoch * 1000);
    }
    let text = error.text();
    let epoch: i64 = RESET_IN_TEXT
        .captures(&text)?
        .get(1)?
        .as_str()
        .parse()
        .ok()?;
    Some(epoch * 1000)
}

/// `isGithubAuthError` or `isGithubMissingAuthError`.
fn is_auth(error: &Failure) -> bool {
    let text = error.text();
    error.status == Some(401)
        || BAD_CREDENTIALS.is_match(&text)
        || error.no_token
        || NO_LOGIN.is_match(&text)
}

/// `classifyGitHubHold`.
pub fn classify(error: &Failure) -> Option<Reason> {
    if is_unreachable(error) {
        Some(Reason::Unreachable)
    } else if is_rate_limited(error) {
        Some(Reason::RateLimited)
    } else if is_auth(error) {
        Some(Reason::Auth)
    } else {
        None
    }
}

fn first_line(text: &str) -> &str {
    text.split('\n')
        .map(crate::js::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
}

/// One line for the hover, without the request and socket addresses `gh` puts first.
fn clean_line(line: &str) -> String {
    let cause = REQUEST_PREFIX.replace(line, "");
    let cause = SOCKET_ERROR
        .captures(&cause)
        .and_then(|c| c.get(1))
        .map_or(cause.as_ref(), |m| m.as_str());
    cause.chars().take(MAX_DETAIL_CHARS).collect()
}

/// `describeGitHubFailure`.
pub fn describe(error: &Failure) -> String {
    if error.killed {
        return "gh did not answer before its timeout".into();
    }
    let stderr = first_line(error.stderr.as_deref().unwrap_or(""));
    if !stderr.is_empty() {
        return clean_line(stderr);
    }
    clean_line(first_line(&error.message))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hold {
    pub reason: Reason,
    /// When the failure that opened the hold happened, epoch ms.
    pub since: i64,
    /// When the next call may go through, epoch ms.
    pub until: i64,
    pub detail: String,
}

impl Hold {
    /// `GitHubAvailabilityStatus`, as the original answers it.
    pub fn json(&self) -> Value {
        json!({
            "reason": self.reason.as_str(),
            "since": self.since,
            "until": self.until,
            "detail": self.detail,
        })
    }
}

/// What `record_failure` found: the hold in force, and whether this failure opened it.
#[derive(Debug, PartialEq, Eq)]
pub struct Tripped {
    pub reason: Reason,
    pub hold_ms: i64,
    pub opened: bool,
}

/// `GitHubAvailabilityGate`.
#[derive(Debug, Default)]
pub struct Gate {
    streak: u32,
    hold: Option<Hold>,
}

impl Gate {
    pub fn retry_after_ms(&self, now: i64) -> i64 {
        self.hold.as_ref().map_or(0, |h| (h.until - now).max(0))
    }

    pub fn status(&self, now: i64) -> Option<Hold> {
        self.hold.clone().filter(|_| self.retry_after_ms(now) > 0)
    }

    pub fn assert_reachable(&self, now: i64) -> Result<(), Failure> {
        let wait = self.retry_after_ms(now);
        match &self.hold {
            Some(hold) if wait > 0 => Err(Failure::held(hold.reason, wait)),
            _ => Ok(()),
        }
    }

    /// `None` when GitHub answered and the gate stays out of it. Failures of one outage that were
    /// already in flight neither extend the hold nor report it again.
    pub fn record_failure(&mut self, error: &Failure, now: i64) -> Option<Tripped> {
        let reason = classify(error)?;
        if let Some(hold) = self.hold.as_ref().filter(|h| h.until > now) {
            return Some(Tripped {
                reason: hold.reason,
                hold_ms: hold.until - now,
                opened: false,
            });
        }
        let hold_ms = if reason == Reason::RateLimited {
            match rate_limit_reset_ms(error) {
                Some(reset) if reset > now => {
                    (reset - now + RATE_LIMIT_RESET_SLACK_MS).min(RATE_LIMIT_MAX_HOLD_MS)
                }
                _ => RATE_LIMIT_DEFAULT_HOLD_MS,
            }
        } else {
            self.streak += 1;
            let doublings = self.streak.saturating_sub(1).min(20);
            (BASE_BLOCK_MS << doublings).min(MAX_BLOCK_MS)
        };
        self.hold = Some(Hold {
            reason,
            since: now,
            until: now + hold_ms,
            detail: describe(error),
        });
        Some(Tripped {
            reason,
            hold_ms,
            opened: true,
        })
    }

    pub fn record_success(&mut self) {
        self.streak = 0;
        self.hold = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gh_failure(stderr: &str) -> Failure {
        Failure {
            message: format!("Command failed: gh api\n{stderr}"),
            stderr: Some(stderr.into()),
            exit_code: Some(1),
            ..Failure::default()
        }
    }

    #[test]
    fn unreachable_reads_codes_timeouts_and_gh_prose() {
        let code = Failure {
            code: Some("ENOTFOUND"),
            ..Failure::other("fetch failed")
        };
        assert!(is_unreachable(&code));
        let killed = Failure {
            killed: true,
            ..Failure::other("Command failed")
        };
        assert!(is_unreachable(&killed));
        assert!(is_unreachable(&gh_failure(
            "error connecting to api.github.com\ncheck your internet connection"
        )));
        assert!(!is_unreachable(&gh_failure("gh: Not Found (HTTP 404)")));
        assert!(!is_unreachable(&Failure {
            code: Some("ENOENT"),
            ..Failure::other("spawn gh ENOENT")
        }));
    }

    #[test]
    fn holds_are_classified_as_the_original_classifies_them() {
        let limited = Failure {
            status: Some(403),
            ..Failure::other("API rate limit exceeded for user ID 1.")
        };
        assert_eq!(classify(&limited), Some(Reason::RateLimited));
        let forbidden = Failure {
            status: Some(404),
            ..Failure::other("rate limit docs not found")
        };
        assert_eq!(classify(&forbidden), None);
        assert_eq!(
            classify(&gh_failure("gh: Bad credentials (HTTP 401)")),
            Some(Reason::Auth)
        );
        assert_eq!(
            classify(&gh_failure(
                "To get started with GitHub CLI, please run:  gh auth login"
            )),
            Some(Reason::Auth)
        );
        let no_token = Failure {
            no_token: true,
            ..Failure::other("no token")
        };
        assert_eq!(classify(&no_token), Some(Reason::Auth));
        assert_eq!(classify(&gh_failure("gh: Server Error (HTTP 502)")), None);
    }

    #[test]
    fn rate_limit_reset_comes_from_the_header_then_the_text() {
        let header = Failure {
            rate_limit_reset: Some("1700000000".into()),
            ..Failure::other("rate limit")
        };
        assert_eq!(rate_limit_reset_ms(&header), Some(1_700_000_000_000));
        let text = gh_failure("x-ratelimit-reset: 1700000100");
        assert_eq!(rate_limit_reset_ms(&text), Some(1_700_000_100_000));
        assert_eq!(rate_limit_reset_ms(&gh_failure("rate limit")), None);
    }

    #[test]
    fn the_detail_is_one_clean_line() {
        let reset = gh_failure(
            "Get \"https://api.github.com/repos/a/b/pulls\": read tcp 10.0.0.2:5000->140.82.112.6:443: read: connection reset by peer",
        );
        assert_eq!(describe(&reset), "connection reset by peer");
        let killed = Failure {
            killed: true,
            ..Failure::other("x")
        };
        assert_eq!(describe(&killed), "gh did not answer before its timeout");
        assert_eq!(describe(&Failure::other("\n  first  \nsecond")), "first");
    }

    #[test]
    fn the_gate_backs_off_and_one_outage_opens_one_hold() {
        let mut gate = Gate::default();
        let outage = gh_failure("dial tcp: lookup api.github.com: no such host");
        let first = gate.record_failure(&outage, 0);
        assert_eq!(
            first,
            Some(Tripped {
                reason: Reason::Unreachable,
                hold_ms: 60_000,
                opened: true
            })
        );
        let again = gate.record_failure(&outage, 1_000);
        assert_eq!(again.map(|t| (t.hold_ms, t.opened)), Some((59_000, false)));
        assert!(gate.assert_reachable(30_000).is_err_and(|e| e.held
            && e.message == "GitHub is unreachable from this host; skipping the lookup for 30s"));
        assert_eq!(gate.status(30_000).map(|h| h.until), Some(60_000));
        let second = gate.record_failure(&outage, 60_000);
        assert_eq!(second.map(|t| t.hold_ms), Some(120_000));
        gate.record_success();
        assert!(gate.assert_reachable(60_001).is_ok());
        assert_eq!(gate.status(60_001), None);
        assert_eq!(gate.record_failure(&gh_failure("HTTP 500"), 0), None);
    }

    #[test]
    fn a_rate_limit_holds_until_the_reset() {
        let mut gate = Gate::default();
        let limited = Failure {
            status: Some(403),
            rate_limit_reset: Some("100".into()),
            ..Failure::other("API rate limit exceeded")
        };
        let tripped = gate.record_failure(&limited, 40_000);
        assert_eq!(tripped.map(|t| t.hold_ms), Some(65_000));
        let mut gate = Gate::default();
        let unknown = Failure {
            status: Some(429),
            ..Failure::other("secondary rate limit")
        };
        assert_eq!(
            gate.record_failure(&unknown, 0).map(|t| t.hold_ms),
            Some(300_000)
        );
        assert_eq!(
            gate.status(1).map(|h| h.json()),
            Some(
                json!({"reason": "rate-limited", "since": 0, "until": 300_000, "detail": "secondary rate limit"})
            )
        );
    }
}
