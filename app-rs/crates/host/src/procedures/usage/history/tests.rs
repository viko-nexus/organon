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

pub(super) fn output(collected: &Collected) -> Value {
    let entries: Vec<Value> = collected
        .entries
        .iter()
        .map(|e| {
            let mut entry = json!({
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
            });
            if let Some(cost) = e.cost_usd {
                entry["costUsd"] = js_number(cost);
            }
            entry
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
            cursor_events: &|| Ok(None),
        },
        days,
        cutoff,
        NOW,
        &[],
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

/// The session labels as a set: the original's collectors run at once and set labels as their
/// reads finish, so its `Map` order is not the collectors' order; nothing reads that order.
fn sorted_labels(output: &mut Value) {
    let labels = output["sessionLabels"].as_array_mut().unwrap();
    labels.sort_by_key(|pair| pair[0].as_str().unwrap().to_owned());
}

/// `tests/usage_history_collectors.json`: scratch homes with every local agent's files and SQLite
/// stores (agy, Grok, OpenCode database and legacy tree, Pi, omp, fx, Muse, Copilot, Devin,
/// Hermes and its profiles), whose expected output came from the original
/// `collectUsageEntries` with its real collectors (Cursor stubbed out) under Node 22, with
/// `node:sqlite` standing in for `better-sqlite3` and the clock pinned.
#[test]
fn the_local_collectors_match_the_originals_on_the_shared_fixture() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../tests/usage_history_collectors.json"
    ))
    .unwrap();
    for case in fixture["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        for (rel, file) in case["files"].as_object().unwrap() {
            let text: String = file["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| format!("{}\n", l.as_str().unwrap()))
                .collect();
            write(&home.join(rel), &text, file["mtimeMs"].as_f64());
        }
        for (rel, sql) in case["dbs"].as_object().unwrap() {
            let path = home.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            rusqlite::Connection::open(&path)
                .unwrap()
                .execute_batch(sql.as_str().unwrap())
                .unwrap();
        }
        for (rel, target) in case["symlinks"].as_object().unwrap() {
            std::os::unix::fs::symlink(target.as_str().unwrap(), home.join(rel)).unwrap();
        }
        for (rel, mtime) in case["dirs"].as_object().unwrap() {
            let ms = mtime.as_f64().unwrap() as u64;
            std::fs::File::open(home.join(rel))
                .unwrap()
                .set_modified(UNIX_EPOCH + Duration::from_millis(ms))
                .unwrap();
        }
        let home = home.to_str().unwrap();
        let vars: Map<String, Value> = case["env"].as_object().unwrap().clone();
        let env = Env::from_env(&|key: &str| {
            vars.get(key)
                .and_then(Value::as_str)
                .map(|v| v.replace("$HOME", home))
        });
        let got = collect(
            &Sources {
                home,
                claude_config_dir: None,
                env: &env,
                cursor_events: &|| Ok(None),
            },
            case["days"].as_f64().unwrap(),
            case["cutoffMs"].as_f64().unwrap(),
            case["now"].as_f64().unwrap(),
            &[],
        )
        .unwrap();
        let mut got =
            serde_json::from_str::<Value>(&output(&got).to_string().replace(home, "$HOME"))
                .unwrap();
        let mut want = case["expected"].clone();
        sorted_labels(&mut got);
        sorted_labels(&mut want);
        for (i, (g, w)) in got["entries"]
            .as_array()
            .unwrap()
            .iter()
            .zip(want["entries"].as_array().unwrap())
            .enumerate()
        {
            assert_eq!(g, w, "{name}: entry {i}");
        }
        assert_eq!(got, want, "{name}");
    }
}

/// Collects the local agents' usage from a scratch home with the given environment.
fn collect_local(home: &Path, vars: &[(&str, &str)]) -> Result<Collected, Unreproduced> {
    let env = Env::from_env(&|key: &str| {
        vars.iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| (*v).to_owned())
    });
    collect(
        &Sources {
            home: home.to_str().unwrap(),
            claude_config_dir: None,
            env: &env,
            cursor_events: &|| Ok(None),
        },
        7.0,
        NOW - 7.0 * 86_400_000.0,
        NOW,
        &[],
    )
}

fn store(path: &Path, sql: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    rusqlite::Connection::open(path)
        .unwrap()
        .execute_batch(sql)
        .unwrap();
}

#[test]
fn a_relative_agent_data_folder_goes_to_the_original() {
    let dir = tempfile::tempdir().unwrap();
    for var in ["XDG_DATA_HOME", "GROK_HOME", "HERMES_HOME"] {
        let got = collect_local(dir.path(), &[(var, "relative/dir")]);
        assert!(
            matches!(got, Err(Unreproduced("a relative agent data folder"))),
            "{var}"
        );
    }
    // `~` is the home folder, as the original expands it for Hermes.
    assert!(collect_local(dir.path(), &[("HERMES_HOME", "~/hermes")]).is_ok());
}

