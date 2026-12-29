//! `computeUsageHistory` (history/aggregate.ts), `buildCwdLabels` (history/cwd-labels.ts) and
//! `step-stats.ts`, phase 13 step 6-3d-2: the Claude and Codex entries priced and bucketed into
//! the `usage.history` payload. No procedure answers from this yet (see the parent module).
//!
//! Days are local calendar days, as `Date` reads them in the original. The local time rules come
//! from SQLite's `localtime` modifier, which asks the C library (`localtime_r`), so `TZ` and the
//! system zone apply as they do for Node's ICU. A local time the clock skips or shows twice takes
//! the offset from before the transition, as ECMAScript requires.

use std::collections::HashMap;

use rusqlite::Connection;
use serde_json::{Map, Value, json};

use super::pricing::{self, Tokens};
use super::{Collected, Sources, Unreproduced, collect};
use crate::js;
use crate::project_config::js_number;

const DAY_MS: f64 = 86_400_000.0;
const HOUR_MS: f64 = 3_600_000.0;
const TOP_PROJECT_DETAILS: usize = 24;
const TOP_SESSIONS: usize = 20;
/// SQLite reads instants outside 1970 to 2038-01-18 in a stand-in year; those go to the original.
const FIRST_SECOND: f64 = 31_536_000.0; // 1971-01-01
const END_SECOND: f64 = 2_145_916_800.0; // 2038-01-01

/// The process's local time rules.
pub(super) struct LocalTime(Connection);

impl LocalTime {
    pub(super) fn new() -> Result<Self, Unreproduced> {
        Connection::open_in_memory()
            .map(Self)
            .map_err(|_| Unreproduced("no SQLite connection for local time"))
    }

    /// `LocalTZA(t, true)`: local time minus UTC at the instant `t`, in ms.
    fn offset(&self, t: f64) -> Result<f64, Unreproduced> {
        let secs = (t / 1000.0).floor();
        if !(FIRST_SECOND..END_SECOND).contains(&secs) {
            return Err(Unreproduced("a time outside 1971 to 2037"));
        }
        let secs = secs as i64;
        let local: i64 = self
            .0
            .prepare_cached("select cast(strftime('%s', ?1, 'unixepoch', 'localtime') as integer)")
            .and_then(|mut s| s.query_row([secs], |row| row.get(0)))
            .map_err(|_| Unreproduced("SQLite could not read local time"))?;
        Ok(((local - secs) * 1000) as f64)
    }

    /// `LocalTime(t)`.
    fn local(&self, t: f64) -> Result<f64, Unreproduced> {
        Ok(t + self.offset(t)?)
    }

    /// `UTC(local)`: the instant that reads as `local`; in a skipped or repeated hour, the one the
    /// offset from before the transition gives.
    fn utc(&self, local: f64) -> Result<f64, Unreproduced> {
        let before = self.offset(local - 36.0 * HOUR_MS)?;
        let after = self.offset(local + 36.0 * HOUR_MS)?;
        let reads = |t: f64| -> Result<bool, Unreproduced> { Ok(self.local(t)? == local) };
        if before != after && !reads(local - before)? && reads(local - after)? {
            return Ok(local - after);
        }
        Ok(local - before)
    }

    /// `date.setDate(date.getDate() + n)` on a `Date` holding `t`.
    fn add_days(&self, t: f64, n: f64) -> Result<f64, Unreproduced> {
        let local = self.local(t)?;
        let day = (local / DAY_MS).floor();
        self.utc((day + n) * DAY_MS + (local - day * DAY_MS))
    }

    /// The cutoff: local midnight `days - 1` days before `now`, as `setHours(0, 0, 0, 0)` and then
    /// `setDate(getDate() - (days - 1))` make it.
    pub(super) fn cutoff(&self, now_ms: f64, days: u32) -> Result<f64, Unreproduced> {
        let start = self.utc((self.local(now_ms)? / DAY_MS).floor() * DAY_MS)?;
        self.add_days(start, -(f64::from(days) - 1.0))
    }

