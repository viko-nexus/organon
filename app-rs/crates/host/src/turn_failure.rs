//! Why a turn failed, named as Node's `classifyTurnFailure` names it
//! (`app/packages/chat-runtime/src/harness/turnFailure/turnFailure.ts`), so the desktop shows the
//! same help for a Rust chat.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

/// ACP's `auth_required`.
const ACP_AUTH_REQUIRED: i64 = -32000;
const ACP_RESOURCE_NOT_FOUND: i64 = -32002;

/// Checked in order: the first that matches names the failure. Copied from Node's `TEXT_RULES`;
/// Rust's `\b`, `\w` and `\d` are Unicode-aware where JavaScript's are ASCII-only, which only
/// differs for non-ASCII letters or digits next to a match.
static TEXT_RULES: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    [
        ("crashed", r"acp agent (?:exited|closed)"),
        (
            "session_lost",
            r"unknown sessionid|session not found|no conversation found|no rollout found",
        ),
        (
            "auth",
            r"\b(?:status|code|error)\W{1,3}40[13]\b|unauthori[sz]ed|forbidden|authenticat|not (?:logged|signed) in|(?:please |to )?run /login\b|(?:log|sign) ?in (?:again|required)|invalid (?:x-)?api[ _-]?key|api[ _-]?key (?:is )?(?:invalid|missing|expired|revoked)|token (?:has )?(?:expired|been revoked|is invalid)|(?:invalid|missing|expired|no) credentials|credentials? (?:(?:are|is|have) )?(?:invalid|missing|expired|not found|revoked)",
        ),
        (
            "context_too_long",
            r"prompt is too long|context(?: |_)(?:length|window)|maximum context|too many (?:input )?tokens|input (?:is )?too long|request too large|\b(?:status|code|error)\W{1,3}413\b|(?:exceeds?|over) (?:the )?(?:model'?s? )?(?:maximum |max )?(?:context|token)",
        ),
        (
            "model_unavailable",
            r"\bmodel\b[^.\n]{0,60}\b(?:not (?:found|available|supported)|unavailable|does(?: not|n't) exist|deprecated)|(?:unknown|invalid|unsupported) model|model_not_found|issue with the selected model|not_found_error[^\n]*\bmodel\b|no access to (?:the |this )?model",
        ),
        (
            "timeout",
            r"timed? ?out|timeout|ETIMEDOUT|did not answer within|deadline exceeded",
        ),
        (
            "network",
            r"ECONNRESET|ECONNREFUSED|ENOTFOUND|EAI_AGAIN|ENETUNREACH|EHOSTUNREACH|EPIPE|socket hang up|fetch failed|network (?:error|is unreachable|request failed)|disconnected|connection (?:error|reset|refused|closed|lost)|getaddrinfo|overloaded|bad gateway|service unavailable|internal server error|\b(?:status|code|error)\W{1,3}5\d\d\b",
        ),
        (
            "refused",
            r"refus(?:ed|al)|declined to|content (?:filter|policy)|usage polic(?:y|ies)|safety (?:filter|system)",
        ),
    ]
    .into_iter()
    .map(|(kind, rule)| (kind, Regex::new(&format!("(?i){rule}")).expect("valid rule")))
    .collect()
});

/// `exited`: the agent's process closed while the turn ran. `code`: the JSON-RPC error code.
pub fn classify(message: &str, exited: bool, code: Option<i64>) -> &'static str {
    if exited {
        return "crashed";
    }
    match code {
        Some(ACP_AUTH_REQUIRED) => return "auth",
        Some(ACP_RESOURCE_NOT_FOUND) => return "session_lost",
        _ => {}
    }
    TEXT_RULES
        .iter()
        .find(|(_, rule)| rule.is_match(message))
        .map_or("unknown", |(kind, _)| kind)
}

/// A turn's `error`, in the shape of the desktop's `turnErrorSchema`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnError {
    /// The agent's own words for the failure.
    pub message: String,
    pub kind: &'static str,
    /// What the agent printed to stderr while the turn ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The terminal command that signs the agent in again, for an `auth` failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_command: Option<String>,
}

impl TurnError {
    pub fn new(message: String, exited: bool, code: Option<i64>, detail: Option<String>) -> Self {
        Self {
            kind: classify(&message, exited, code),
            message,
            detail,
            login_command: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::classify;

    /// Node's `turnFailure.test.ts` table; its `timedOut` signal is the timeout text here.
    #[test]
    fn names_each_failure_the_agents_report_and_leaves_the_rest_unknown() {
        let table: &[(&str, bool, Option<i64>, &str)] = &[
            ("acp agent exited (code 1)", true, None, "crashed"),
            (
                "acp agent exited (code 137, signal SIGKILL)",
                false,
                None,
                "crashed",
            ),
            ("acp agent closed", false, None, "crashed"),
            (
                "session/new: the agent did not answer within 120s",
                false,
                None,
                "timeout",
            ),
            (
                "session/prompt: ACP response timed out",
                false,
                None,
                "timeout",
            ),
            ("API Error: Request timed out.", false, None, "timeout"),
            ("Authentication required", false, Some(-32000), "auth"),
            (
                r#"Failed to authenticate. API Error: 401 {"type":"error","error":{"type":"authentication_error","message":"OAuth token has expired."}}"#,
                false,
                None,
                "auth",
            ),
            ("Invalid API key · Please run /login", false, None, "auth"),
            ("unexpected status 401 Unauthorized", false, None, "auth"),
            ("Please log out and sign in again.", false, None, "auth"),
            ("Session not found", false, Some(-32002), "session_lost"),
            (
                "No conversation found with session ID abc",
                false,
                None,
                "session_lost",
            ),
            (
                "There's an issue with the selected model (claude-nope). It may not exist or you may not have access to it. Run /model to pick a different model.",
                false,
                None,
                "model_unavailable",
            ),
            (
                "The model `gpt-9` does not exist",
                false,
                None,
                "model_unavailable",
            ),
            (
                "prompt is too long: 213000 tokens > 200000 maximum",
                false,
                None,
                "context_too_long",
            ),
            (
                "input length and `max_tokens` exceed context limit: 190000 + 32000 > 200000",
                false,
                None,
                "context_too_long",
            ),
            ("API Error: Connection error.", false, None, "network"),
            ("fetch failed: ECONNRESET", false, None, "network"),
            (
                r#"API Error: 529 {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
                false,
                None,
                "network",
            ),
            (
                "stream disconnected before completion",
                false,
                None,
                "network",
            ),
            (
                "API Error: This request was blocked as it violates our Usage Policy.",
                false,
                None,
                "refused",
            ),
            ("You've hit your limit · resets 3pm", false, None, "unknown"),
            (
                "The model encountered an unknown error",
                false,
                None,
                "unknown",
            ),
            ("TypeError at agent.js:401:12", false, None, "unknown"),
            ("Internal error", false, Some(-32603), "unknown"),
            (
                "Could not open /login/callback.html",
                false,
                None,
                "unknown",
            ),
            (
                "Saved the MCP server credentials to disk, then the tool failed",
                false,
                None,
                "unknown",
            ),
            (
                "The network tab shows 3 failed requests in the page",
                false,
                None,
                "unknown",
            ),
            ("No credentials found for this account", false, None, "auth"),
            ("Invalid credentials", false, None, "auth"),
            (
                "Network error while sending the request",
                false,
                None,
                "network",
            ),
        ];
        for (message, exited, code, kind) in table {
            assert_eq!(
                (*message, classify(message, *exited, *code)),
                (*message, *kind)
            );
        }
    }
}
