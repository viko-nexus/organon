use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use serde_json::{Value, json};

use super::*;
use crate::project_config::js_number;

const NOW: f64 = 1_800_000_000_000.0;

fn write(path: &Path, text: &str, mtime_ms: Option<f64>) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    if let Some(ms) = mtime_ms {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_micros((ms * 1000.0) as u64))
            .unwrap();
    }
}

fn output(collected: &Collected) -> Value {
    let entries: Vec<Value> = collected
        .entries
        .iter()
        .map(|e| {
            json!({
                "agent": e.agent,
                "model": e.model,
                "timestampMs": js_number(e.timestamp_ms),
                "cwd": e.cwd,
                "sessionId": e.session_id,
                "uncachedInput": js_number(e.uncached_input),
                "cachedInput": js_number(e.cached_input),
                "cacheWrite5m": js_number(e.cache_write_5m),
                "cacheWrite1h": js_number(e.cache_write_1h),
                "output": js_number(e.output),
                "reasoningOutput": js_number(e.reasoning_output),
            })
        })
        .collect();
    let pairs = |map: &Map<String, Value>| -> Vec<Value> {
        map.iter().map(|(k, v)| json!([k, v])).collect()
    };
    json!({
        "entries": entries,
        "sessionLabels": pairs(&collected.session_labels),
        "promptCounts": pairs(&collected.prompt_counts),
        "scannedFiles": collected.scanned_files,
    })
}

/// Collects from a scratch home with `CLAUDE_CONFIG_DIR` as the host would read it.
fn collect_in(
    home: &str,
    config_dir: Option<&str>,
    days: f64,
    cutoff: f64,
) -> Result<Collected, Unreproduced> {
    let env = Env::from_env(&|_: &str| None);
    let config_dir = config_dir.map(js::trim).filter(|v| !v.is_empty());
    collect(
        &Sources {
            home,
            claude_config_dir: config_dir,
            env: &env,
        },
        days,
        cutoff,
        NOW,
    )
}

/// `tests/usage_history.json`: scratch homes whose expected output came from running the
/// original `collectUsageEntries` (the other agents stubbed out) under Node 22 on the same
/// trees, with `Date.now()` pinned.
#[test]
fn the_entries_match_the_originals_on_the_shared_fixture() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../../tests/usage_history.json")).unwrap();
    assert_eq!(fixture["now"].as_f64(), Some(NOW));
    for case in fixture["cases"].as_array().unwrap() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        for (rel, file) in case["files"].as_object().unwrap() {
            let text = match file.get("text") {
                Some(Value::String(text)) => text.clone(),
                _ => {
                    let lines = file["lines"].as_array().unwrap();
                    let mut text: String = lines
                        .iter()
                        .map(|l| format!("{}\n", l.as_str().unwrap()))
                        .collect();
                    text.push_str(file.get("tail").and_then(Value::as_str).unwrap_or_default());
                    text
                }
            };
            write(
                &home.join(rel),
                &text,
                file.get("mtimeMs").and_then(Value::as_f64),
            );
        }
        for (rel, target) in case["symlinks"].as_object().unwrap() {
            std::os::unix::fs::symlink(target.as_str().unwrap(), home.join(rel)).unwrap();
        }
        let home = home.to_str().unwrap();
        let config_dir = case["env"]
            .get("CLAUDE_CONFIG_DIR")
            .and_then(Value::as_str)
            .map(|v| v.replace("$HOME", home));
        let got = collect_in(
            home,
            config_dir.as_deref(),
            case["days"].as_f64().unwrap(),
            case["cutoffMs"].as_f64().unwrap(),
        )
        .unwrap();
        assert_eq!(output(&got), case["expected"], "{}", case["name"]);
    }
}

fn lines_of(path: &Path) -> Result<Vec<String>, Unreproduced> {
    let mut lines = Vec::new();
    for_each_line(path.to_str().unwrap(), |line| {
        lines.push(line.to_owned());
        Ok(Flow::Next)
    })?;
    Ok(lines)
}

#[test]
fn lines_cross_chunks_lose_their_cr_and_a_last_line_needs_no_newline() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.jsonl");
    let sizes = [
        0,
        1,
        CHUNK_BYTES - 1,
        CHUNK_BYTES,
        CHUNK_BYTES + 1,
        3 * CHUNK_BYTES + 7,
    ];
    let mut text = String::new();
    for (i, n) in sizes.iter().enumerate() {
        text.push_str(&"é".repeat(n / 2));
        text.push_str(if i % 2 == 0 { "\r\n" } else { "\n" });
    }
    text.push_str("tail\r");
    write(&path, &text, None);
    let mut want: Vec<String> = sizes.iter().map(|n| "é".repeat(n / 2)).collect();
    want.push("tail".into());
    assert_eq!(lines_of(&path).unwrap(), want);
    // Bad bytes read as U+FFFD, as Node decodes them.
    std::fs::write(&path, b"a\xe2\x82\nb\xff\n").unwrap();
    assert_eq!(lines_of(&path).unwrap(), ["a\u{fffd}", "b\u{fffd}"]);
}