    /// `dayKey`: the local calendar day, `YYYY-MM-DD`.
    fn day_key(&self, t: f64) -> Result<String, Unreproduced> {
        // `new Date(t)` drops a fraction of a millisecond.
        let local = self.local(t.trunc())?;
        Ok(js::iso_string(local as i64)[..10].to_owned())
    }
}

// ---------------------------------------------------------------------------------------------
// cwd-labels.ts
// ---------------------------------------------------------------------------------------------

/// `CwdLabel`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct CwdLabel {
    pub prefix: String,
    pub label: String,
    pub kind: &'static str,
    pub group: Option<String>,
}

/// The `workspaces` and `projects` rows the original's `prepare` selects, then
/// `buildCwdLabels`. A value that is not text goes to the original.
pub(super) fn read_cwd_labels(db: &Connection) -> Result<Vec<CwdLabel>, Unreproduced> {
    let rows = |sql: &str, width: usize| -> rusqlite::Result<Vec<Vec<Option<String>>>> {
        let mut statement = db.prepare(sql)?;
        statement
            .query_map([], |row| (0..width).map(|i| row.get(i)).collect())?
            .collect()
    };
    let read = || -> rusqlite::Result<_> {
        Ok((
            rows(
                r#"select "worktree_path", "name", "type", "project_id" from "workspaces""#,
                4,
            )?,
            rows(r#"select "id", "repo_path", "name" from "projects""#, 3)?,
        ))
    };
    let (workspaces, projects) = read().map_err(|_| Unreproduced("host.db rows not read"))?;
    Ok(build_cwd_labels(&workspaces, &projects))
}

/// JavaScript truthiness of a text column.
fn text(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|v| !v.is_empty())
}

/// `buildCwdLabels(workspaceRows, projectRows)`, with rows as `[worktree_path, name, type,
/// project_id]` and `[id, repo_path, name]`.
fn build_cwd_labels(
    workspaces: &[Vec<Option<String>>],
    projects: &[Vec<Option<String>>],
) -> Vec<CwdLabel> {
    let mut name_by_id: HashMap<Option<&str>, String> = HashMap::new();
    for row in projects {
        let name = text(&row[2]).map_or_else(
            || js::basename(row[1].as_deref().unwrap_or_default()),
            str::to_owned,
        );
        name_by_id.insert(row[0].as_deref(), name);
    }
    let project_labels: Vec<CwdLabel> = projects
        .iter()
        .filter_map(|row| {
            let repo = text(&row[1])?;
            let label = text(&row[2]).map_or_else(|| js::basename(repo), str::to_owned);
            Some(CwdLabel {
                prefix: repo.to_owned(),
                label: label.clone(),
                kind: "project",
                group: Some(label),
            })
        })
        .collect();
    let workspace_labels: Vec<CwdLabel> = workspaces
        .iter()
        .filter_map(|row| {
            let path = text(&row[0])?;
            let group = text(&row[3]).and_then(|id| name_by_id.get(&Some(id)).cloned());
            if row[2].as_deref() == Some("local")
                && let Some(group) = group.as_deref().filter(|g| !g.is_empty())
            {
                return Some(CwdLabel {
                    prefix: path.to_owned(),
                    label: group.to_owned(),
                    kind: "project",
                    group: Some(group.to_owned()),
                });
            }
            Some(CwdLabel {
                prefix: path.to_owned(),
                label: text(&row[1]).map_or_else(|| js::basename(path), str::to_owned),
                kind: "workspace",
                group,
            })
        })
        .collect();
    let all: Vec<&CwdLabel> = project_labels.iter().chain(&workspace_labels).collect();
    let renamed: Vec<CwdLabel> = workspace_labels
        .iter()
        .map(|entry| {
            if entry.kind != "workspace" {
                return entry.clone();
            }
            let others: Vec<&&CwdLabel> = all
                .iter()
                .filter(|o| o.label == entry.label && o.prefix != entry.prefix)
                .collect();
            if others.is_empty() {
                return entry.clone();
            }
            let suffix = match entry.group.as_deref().filter(|g| !g.is_empty()) {
                Some(group) if others.iter().all(|o| o.group.as_deref() != Some(group)) => {
                    group.to_owned()
                }
                _ => js::basename(&entry.prefix),
            };
            CwdLabel {
                label: format!("{} · {suffix}", entry.label),
                ..entry.clone()
            }
        })
        .collect();
    renamed.into_iter().chain(project_labels).collect()
}