#[test]
fn a_local_time_javascript_would_read_goes_to_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let transcript = dir
        .path()
        .join(".gemini/antigravity-cli/brain/s/.system_generated/logs/transcript_full.jsonl");
    let line = json!({"timestamp": "Jan 14 2027 10:00", "usage": {"input_tokens": 3}});
    write(&transcript, &format!("{line}\n"), Some(NOW - 3_600_000.0));
    assert!(matches!(
        collect_local(dir.path(), &[]),
        Err(Unreproduced("a timestamp that is not ISO"))
    ));

    let dir = tempfile::tempdir().unwrap();
    store(
        &dir.path().join(".copilot/session-store.db"),
        "create table sessions (id text primary key, cwd text, summary text);
         create table assistant_usage_events (id integer primary key, session_id text,
           model text, input_tokens integer, output_tokens integer, cache_read_tokens integer,
           cache_write_tokens integer, reasoning_tokens integer, created_at text);
         insert into assistant_usage_events (session_id, input_tokens, created_at)
           values ('c', 5, '2027/01/14 10:00:00');",
    );
    assert!(matches!(
        collect_local(dir.path(), &[]),
        Err(Unreproduced("a Copilot time that is not ISO"))
    ));
}

#[test]
fn a_blob_in_a_store_goes_to_the_original() {
    let dir = tempfile::tempdir().unwrap();
    store(
        &dir.path().join(".local/share/opencode/opencode.db"),
        &format!(
            "create table session (id text primary key, directory text, title text);
             create table message (id text primary key, session_id text,
               time_created integer, data text);
             insert into message values ('m', x'73', {at},
               '{{\"role\":\"assistant\",\"time\":{{\"created\":{at}}},\"tokens\":{{\"input\":1}}}}');",
            at = NOW - 3_600_000.0
        ),
    );
    assert!(matches!(
        collect_local(dir.path(), &[]),
        Err(Unreproduced("a column that is a blob"))
    ));
}

/// The stores open read-only: a collect leaves a store's bytes and its folder as they were
/// (no journal, no WAL files).
#[test]
fn the_stores_are_only_read() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join(".hermes/state.db");
    store(
        &db,
        &format!(
            "create table sessions (id text primary key, model text, cwd text, title text,
               started_at integer, ended_at integer, last_activity_at integer,
               input_tokens integer, output_tokens integer, cache_read_tokens integer,
               cache_write_tokens integer, reasoning_tokens integer,
               estimated_cost_usd real, actual_cost_usd real);
             insert into sessions values ('h', 'gpt-5', '/w', 't', {}, null, null,
               5, 5, 0, 0, 0, 0.1, null);",
            (NOW / 1000.0) as i64 - 60
        ),
    );
    let before = std::fs::read(&db).unwrap();
    let names = |dir: &Path| -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    let listed = names(db.parent().unwrap());
    let got = collect_local(dir.path(), &[]).unwrap();
    assert_eq!(got.entries.len(), 1);
    assert_eq!(got.entries[0].cost_usd, Some(0.1));
    assert_eq!(std::fs::read(&db).unwrap(), before);
    assert_eq!(names(db.parent().unwrap()), listed);
}

#[tokio::test]
async fn concurrent_reads_of_one_window_share_one_run() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let ctx = crate::procedures::Ctx::from_env(|_| None);
    let runs = Arc::new(AtomicUsize::new(0));
    let read = |answer: u32| {
        let runs = runs.clone();
        async move {
            runs.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(50)).await;
            Some(json!(answer))
        }
    };
    let (a, b, other) = tokio::join!(
        coalesced(&ctx, ("history", 7), read(1)),
        coalesced(&ctx, ("history", 7), read(2)),
        coalesced(&ctx, ("history", 30), read(3)),
    );
    assert_eq!(
        (a, b, other),
        (Ok(Some(json!(1))), Ok(Some(json!(1))), Ok(Some(json!(3))))
    );
    assert_eq!(runs.load(Ordering::SeqCst), 2);
    assert!(
        ctx.usage_state.history.calls().is_empty(),
        "finished reads leave"
    );

    let again = coalesced(&ctx, ("history", 7), read(4)).await;
    assert_eq!(again, Ok(Some(json!(4))), "a later call reads again");
    let separate = crate::procedures::Ctx::from_env(|_| None);
    let (here, there) = tokio::join!(
        coalesced(&ctx, ("history", 7), read(5)),
        coalesced(&separate, ("history", 7), read(6)),
    );
    assert_eq!(
        (here, there),
        (Ok(Some(json!(5))), Ok(Some(json!(6)))),
        "one host run each"
    );
}

#[tokio::test(start_paused = true)]
async fn a_read_past_its_time_answers_the_original_timeout_error() {
    let ctx = crate::procedures::Ctx::from_env(|_| None);
    let got = coalesced(&ctx, ("usage/history", 7), std::future::pending()).await;
    // WorkerTaskRunner's message for the usage worker's task, which has no phase.
    let message = "[usage-worker] Task \"usage/history\" timed out after 110000ms";
    assert_eq!(got, Err(TimedOut(message.into())));
    assert!(
        ctx.usage_state.history.calls().is_empty(),
        "a timed-out read leaves"
    );
}

#[tokio::test]
async fn a_given_up_scan_stops_at_its_next_file() {
    let home = tempfile::tempdir().unwrap();
    let host = Host {
        home: home.path().to_str().unwrap().to_owned(),
        claude_config_dir: None,
        // No `security` to run: the Cursor read finds no login and adds nothing.
        env: Env::default(),
    };
    let (ended, ends) = std::sync::mpsc::channel();
    let work = move |_: &Sources<'_>| -> Result<(), Unreproduced> {
        loop {
            if let Err(stop) = stopped() {
                ended.send(()).unwrap();
                return Err(stop);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let given_up = tokio::time::timeout(Duration::from_millis(50), scan(host, 0.0, 0.0, work));
    assert!(given_up.await.is_err());
    ends.recv_timeout(Duration::from_secs(5))
        .expect("the walk ends once its read is given up");
    assert!(stopped().is_ok(), "no flag outside a scan");
}