#[test]
fn a_line_past_the_bound_is_skipped_only_when_ascii() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.jsonl");
    let long = "x".repeat(MAX_LINE_LENGTH + 2);
    write(&path, &format!("first\n{long}\nnext\n"), None);
    assert_eq!(lines_of(&path).unwrap(), ["first", "next"]);
    // Exactly at the bound: still a line.
    write(
        &path,
        &format!("{}\nnext", "x".repeat(MAX_LINE_LENGTH)),
        None,
    );
    assert_eq!(lines_of(&path).unwrap().len(), 2);
    // One byte over, with or without a `\r`, depends on chunking there.
    write(&path, &format!("{}\r\n", "x".repeat(MAX_LINE_LENGTH)), None);
    assert!(lines_of(&path).is_err());
    // Multi-byte text past 32 MiB bytes may be under 32 Mi UTF-16 units.
    write(&path, &"é".repeat(MAX_LINE_LENGTH / 2 + 1), None);
    assert!(lines_of(&path).is_err());
}

fn claude_line(extra: Value) -> String {
    let mut line = json!({
        "type": "assistant",
        "requestId": "r",
        "message": {"id": "m", "model": "claude-opus-4-7", "usage": {"input_tokens": 1}},
    });
    for (k, v) in extra.as_object().unwrap() {
        line[k] = v.clone();
    }
    line.to_string()
}

/// One Claude transcript under a scratch home's default projects folder.
fn collect_claude(lines: &[String]) -> Result<Collected, Unreproduced> {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().to_str().unwrap();
    let path = dir.path().join(".claude/projects/p/s.jsonl");
    write(&path, &(lines.join("\n") + "\n"), Some(NOW - 1000.0));
    collect_in(home, None, 7.0, NOW - 7.0 * 86_400_000.0)
}

#[test]
fn what_javascript_reads_its_own_way_goes_to_the_original() {
    let unsure = [
        claude_line(json!({"timestamp": "Jan 14 2027 10:00"})),
        claude_line(json!({"timestamp": "2027-01-14T10:00:00"})),
        claude_line(json!({"timestamp": 1_799_913_600_000_i64})),
        claude_line(json!({"message": {"model": 5, "usage": {"input_tokens": 1}}})),
        claude_line(json!({"message": {"id": ["a"], "model": "m", "usage": {"input_tokens": 1}}})),
        r#"{"type":"assistant","message":{"model":"\ud800","usage":{"input_tokens":1}}}"#.into(),
        r#"{"type":"assistant","message":{"model":"m","usage":{"input_tokens":1e400}}}"#.into(),
        json!({"type": "user", "uuid": 7, "message": {"content": "typed"}}).to_string(),
        json!({"type": "user", "message": {"content": format!("{}😀b", "a".repeat(78))}})
            .to_string(),
    ];
    for line in unsure {
        assert!(
            collect_claude(std::slice::from_ref(&line)).is_err(),
            "{line}"
        );
    }
    // Forms both read alike stay here.
    let fine = [
        claude_line(json!({"timestamp": "2027-01-14T10:00:00.123456+08:00"})),
        claude_line(json!({"timestamp": ""})),
        r#"{"type":"assistant", "oops"#.into(),
        r#"{"type":"assistant"} trailing"#.into(),
        // A lone surrogate in a value no parser reads.
        r#"{"type":"assistant","note":"\ud800","message":{"model":"m","usage":{"input_tokens":1}}}"#
            .into(),
        json!({"type": "user", "message": {"content": format!("{}😀bb", "a".repeat(77))}})
            .to_string(),
    ];
    for line in fine {
        assert!(
            collect_claude(std::slice::from_ref(&line)).is_ok(),
            "{line}"
        );
    }
    let got = collect_claude(&[claude_line(
        json!({"timestamp": "2027-01-14T10:00:00.123456+08:00"}),
    )])
    .unwrap();
    assert_eq!(got.entries[0].timestamp_ms, 1_799_892_000_123.0);
}

#[test]
fn a_relative_claude_config_dir_goes_to_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().to_str().unwrap();
    let got = collect_in(home, Some("rel/claude"), 7.0, 0.0);
    assert_eq!(got.unwrap_err(), Unreproduced("a relative transcript root"));
}

#[test]
fn only_lone_surrogate_escapes_are_rewritten() {
    let line = r#"{"a":"\ud83d\ude00","b":"\ud83d","c":"\\ud800","d":"x\uDC00y\u0041"}"#;
    let want = r#"{"a":"\ud83d\ude00","b":"\uFFFD","c":"\\ud800","d":"x\uFFFDy\u0041"}"#;
    assert_eq!(without_lone_surrogates(line).as_deref(), Some(want));
    assert_eq!(without_lone_surrogates(r#"{"a":"\ud83d\ude00"}"#), None);
}