/// `attributeCwd`: the longest known prefix, else the worktree name, else the basename.
fn attribute_cwd(cwd: &str, by_length: &[CwdLabel]) -> (String, &'static str, Option<String>) {
    for l in by_length {
        if cwd == l.prefix
            || (cwd.starts_with(&l.prefix) && cwd.as_bytes().get(l.prefix.len()) == Some(&b'/'))
        {
            return (l.label.clone(), l.kind, l.group.clone());
        }
    }
    let segments: Vec<&str> = cwd.split('/').collect();
    if let Some(i) = segments.iter().rposition(|s| *s == "worktrees")
        && segments.len() > i + 2
        && !segments[i + 2].is_empty()
    {
        return (segments[i + 2].to_owned(), "other", None);
    }
    (js::basename(cwd), "other", None)
}

// ---------------------------------------------------------------------------------------------
// aggregate.ts
// ---------------------------------------------------------------------------------------------

/// A `Map` in insertion order.
struct Ordered<V> {
    at: HashMap<String, usize>,
    items: Vec<(String, V)>,
}

impl<V> Default for Ordered<V> {
    fn default() -> Self {
        Self {
            at: HashMap::new(),
            items: Vec::new(),
        }
    }
}

impl<V> Ordered<V> {
    fn entry(&mut self, key: &str, make: impl FnOnce() -> V) -> &mut V {
        let i = match self.at.get(key) {
            Some(&i) => i,
            None => {
                self.at.insert(key.to_owned(), self.items.len());
                self.items.push((key.to_owned(), make()));
                self.items.len() - 1
            }
        };
        &mut self.items[i].1
    }

    fn get(&self, key: &str) -> Option<&V> {
        self.at.get(key).map(|&i| &self.items[i].1)
    }
}

impl<V: Default> Ordered<V> {
    fn at(&mut self, key: &str) -> &mut V {
        self.entry(key, V::default)
    }
}

#[derive(Default, Clone)]
struct Slice {
    usd: f64,
    tokens: f64,
    agent: &'static str,
    last_ms: Option<f64>,
}

impl Slice {
    fn bump(&mut self, usd: f64, tokens: f64) -> &mut Self {
        self.usd += usd;
        self.tokens += tokens;
        self
    }
}

/// `addStep`'s `countsPrompts` and `subagent`.
#[derive(Clone, Copy)]
enum StepKind {
    Prompted,
    Subagent,
    Other,
}

/// `isClaudeSubagent`: a Claude transcript under `<session>/subagents/agent-<id>.jsonl`, which the
/// parent agent prompts. Only the session id, the file's basename, reaches here.
fn step_kind(agent: &str, session_id: &str) -> StepKind {
    match agent {
        "claude" if session_id.starts_with("agent-") => StepKind::Subagent,
        "claude" => StepKind::Prompted,
        _ => StepKind::Other,
    }
}

/// `StepStats` (step-stats.ts).
#[derive(Default, Clone)]
struct Steps {
    steps: f64,
    prompt_steps: f64,
    subagent_steps: f64,
    context_tokens: f64,
    cache_write_usd: f64,
    estimated_usd: f64,
}

impl Steps {
    /// `addStep`.
    fn add(&mut self, t: &Tokens, cache_write_usd: f64, estimated_usd: f64, kind: StepKind) {
        self.steps += 1.0;
        match kind {
            StepKind::Prompted => self.prompt_steps += 1.0,
            StepKind::Subagent => self.subagent_steps += 1.0,
            StepKind::Other => {}
        }
        self.context_tokens +=
            t.uncached_input + t.cached_input + t.cache_write_5m + t.cache_write_1h;
        self.cache_write_usd += cache_write_usd;
        self.estimated_usd += estimated_usd;
    }
}

