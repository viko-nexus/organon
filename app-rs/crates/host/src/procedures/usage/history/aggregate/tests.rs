use std::path::Path;
use std::process::Command;
use std::time::{Duration, UNIX_EPOCH};

use serde_json::Value;

use super::super::super::Env;
use super::*;

const ZONE_VAR: &str = "ORGANON_TEST_HISTORY_ZONE";
const TEST_NAME: &str =
    "procedures::usage::history::aggregate::tests::the_history_matches_the_originals_in_each_zone";

fn write(path: &Path, text: &str, mtime_ms: f64) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(UNIX_EPOCH + Duration::from_millis(mtime_ms as u64))
        .unwrap();
}

fn run_case(case: &Value) {
    let name = case["name"].as_str().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    for (rel, file) in case["files"].as_object().unwrap() {
        let text: String = file["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| format!("{}\n", l.as_str().unwrap()))
            .collect();
        write(&home.join(rel), &text, file["mtimeMs"].as_f64().unwrap());
    }
    let db = Connection::open(dir.path().join("host.db")).unwrap();
    db.execute_batch(
        "create table projects (id text, repo_path text, name text);
         create table workspaces (id integer primary key, worktree_path text, name text,
           type text, project_id text);",
    )
    .unwrap();
    for row in case["db"]["projects"].as_array().unwrap() {
        let v: Vec<Option<&str>> = row.as_array().unwrap().iter().map(Value::as_str).collect();
        db.execute(
            "insert into projects values (?1, ?2, ?3)",
            [v[0], v[1], v[2]],
        )
        .unwrap();
    }
    for row in case["db"]["workspaces"].as_array().unwrap() {
        let v: Vec<Option<&str>> = row.as_array().unwrap().iter().map(Value::as_str).collect();
        db.execute(
            "insert into workspaces (worktree_path, name, type, project_id) values (?1, ?2, ?3, ?4)",
            [v[0], v[1], v[2], v[3]],
        )
        .unwrap();
    }
    let labels = read_cwd_labels(&db).unwrap();
    let env = Env::from_env(&|_: &str| None);
    let home = home.to_str().unwrap();
    let sources = Sources {
        home,
        claude_config_dir: None,
        env: &env,
        cursor_events: &|| Ok(None),
    };
    let got = usage_history(
        &sources,
        case["days"].as_u64().unwrap() as u32,
        &labels,
        case["now"].as_f64().unwrap(),
        &LocalTime::new().unwrap(),
    )
    .unwrap();
    let want = &case["expected"];
    // `==` on maps ignores key order; the text does not.
    for (key, value) in want.as_object().unwrap() {
        assert_eq!(
            serde_json::to_string(&got[key]).unwrap(),
            serde_json::to_string(value).unwrap(),
            "{name}: {key}"
        );
    }
    assert_eq!(
        serde_json::to_string(&got).unwrap(),
        serde_json::to_string(want).unwrap(),
        "{name}"
    );
}

/// `tests/usage_history_aggregate.json`: scratch homes and host.db rows whose expected output came
/// from the original `computeUsageHistory` (other agents stubbed out) under Node 22 with the
/// clock pinned, one Node process per `TZ`. Each zone runs here in a child test process with the
/// same `TZ`, so the C library reads that zone from the start. The sub-agent case's expected
/// output came from the same `computeUsageHistory` under Bun.
#[test]
fn the_history_matches_the_originals_in_each_zone() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../tests/usage_history_aggregate.json"
    ))
    .unwrap();
    let cases = fixture["cases"].as_array().unwrap();
    if let Ok(zone) = std::env::var(ZONE_VAR) {
        let zoned: Vec<&Value> = cases.iter().filter(|c| c["tz"] == zone.as_str()).collect();
        assert!(!zoned.is_empty(), "no case for {zone}");
        zoned.into_iter().for_each(run_case);
        return;
    }
    let mut zones: Vec<&str> = cases.iter().map(|c| c["tz"].as_str().unwrap()).collect();
    zones.dedup();
    for zone in zones {
        let out = Command::new(std::env::current_exe().unwrap())
            .args([TEST_NAME, "--exact", "--test-threads=1"])
            .env("TZ", zone)
            .env(ZONE_VAR, zone)
            .output()
            .unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            out.status.success() && text.contains("1 passed"),
            "{zone}:\n{text}"
        );
    }
}

#[test]
fn a_time_sqlite_reads_in_a_stand_in_year_goes_to_the_original() {
    let clock = LocalTime::new().unwrap();
    assert!(clock.day_key(0.0).is_err());
    assert!(clock.day_key(2_200_000_000_000.0).is_err());
    assert!(clock.day_key(1_800_000_000_000.0).is_ok());
}

#[test]
fn rates_match_on_the_longest_prefix_and_fall_back_to_the_cheapest() {
    let m = pricing::match_model_rate("codex", "GPT-6.2-Sol-preview", 300_000.0).unwrap();
    assert_eq!((m.rate.input_per_m, m.approximate), (4.0, false));
    let m = pricing::match_model_rate("codex", "gpt-6.2-sol", 272_000.0).unwrap();
    assert_eq!(m.rate.input_per_m, 2.0);
    let m = pricing::match_model_rate("claude", "vendor/claude-opus-4-1", 0.0).unwrap();
    assert_eq!(m.rate.input_per_m, 15.0);
    let m = pricing::match_model_rate("claude", "something", 0.0).unwrap();
    assert_eq!((m.rate.input_per_m, m.approximate), (0.8, true));
    assert!(pricing::match_model_rate("nobody", "x", 0.0).is_none());
}

#[test]
fn claude_sub_agent_steps_stay_out_of_steps_per_prompt() {
    let t = Tokens {
        uncached_input: 1.0,
        cached_input: 2.0,
        cache_write_5m: 0.0,
        cache_write_1h: 0.0,
        output: 1.0,
    };
    let mut s = Steps::default();
    for (agent, id) in [
        ("claude", "sess-a"),
        ("claude", "agent-a215b40e39ac3b7fd"),
        ("claude", "agent-a1"),
        ("codex", "agent-x"),
    ] {
        s.add(&t, 0.0, 0.0, step_kind(agent, id));
    }
    assert_eq!((s.steps, s.prompt_steps, s.subagent_steps), (4.0, 1.0, 2.0));
    let json = steps_json(&s).unwrap();
    let keys: Vec<&str> = json.keys().map(String::as_str).collect();
    assert_eq!(&keys[..3], ["steps", "promptSteps", "subagentSteps"]);
}
