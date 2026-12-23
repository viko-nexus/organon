//! `computeLeaderboardPayload` (history/leaderboard-days.ts), `groupFactoryDays`
//! (factory-days.ts) and `countAgentPrsByDay` (agent-prs.ts), phase 13 step 6-3d-5: the
//! usage entries bucketed by UTC day for the leaderboard, with the factory stats and the merged
//! agent PRs from host.db.

use rusqlite::Connection;
use serde_json::{Map, Value, json};

use super::pricing::{self, Tokens};
use super::{Collected, Unreproduced};
use crate::js;
use crate::project_config::js_number;

const DAY_MS: f64 = 86_400_000.0;
const BUCKET_MS: f64 = 15.0 * 60_000.0;
/// `new Date(t)` holds no time past this many milliseconds from the epoch.
const MAX_TIME_MS: f64 = 8.64e15;

/// `utcMidnightCutoff(days, now)`: UTC midnight `days - 1` days before `now`.
pub(super) fn utc_midnight_cutoff(days: u32, now_ms: f64) -> f64 {
    (now_ms / DAY_MS).floor() * DAY_MS - (f64::from(days) - 1.0) * DAY_MS
}

/// `new Date(t).toISOString().slice(0, 10)`; a time `Date` cannot hold throws there.
fn utc_day_key(t: f64) -> Result<String, Unreproduced> {
    let t = t.trunc();
    if t.is_nan() || t.abs() > MAX_TIME_MS {
        return Err(Unreproduced("a time toISOString refuses"));
    }
    Ok(js::iso_string(t as i64)[..10].to_owned())
}

/// `Number(x.toFixed(6))`: `toFixed` picks the larger of two equally near results, where
/// Rust's formatting picks the even one.
fn fixed6(x: f64) -> f64 {
    let magnitude = x.abs();
    let exact = format!("{magnitude:.40}");
    let (_, decimals) = exact.split_once('.').unwrap_or((&exact, ""));
    let tie = decimals.len() > 6 && decimals[6..].trim_end_matches('0') == "5";
    let rounded = if tie {
        let up = (magnitude * 1e6).ceil() / 1e6;
        format!("{up:.6}")
    } else {
        format!("{magnitude:.6}")
    };
    let value: f64 = rounded.parse().unwrap_or(magnitude);
    if x < 0.0 { -value } else { value }
}

/// A leaderboard row while it adds up.
struct Bucket {
    day: String,
    agent: &'static str,
    model: String,
    t: [f64; 6],
    usd: f64,
    approximate: bool,
    sessions: Vec<String>,
}

/// `groupEntriesByDay`.
fn group_entries_by_day(collected: &Collected) -> Result<Vec<Value>, Unreproduced> {
    let mut buckets: Vec<Bucket> = Vec::new();
    let mut index: Map<String, Value> = Map::new();
    for e in &collected.entries {
        let day = utc_day_key(e.timestamp_ms)?;
        let key = format!("{day}|{}|{}", e.agent, e.model);
        let at = match index.get(&key).and_then(Value::as_u64) {
            Some(at) => at as usize,
            None => {
                index.insert(key, json!(buckets.len()));
                buckets.push(Bucket {
                    day,
                    agent: e.agent,
                    model: e.model.clone(),
                    t: [0.0; 6],
                    usd: 0.0,
                    approximate: false,
                    sessions: Vec::new(),
                });
                buckets.len() - 1
            }
        };
        let rate = pricing::match_model_rate(e.agent, &e.model, e.uncached_input + e.cached_input)
            .ok_or(Unreproduced("an agent with no rate table"))?;
        let b = &mut buckets[at];
        let parts = [
            e.uncached_input,
            e.cached_input,
            e.cache_write_5m,
            e.cache_write_1h,
            e.output,
            e.reasoning_output,
        ];
        for (sum, part) in b.t.iter_mut().zip(parts) {
            *sum += part;
        }
        b.usd += e.cost_usd.unwrap_or_else(|| {
            pricing::cost_usd(
                rate.rate,
                &Tokens {
                    uncached_input: e.uncached_input,
                    cached_input: e.cached_input,
                    cache_write_5m: e.cache_write_5m,
                    cache_write_1h: e.cache_write_1h,
                    output: e.output,
                },
            )
        });
        b.approximate = b.approximate || (e.cost_usd.is_none() && rate.approximate);
        if !b.sessions.contains(&e.session_id) {
            b.sessions.push(e.session_id.clone());
        }
    }
    // A stable sort, as V8's: by day, then by model within a day.
    buckets.sort_by(|a, b| {
        if a.day == b.day {
            js::locale_compare(&a.model, &b.model)
        } else {
            a.day.cmp(&b.day)
        }
    });
    buckets
        .into_iter()
        .map(|b| {
            let number = |x: f64| {
                if x.is_finite() {
                    Ok(js_number(x))
                } else {
                    Err(Unreproduced("a total that is not finite"))
                }
            };
            Ok(json!({
                "day": b.day,
                "provider": b.agent,
                "model": b.model,
                "uncachedInput": number(b.t[0])?,
                "cachedInput": number(b.t[1])?,
                "cacheWrite5m": number(b.t[2])?,
                "cacheWrite1h": number(b.t[3])?,
                "output": number(b.t[4])?,
                "reasoningOutput": number(b.t[5])?,
                "usdEstimate": number(fixed6(b.usd))?,
                "approximate": b.approximate,
                "sessions": b.sessions.len(),
            }))
        })
        .collect()
}