#[derive(Default)]
struct Bucket {
    agents: Ordered<Slice>,
    usd: f64,
    tokens: f64,
}

struct ModelRow {
    agent: &'static str,
    model: String,
    usd: f64,
    tokens: f64,
    approximate: bool,
}

struct ProjectRow {
    project: String,
    kind: &'static str,
    group: Option<String>,
    usd: f64,
    tokens: f64,
}

/// `buildDetail`'s day slices, cross-breakdown and sums.
type Detail = (Vec<(String, Slice)>, Vec<(String, Slice)>, f64, f64);

/// A finite number as JavaScript writes it; anything else superjson would tag, so the original
/// answers.
fn n(x: f64) -> Result<Value, Unreproduced> {
    if x.is_finite() {
        Ok(js_number(x))
    } else {
        Err(Unreproduced("a total that is not finite"))
    }
}

/// `b.usd - a.usd` as a sort comparator.
fn by_usd_desc(a: f64, b: f64) -> std::cmp::Ordering {
    let d = b - a;
    if d < 0.0 {
        std::cmp::Ordering::Less
    } else if d > 0.0 {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    }
}

fn steps_json(s: &Steps) -> Result<Map<String, Value>, Unreproduced> {
    Ok(json!({
        "steps": n(s.steps)?,
        "promptSteps": n(s.prompt_steps)?,
        "subagentSteps": n(s.subagent_steps)?,
        "contextTokens": n(s.context_tokens)?,
        "cacheWriteUsd": n(s.cache_write_usd)?,
        "estimatedUsd": n(s.estimated_usd)?,
    })
    .as_object()
    .cloned()
    .unwrap_or_default())
}

fn slice_json(s: &Slice) -> Result<Value, Unreproduced> {
    Ok(json!({"usd": n(s.usd)?, "tokens": n(s.tokens)?}))
}

/// `computeUsageHistory(days, cwdLabels)` for the Claude and Codex entries.
pub(super) fn usage_history(
    sources: &Sources<'_>,
    days: u32,
    cwd_labels: &[CwdLabel],
    now_ms: f64,
    clock: &LocalTime,
) -> Result<Value, Unreproduced> {
    let mut by_length = cwd_labels.to_vec();
    by_length.sort_by_key(|l| std::cmp::Reverse(l.prefix.encode_utf16().count()));
    let cutoff = clock.cutoff(now_ms, days)?;
    let candidates: Vec<String> = cwd_labels.iter().map(|l| l.prefix.clone()).collect();
    let collected = collect(sources, f64::from(days), cutoff, now_ms, &candidates)?;
    aggregate(days, &by_length, &collected, cutoff, clock)
}

