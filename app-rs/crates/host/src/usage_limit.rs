//! When a provider refused a turn for the account's usage, as Node finds it
//! (chat-runtime `harness/usageLimit` and chat `isUsageLimitMessage`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value, json};

/// How long after the reset a promised resume is sent (`USAGE_LIMIT_GRACE_MS`).
pub(crate) const GRACE_MS: i64 = 30_000;
/// `CONTINUE_PROMPT`.
pub(crate) const CONTINUE: &str = "Continue where you left off.";

/// `isUsageLimitMessage`. Gemini words a per-minute 429 the same way but names its rate limit.
pub(crate) fn is_limit_message(message: &str) -> bool {
    static LIMIT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:usage|spend|spending|monthly|weekly|daily) limits? (?:reached|exceeded)|(?:reached|hit) your (?:[\w'-]+ ){0,4}(?:usage|spend|spending) limits?|hit your (?:usage )?limit|(?:quota|credits?) (?:exceeded|exhausted|depleted)|exceeded your current quota|insufficient[_ ](?:quota|credits)|credit balance is too low").expect("valid pattern")
    });
    static RATE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)rate[-_ ]?limit").expect("valid pattern"));
    LIMIT.is_match(message) && !RATE.is_match(message)
}

/// `refusedWindow`: Claude's `rate_limit_info`. `None` while requests are allowed, or when extra
/// usage pays for the refusal. `resetsAt` is in seconds.
pub(crate) fn refused_window(info: &Value) -> Option<Map<String, Value>> {
    if info["status"] != "rejected" || info["isUsingOverage"] == true {
        return None;
    }
    let mut window = Map::new();
    if let Some(at) = info["resetsAt"].as_f64().filter(|at| *at > 0.0) {
        let ms = if at < 1e12 { at * 1000.0 } else { at };
        window.insert("resetsAtMs".into(), json!(ms as i64));
    }
    if let Some(name) = info["rateLimitType"].as_str() {
        window.insert("window".into(), json!(name));
    }
    Some(window)
}

/// Antigravity answers a prompt its quota refused as a finished turn, whose last line is
/// `⚠ Individual quota reached. … Resets in 74h27m26s.` (seen in 1.5.31). Returns those words
/// and the limit's fields.
pub(crate) fn quota_notice(reply: &str, now: i64) -> Option<(String, Map<String, Value>)> {
    static NOTICE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^⚠\u{fe0f}?\s*(.*\bquota reached\b.*)$").expect("valid pattern")
    });
    static RESET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\bResets in (?:(\d{1,3})d)?(?:(\d{1,4})h)?(?:(\d{1,4})m)?(?:(\d{1,5})(?:\.\d+)?s)?",
        )
        .expect("valid pattern")
    });
    let found = NOTICE.captures(reply.trim_end().lines().next_back()?)?;
    let words = found[1].to_owned();
    let mut limit = Map::new();
    if let Some(reset) = RESET.captures(&words) {
        let seconds: i64 = [86_400, 3_600, 60, 1]
            .iter()
            .enumerate()
            .filter_map(|(at, unit)| Some(reset.get(at + 1)?.as_str().parse::<i64>().ok()? * unit))
            .sum();
        if seconds > 0 {
            limit.insert("resetsAtMs".into(), json!(now + seconds * 1000));
        }
    }
    Some((words, limit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antigravitys_quota_notice_is_a_limit_with_its_reset() {
        let notice = "\n⚠ Individual quota reached. Please upgrade your subscription to increase your limits. Resets in 74h27m26s.\n";
        let (words, limit) = quota_notice(notice, 1_000).unwrap();
        assert!(words.starts_with("Individual quota reached."));
        assert_eq!(
            Value::Object(limit),
            json!({"resetsAtMs":1_000 + (74 * 3600 + 27 * 60 + 26) * 1000})
        );
        // The quota can end in the middle of the work, after other text.
        assert!(quota_notice(&format!("Reading the file.{notice}"), 0).is_some());
        // Without a duration we can read, it is still a limit.
        let (_, unknown) = quota_notice("⚠ Weekly quota reached. Resets in 3 days.", 0).unwrap();
        assert!(unknown.is_empty());
        for reply in [
            "The log says: ⚠ Individual quota reached. Resets in 1h.",
            "⚠ Individual quota reached. Resets in 1h.\nThat line is what the CLI prints.",
            "",
        ] {
            assert!(quota_notice(reply, 0).is_none(), "{reply}");
        }
    }

    #[test]
    fn a_usage_refusal_is_told_from_a_rate_limit() {
        for text in [
            "You’ve hit your usage limit. Upgrade to Plus to continue using Codex",
            "You've hit your limit · resets 3pm",
            "Weekly limit reached",
            "RESOURCE_EXHAUSTED: quota exceeded",
            "Your credit balance is too low",
        ] {
            assert!(is_limit_message(text), "{text}");
        }
        for text in [
            "You exceeded your current quota, see https://ai.google.dev/gemini-api/docs/rate-limits",
            "The weekly report is done",
        ] {
            assert!(!is_limit_message(text), "{text}");
        }
    }

    #[test]
    fn a_refused_window_names_its_reset_in_milliseconds() {
        let window = refused_window(
            &json!({"status":"rejected","resetsAt":1_797_379_200,"rateLimitType":"five_hour"}),
        );
        assert_eq!(
            Value::Object(window.unwrap()),
            json!({"resetsAtMs":1_797_379_200_000_i64,"window":"five_hour"})
        );
        assert!(refused_window(&json!({"status":"allowed"})).is_none());
        assert!(refused_window(&json!({"status":"rejected","isUsingOverage":true})).is_none());
    }
}