/// `median`.
fn median(mut values: Vec<usize>) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_unstable();
    let mid = values.len() >> 1;
    if values.len() % 2 == 1 {
        values[mid] as f64
    } else {
        (values[mid - 1] + values[mid]) as f64 / 2.0
    }
}

/// A factory day: its sessions, and per 15-minute slot the sessions seen in it.
type Day = (String, Vec<String>, Vec<(i64, Vec<String>)>);

/// `groupFactoryDays(entries, agentPrsByDay)`.
fn group_factory_days(
    collected: &Collected,
    agent_prs_by_day: &Map<String, Value>,
) -> Result<Vec<Value>, Unreproduced> {
    let mut days: Vec<Day> = Vec::new();
    let at_day = |days: &mut Vec<_>, day: String| -> usize {
        match days.iter().position(|(d, _, _): &(String, _, _)| *d == day) {
            Some(at) => at,
            None => {
                days.push((day, Vec::new(), Vec::new()));
                days.len() - 1
            }
        }
    };
    for e in &collected.entries {
        let at = at_day(&mut days, utc_day_key(e.timestamp_ms)?);
        let (_, sessions, slots) = &mut days[at];
        if !sessions.contains(&e.session_id) {
            sessions.push(e.session_id.clone());
        }
        let slot = (e.timestamp_ms / BUCKET_MS).floor() as i64;
        let slot = match slots.iter().position(|(s, _)| *s == slot) {
            Some(i) => &mut slots[i].1,
            None => {
                slots.push((slot, Vec::new()));
                &mut slots.last_mut().unwrap().1
            }
        };
        if !slot.contains(&e.session_id) {
            slot.push(e.session_id.clone());
        }
    }
    for day in agent_prs_by_day.keys() {
        at_day(&mut days, day.clone());
    }
    days.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(days
        .into_iter()
        .map(|(day, sessions, slots)| {
            let merged = agent_prs_by_day.get(&day).cloned().unwrap_or(json!(0));
            json!({
                "day": day,
                "sessions": sessions.len(),
                "parallelSessions": js_number(median(
                    slots.iter().map(|(_, s)| s.len()).collect()
                )),
                "agentPrsMerged": merged,
            })
        })
        .collect())
}

/// The `LeaderboardPayload` of `computeLeaderboardPayload` for entries already collected.
pub(super) fn leaderboard_payload(
    collected: &Collected,
    agent_prs_by_day: &Map<String, Value>,
) -> Result<Value, Unreproduced> {
    Ok(json!({
        "payloadVersion": 2,
        "pricingTableUpdated": pricing::PRICING_TABLE_UPDATED,
        "days": group_entries_by_day(collected)?,
        "factoryDays": group_factory_days(collected, agent_prs_by_day)?,
    }))
}