fn aggregate(
    days: u32,
    by_length: &[CwdLabel],
    collected: &Collected,
    cutoff: f64,
    clock: &LocalTime,
) -> Result<Value, Unreproduced> {
    let mut buckets_by_day: Ordered<Bucket> = Ordered::default();
    let mut models: Ordered<ModelRow> = Ordered::default();
    let mut projects: Ordered<ProjectRow> = Ordered::default();
    let mut project_days: Ordered<Ordered<Slice>> = Ordered::default();
    let mut project_models: Ordered<Ordered<Slice>> = Ordered::default();
    let mut model_days: Ordered<Ordered<Slice>> = Ordered::default();
    let mut model_projects: Ordered<Ordered<Slice>> = Ordered::default();
    let mut project_sessions: Ordered<Ordered<Slice>> = Ordered::default();
    let mut project_steps: Ordered<Steps> = Ordered::default();
    let mut project_day_steps: Ordered<Ordered<Steps>> = Ordered::default();
    let mut session_steps: Ordered<Ordered<Steps>> = Ordered::default();
    let (mut t_usd, mut t_tokens, mut t_uncached, mut t_cached) = (0.0, 0.0, 0.0, 0.0);
    let (mut t_write, mut t_output, mut t_reasoning, mut t_savings) = (0.0, 0.0, 0.0, 0.0);
    let mut t_approximate = false;

    for e in &collected.entries {
        let rate = pricing::match_model_rate(e.agent, &e.model, e.uncached_input + e.cached_input)
            .ok_or(Unreproduced("an agent with no rate table"))?;
        let t = Tokens {
            uncached_input: e.uncached_input,
            cached_input: e.cached_input,
            cache_write_5m: e.cache_write_5m,
            cache_write_1h: e.cache_write_1h,
            output: e.output,
        };
        // A harness-reported cost beats the list-rate estimate and is never approximate.
        let estimated = e.cost_usd.is_none();
        let usd = e
            .cost_usd
            .unwrap_or_else(|| pricing::cost_usd(rate.rate, &t));
        let tokens =
            e.uncached_input + e.cached_input + e.cache_write_5m + e.cache_write_1h + e.output;

        let day = clock.day_key(e.timestamp_ms)?;
        let bucket = buckets_by_day.at(&day);
        bucket.agents.at(e.agent).bump(usd, tokens);
        bucket.usd += usd;
        bucket.tokens += tokens;

        let model_key = format!("{}|{}", e.agent, e.model);
        let model = models.entry(&model_key, || ModelRow {
            agent: e.agent,
            model: e.model.clone(),
            usd: 0.0,
            tokens: 0.0,
            approximate: false,
        });
        model.approximate = model.approximate || (estimated && rate.approximate);
        model.usd += usd;
        model.tokens += tokens;
        model_days.at(&model_key).at(&day).bump(usd, tokens);

        if let Some(cwd) = e.cwd.as_deref().filter(|c| !c.is_empty()) {
            let (label, kind, group) = attribute_cwd(cwd, by_length);
            let row = projects.entry(&label, || ProjectRow {
                project: label.clone(),
                kind,
                group,
                usd: 0.0,
                tokens: 0.0,
            });
            row.usd += usd;
            row.tokens += tokens;
            project_days.at(&label).at(&day).bump(usd, tokens);
            project_models
                .at(&label)
                .at(&model_key)
                .bump(usd, tokens)
                .agent = e.agent;
            model_projects
                .at(&model_key)
                .at(&label)
                .bump(usd, tokens)
                .agent = e.agent;
            let session = project_sessions
                .at(&label)
                .at(&e.session_id)
                .bump(usd, tokens);
            session.agent = e.agent;
            session.last_ms = Some(session.last_ms.unwrap_or(0.0).max(e.timestamp_ms));
            let write = if estimated {
                pricing::cache_write_usd(rate.rate, &t)
            } else {
                0.0
            };
            let spent = if estimated { usd } else { 0.0 };
            let prompts = step_kind(e.agent, &e.session_id);
            project_steps.at(&label).add(&t, write, spent, prompts);
            project_day_steps
                .at(&label)
                .at(&day)
                .add(&t, write, spent, prompts);
            session_steps
                .at(&label)
                .at(&e.session_id)
                .add(&t, write, spent, prompts);
        }

        t_usd += usd;
        t_tokens += tokens;
        t_uncached += e.uncached_input;
        t_cached += e.cached_input;
        t_write += e.cache_write_5m + e.cache_write_1h;
        t_output += e.output;
        t_reasoning += e.reasoning_output;
        if estimated {
            t_savings += pricing::cache_savings_usd(rate.rate, &t);
            t_approximate = t_approximate || rate.approximate;
        }
    }

    let mut buckets = Vec::new();
    for i in 0..days {
        let key = clock.day_key(clock.add_days(cutoff, f64::from(i))?)?;
        let mut agents = Map::new();
        let (usd, tokens) = match buckets_by_day.get(&key) {
            Some(b) => {
                for (agent, slot) in &b.agents.items {
                    agents.insert(agent.clone(), slice_json(slot)?);
                }
                (b.usd, b.tokens)
            }
            None => (0.0, 0.0),
        };
        buckets.push(json!({"day": key, "agents": agents, "usd": n(usd)?, "tokens": n(tokens)?}));
    }

    let mut sorted_models: Vec<&ModelRow> = models.items.iter().map(|(_, m)| m).collect();
    sorted_models.sort_by(|a, b| by_usd_desc(a.usd, b.usd));
    let mut sorted_projects: Vec<&ProjectRow> = projects.items.iter().map(|(_, p)| p).collect();
    sorted_projects.sort_by(|a, b| by_usd_desc(a.usd, b.usd));

    // `buildDetail`: day slices in day order, the cross-breakdown by cost.
    let build_detail =
        |day_map: Option<&Ordered<Slice>>, cross: Option<&Ordered<Slice>>| -> Detail {
            let mut day_slices: Vec<(String, Slice)> =
                day_map.map(|m| m.items.clone()).unwrap_or_default();
            day_slices.sort_by(|a, b| js::locale_compare(&a.0, &b.0));
            let mut breakdown: Vec<(String, Slice)> =
                cross.map(|m| m.items.clone()).unwrap_or_default();
            breakdown.sort_by(|a, b| by_usd_desc(a.1.usd, b.1.usd));
            let usd = day_slices.iter().fold(0.0, |sum, s| sum + s.1.usd);
            let tokens = day_slices.iter().fold(0.0, |sum, s| sum + s.1.tokens);
            (day_slices, breakdown, usd, tokens)
        };
    let breakdown_json = |breakdown: &[(String, Slice)]| -> Result<Vec<Value>, Unreproduced> {
        breakdown
            .iter()
            .map(|(label, s)| Ok(json!({"label": label, "agent": s.agent, "usd": n(s.usd)?, "tokens": n(s.tokens)?})))
            .collect()
    };

    // A session that ran in two workspaces counts its prompts once, where it took most steps.
    let mut prompt_label: HashMap<&str, &str> = HashMap::new();
    let mut most_steps: HashMap<&str, f64> = HashMap::new();
    for (label, sessions) in &session_steps.items {
        for (id, stats) in &sessions.items {
            if stats.steps > most_steps.get(id.as_str()).copied().unwrap_or(-1.0) {
                most_steps.insert(id, stats.steps);
                prompt_label.insert(id, label);
            }
        }
    }
    let prompts_in = |label: &str, id: &str| -> Option<f64> {
        if prompt_label.get(id) == Some(&label) {
            collected.prompt_counts.get(id).and_then(Value::as_f64)
        } else {
            None
        }
    };
    let prompts_json = |p: Option<f64>| p.map_or(Ok(Value::Null), n);

    let mut project_details = Map::new();
    for row in sorted_projects.iter().take(TOP_PROJECT_DETAILS) {
        let label = row.project.as_str();
        if label == "__proto__" {
            return Err(Unreproduced(
                "a project label a JavaScript object cannot key",
            ));
        }
        let (day_slices, breakdown, usd, tokens) =
            build_detail(project_days.get(label), project_models.get(label));
        let day_steps = project_day_steps.get(label);
        let mut days_json = Vec::new();
        for (day, s) in &day_slices {
            let mut slice = json!({"day": day, "usd": n(s.usd)?, "tokens": n(s.tokens)?});
            if let Some(stats) = day_steps.and_then(|d| d.get(day)) {
                slice["steps"] = n(stats.steps)?;
                slice["subagentSteps"] = n(stats.subagent_steps)?;
                slice["contextTokens"] = n(stats.context_tokens)?;
            }
            days_json.push(slice);
        }
        let all_sessions: &[(String, Slice)] = project_sessions
            .get(label)
            .map_or(&[], |s| s.items.as_slice());
        let mut prompts: Option<f64> = None;
        for (id, _) in all_sessions {
            if let Some(count) = prompts_in(label, id) {
                prompts = Some(prompts.unwrap_or(0.0) + count);
            }
        }
        let mut step_stats = steps_json(&project_steps.get(label).cloned().unwrap_or_default())?;
        step_stats.insert("prompts".into(), prompts_json(prompts)?);
        let steps_by_session = session_steps.get(label);
        let mut sessions: Vec<(f64, Value)> = Vec::new();
        for (id, s) in all_sessions {
            let mut session = json!({
                "id": id,
                "label": collected.session_labels.get(id).cloned().unwrap_or(Value::Null),
                "agent": s.agent,
                "usd": n(s.usd)?,
                "tokens": n(s.tokens)?,
                "lastMs": n(s.last_ms.unwrap_or(0.0))?,
            });
            let stats = steps_by_session
                .and_then(|m| m.get(id))
                .cloned()
                .unwrap_or_default();
            let object = session.as_object_mut().expect("an object");
            object.extend(steps_json(&stats)?);
            object.insert("prompts".into(), prompts_json(prompts_in(label, id))?);
            sessions.push((s.usd, session));
        }
        sessions.sort_by(|a, b| by_usd_desc(a.0, b.0));
        let sessions: Vec<Value> = sessions
            .into_iter()
            .take(TOP_SESSIONS)
            .map(|(_, v)| v)
            .collect();
        project_details.insert(
            label.to_owned(),
            json!({
                "days": days_json,
                "breakdown": breakdown_json(&breakdown)?,
                "usd": n(usd)?,
                "tokens": n(tokens)?,
                "stepStats": step_stats,
                "sessions": sessions,
            }),
        );
    }

    let mut model_details = Map::new();
    for row in &sorted_models {
        let key = format!("{}|{}", row.agent, row.model);
        let (day_slices, breakdown, usd, tokens) =
            build_detail(model_days.get(&key), model_projects.get(&key));
        let days_json: Vec<Value> = day_slices
            .iter()
            .map(|(day, s)| Ok(json!({"day": day, "usd": n(s.usd)?, "tokens": n(s.tokens)?})))
            .collect::<Result<_, Unreproduced>>()?;
        model_details.insert(
            key,
            json!({
                "days": days_json,
                "breakdown": breakdown_json(&breakdown)?,
                "usd": n(usd)?,
                "tokens": n(tokens)?,
            }),
        );
    }

    let models_json: Vec<Value> = sorted_models
        .iter()
        .map(|m| {
            Ok(json!({
                "agent": m.agent,
                "modelProvider": pricing::infer_model_provider(m.agent, &m.model),
                "model": m.model,
                "usd": n(m.usd)?,
                "tokens": n(m.tokens)?,
                "approximate": m.approximate,
            }))
        })
        .collect::<Result<_, Unreproduced>>()?;
    let projects_json: Vec<Value> = sorted_projects
        .iter()
        .map(|p| {
            Ok(json!({
                "project": p.project,
                "kind": p.kind,
                "group": p.group,
                "usd": n(p.usd)?,
                "tokens": n(p.tokens)?,
            }))
        })
        .collect::<Result<_, Unreproduced>>()?;

    Ok(json!({
        "days": days,
        "buckets": buckets,
        "models": models_json,
        "projects": projects_json,
        "projectDetails": js::property_order(project_details),
        "modelDetails": js::property_order(model_details),
        "totals": {
            "usd": n(t_usd)?,
            "tokens": n(t_tokens)?,
            "uncachedInput": n(t_uncached)?,
            "cachedInput": n(t_cached)?,
            "cacheWrite": n(t_write)?,
            "output": n(t_output)?,
            "reasoningOutput": n(t_reasoning)?,
            "cacheSavingsUsd": n(t_savings)?,
            "approximate": t_approximate,
        },
        "scannedFiles": collected.scanned_files,
        "pricingTableUpdated": pricing::PRICING_TABLE_UPDATED,
    }))
}

#[cfg(test)]
mod tests;