/// `countAgentPrsByDay(db, days, now)`: PRs merged since the cutoff from a workspace an agent
/// ran in (or one since archived), per UTC day of merge.
pub(super) fn count_agent_prs_by_day(
    db: &Connection,
    days: u32,
    now_ms: f64,
) -> Result<Map<String, Value>, Unreproduced> {
    let cutoff = utc_midnight_cutoff(days, now_ms);
    let sql = "SELECT DISTINCT pull_requests.id, pull_requests.merged_at
         FROM pull_requests
         INNER JOIN workspace_pull_requests
           ON workspace_pull_requests.pull_request_id = pull_requests.id
         LEFT JOIN terminal_agent_bindings
           ON terminal_agent_bindings.workspace_id = workspace_pull_requests.workspace_id
         LEFT JOIN workspaces ON workspaces.id = workspace_pull_requests.workspace_id
         WHERE pull_requests.merged_at IS NOT NULL
           AND pull_requests.merged_at >= ?1
           AND (terminal_agent_bindings.terminal_id IS NOT NULL
                OR workspaces.archived_at IS NOT NULL)";
    let read = || -> rusqlite::Result<Vec<rusqlite::types::Value>> {
        let mut statement = db.prepare(sql)?;
        statement
            .query_map([cutoff], |row| row.get::<_, rusqlite::types::Value>(1))?
            .collect()
    };
    let rows = read().map_err(|_| Unreproduced("a host.db read that failed"))?;
    let mut by_day = Map::new();
    for merged_at in rows {
        let ms = match merged_at {
            rusqlite::types::Value::Integer(n) => n as f64,
            rusqlite::types::Value::Real(f) => f,
            // drizzle's integer column hands text or a blob through as it is.
            _ => return Err(Unreproduced("a merged_at that is not a number")),
        };
        let day = utc_day_key(ms)?;
        let count = by_day.get(&day).and_then(Value::as_f64).unwrap_or(0.0) + 1.0;
        by_day.insert(day, js_number(count));
    }
    Ok(by_day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_fixed_rounds_a_tie_up_as_javascript_does() {
        assert_eq!(fixed6(1.0 / 128.0), 0.007813);
        assert_eq!(fixed6(0.1 + 0.2), 0.3);
        assert_eq!(fixed6(1.234_567_4), 1.234_567);
        assert_eq!(fixed6(0.0), 0.0);
    }

    #[test]
    fn the_utc_cutoff_is_midnight_days_back() {
        assert_eq!(
            utc_midnight_cutoff(1, 86_400_000.0 * 3.0 + 5.0),
            86_400_000.0 * 3.0
        );
        assert_eq!(
            utc_midnight_cutoff(3, 86_400_000.0 * 3.0 + 5.0),
            86_400_000.0
        );
        assert!(utc_day_key(9e15).is_err());
    }

    /// `tests/usage_history_leaderboard.json`: the 6-3d-3 scratch home of every local agent and a
    /// host.db of merged PRs, whose expected output came from the original `countAgentPrsByDay`
    /// (drizzle's own query over `node:sqlite`) and `computeLeaderboardPayload` (Cursor signed
    /// out) under Node 22 with the clock pinned.
    #[test]
    fn the_leaderboard_matches_the_original_on_the_shared_fixture() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../tests/usage_history_leaderboard.json"
        ))
        .unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().join("home");
            for (rel, file) in case["files"].as_object().unwrap() {
                let path = home.join(rel);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                let text: String = file["lines"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|l| format!("{}\n", l.as_str().unwrap()))
                    .collect();
                std::fs::write(&path, text).unwrap();
                let ms = file["mtimeMs"].as_f64().unwrap() as u64;
                std::fs::File::options()
                    .write(true)
                    .open(&path)
                    .unwrap()
                    .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms))
                    .unwrap();
            }
            for (rel, sql) in case["dbs"].as_object().unwrap() {
                let path = home.join(rel);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                Connection::open(&path)
                    .unwrap()
                    .execute_batch(sql.as_str().unwrap())
                    .unwrap();
            }
            let host = Connection::open_in_memory().unwrap();
            host.execute_batch(case["host"].as_str().unwrap()).unwrap();
            let (now, days) = (
                case["now"].as_f64().unwrap(),
                case["days"].as_u64().unwrap() as u32,
            );
            let prs = count_agent_prs_by_day(&host, days, now).unwrap();
            let want = &case["expected"];
            assert_eq!(
                Value::Object(prs.clone()),
                want["agentPrsByDay"],
                "{name}: PRs"
            );
            let env = crate::procedures::usage::Env::from_env(&|_: &str| None);
            let sources = super::super::Sources {
                home: home.to_str().unwrap(),
                claude_config_dir: None,
                env: &env,
                cursor_events: &|| Ok(None),
            };
            let cutoff = utc_midnight_cutoff(days, now);
            let collected =
                super::super::collect(&sources, f64::from(days), cutoff, now, &[]).unwrap();
            let got = leaderboard_payload(&collected, &prs).unwrap();
            assert_eq!(
                serde_json::to_string(&got).unwrap(),
                serde_json::to_string(&want["payload"]).unwrap(),
                "{name}"
            );
        }
    }
}
