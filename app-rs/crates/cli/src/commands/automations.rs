//! `organon automations` (commands/automations): the local API's `automation.*`, which Electron
//! main forwards to this machine's host (phase 29, D-134).

use chrono::{DateTime, Datelike, Offset, TimeZone, Timelike, Utc};
use organon_host_client::{CliError, host_id};
use serde_json::{Map, Value, json};

use super::target::{self, Scope};
use crate::output::{Outcome, js_text, table, truthy};
use crate::parse::Invocation;
use crate::spec::{Arg, Cmd, Opt};
use crate::{Env, Failure};

fn id_arg() -> Arg {
    Arg::positional("id", "Automation id").required()
}

fn by_id(name: &'static str, description: &'static str) -> Cmd {
    Cmd::command(name, description).arg(id_arg())
}

pub fn specs() -> Vec<Cmd> {
    vec![
        by_id(
            "archive",
            "Archive an automation (stops its triggers and hides it; `unarchive` restores it)",
        ),
        Cmd::command("create", "Create an automation that runs on a schedule or on events")
            .opt(Opt::string("name").required().desc("Human-readable automation name"))
            .opt(Opt::string("prompt").desc("Prompt to send to the agent"))
            .opt(Opt::string("prompt-file").desc("Path to a file containing the prompt"))
            .opt(Opt::string("rrule").desc(
                "RFC 5545 RRULE body, e.g. FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR;BYHOUR=9;BYMINUTE=0. Omit when passing --triggers",
            ))
            .opt(Opt::string("triggers").desc(
                "Trigger set as a JSON array, for event triggers (Slack, GitHub, Linear, ...). See --triggers-file",
            ))
            .opt(Opt::string("triggers-file").desc("Path to a JSON file holding the trigger set"))
            .opt(Opt::string("timezone").desc("IANA timezone (default: host TZ, else UTC)"))
            .opt(Opt::string("dtstart").desc("ISO 8601 start anchor (default: now)"))
            .opt(Opt::string("project").desc(
                "v2 project id for new-workspace-per-run mode. Omit (with no --workspace) to create a project-less session per run",
            ))
            .opt(Opt::string("workspace").desc("existing v2 workspace id — reuses it every run"))
            .opt(Opt::boolean("continue-session").desc(
                "Deliver each run's prompt into the agent session the previous run left, instead of starting another. Without --workspace, the first run's workspace is kept for the next runs",
            ))
            .opt(Opt::string("host").desc(
                "Host the target project/workspace lives on (default: this machine)",
            ))
            .opt(Opt::boolean("local").desc("Run the automation on this machine (the default)"))
            .opt(
                Opt::string("agent")
                    .default(json!("claude"))
                    .desc("Host agent instance id or presetId (claude, codex, ...)."),
            )
            .opt(Opt::string("tag").variadic().desc(
                "Workspace tag applied to each run's created workspace. Repeatable. Each tag files the workspace into a sidebar folder of the same name",
            ))
            .opt(Opt::string("group").desc(
                "Group the automation is listed under in the automations table",
            )),
        by_id(
            "delete",
            "Permanently delete an archived automation and its run history (archive it first)",
        ),
        by_id("get", "Show a single automation's configuration"),
        Cmd::command("list", "List automations in the organization")
            .opt(
                Opt::string("name")
                    .alias("n")
                    .desc("Filter by name (case-insensitive substring match)"),
            )
            .opt(Opt::string("group").desc("Only automations in this group (case-insensitive)"))
            .opt(Opt::boolean("archived").desc("List archived automations instead")),
        by_id("logs", "List recent runs of an automation").opt(
            Opt::number("limit")
                .int()
                .range(1.0, 100.0)
                .default(json!(20))
                .desc("Max runs to return (1-100)"),
        ),
        by_id("pause", "Pause an automation (stops its schedules and event triggers)"),
        Cmd::group(
            "prompt",
            "Read or write an automation's prompt",
            vec![
                by_id("get", "Print an automation's prompt to stdout"),
                by_id("set", "Replace an automation's prompt from a file or stdin").opt(
                    Opt::string("from-file").required().desc(
                        "Path to a markdown file with the new prompt. Use '-' to read from stdin.",
                    ),
                ),
            ],
        ),
        by_id("resume", "Resume a paused automation"),
        by_id("run", "Trigger an automation to run immediately"),
        by_id(
            "unarchive",
            "Restore an archived automation, paused (`resume` starts it)",
        )
        .alias("restore"),
        by_id("update", "Update an automation (name, schedule, triggers, agent, host)")
            .opt(Opt::string("name").desc("New name"))
            .opt(Opt::string("rrule").desc("New RRule body (RFC 5545)"))
            .opt(Opt::string("triggers").desc(
                "Replace the whole trigger set with this JSON array. See --triggers-file",
            ))
            .opt(Opt::string("triggers-file").desc(
                "Path to a JSON file holding the replacement trigger set. Fetch the current set with `organon automations get <id>` and resend the entries you want to keep, with their `id`, or they are deleted",
            ))
            .opt(Opt::string("timezone").desc("New IANA timezone"))
            .opt(Opt::string("dtstart").desc("New ISO 8601 start anchor"))
            .opt(Opt::string("agent").desc(
                "New host agent instance id or presetId (e.g. claude, codex, organon).",
            ))
            .opt(Opt::string("host").desc("New target host id"))
            .opt(Opt::boolean("local").desc("Retarget the automation to this machine"))
            .opt(Opt::string("project").desc("New v2 project id"))
            .opt(Opt::string("workspace").desc("New v2 workspace id"))
            .opt(Opt::boolean("continue-session").desc(
                "Continue the agent session the previous run left (--continue-session) or start a new one each run (--no-continue-session). With no pinned workspace, the next run's workspace is kept for the runs after it",
            ))
            .opt(Opt::boolean("session").desc(
                "Switch to session mode: no project, each run creates a project-less session workspace",
            ))
            .opt(Opt::boolean("enabled").desc("Enable or pause the automation"))
            .opt(Opt::string("tag").variadic().desc(
                "Replace the tag set applied to each run's created workspace. Repeatable",
            ))
            .opt(Opt::boolean("clear-tags").desc("Remove every tag from the automation"))
            .opt(Opt::string("group").desc(
                "Move the automation to this group in the automations table",
            ))
            .opt(Opt::boolean("clear-group").desc("Remove the automation from its group")),
    ]
}

/// `Intl.DateTimeFormat`'s en-US short zone name: the US abbreviations, `UTC`, else `GMT±h[:mm]`.
// shortcut: CLDR's en-US names are only the US and Atlantic metazones; upgrade to ICU data if
// another locale is ever used.
fn zone_name(zone: &str, abbreviation: Option<&str>, offset_secs: i32) -> String {
    const US: [&str; 14] = [
        "EST", "EDT", "CST", "CDT", "MST", "MDT", "PST", "PDT", "AKST", "AKDT", "HST", "HDT",
        "AST", "ADT",
    ];
    if matches!(
        zone,
        "UTC" | "Etc/UTC" | "Etc/UCT" | "UCT" | "Etc/Universal" | "Universal" | "Zulu" | "Etc/Zulu"
    ) {
        return "UTC".into();
    }
    let american = [
        "America/",
        "US/",
        "Canada/",
        "Pacific/Honolulu",
        "Atlantic/Bermuda",
    ]
    .iter()
    .any(|p| zone.starts_with(p));
    if let Some(abbreviation) = abbreviation.filter(|a| american && US.contains(a)) {
        return abbreviation.to_owned();
    }
    if offset_secs == 0 {
        return "GMT".into();
    }
    let sign = if offset_secs < 0 { '-' } else { '+' };
    let (hours, minutes) = (offset_secs.abs() / 3600, offset_secs.abs() % 3600 / 60);
    if minutes == 0 {
        format!("GMT{sign}{hours}")
    } else {
        format!("GMT{sign}{hours}:{minutes:02}")
    }
}

/// `formatDateTimeInTimezone` in en-US: `Jan 2, 2026 at 9:00 AM UTC`; an unknown zone is UTC.
fn format_in_zone(at: DateTime<Utc>, zone: &str) -> String {
    let (zone, tz) = match zone.parse::<chrono_tz::Tz>() {
        Ok(tz) => (zone, tz),
        Err(_) => ("UTC", chrono_tz::UTC),
    };
    let local = tz.from_utc_datetime(&at.naive_utc());
    let offset = local.offset();
    let name = zone_name(
        zone,
        chrono_tz::OffsetName::abbreviation(offset),
        offset.fix().local_minus_utc(),
    );
    let (pm, hour) = local.hour12();
    format!(
        "{} {}, {} at {hour}:{:02} {} {name}",
        MONTHS[local.month0() as usize],
        local.day(),
        local.year(),
        local.minute(),
        if pm { "PM" } else { "AM" },
    )
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `new Date(value)` of an ISO string or a number of milliseconds.
// shortcut: only ISO 8601 with an offset, and a bare date as UTC; the host sends ISO strings.
fn js_date(value: &Value) -> Option<DateTime<Utc>> {
    match value {
        Value::Number(n) => DateTime::from_timestamp_millis(n.as_f64()? as i64),
        Value::String(s) => DateTime::parse_from_rfc3339(s)
            .map(|d| d.with_timezone(&Utc))
            .ok()
            .or_else(|| {
                let day = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()?;
                Some(day.and_hms_opt(0, 0, 0)?.and_utc())
            }),
        _ => None,
    }
}

/// `formatAutomationDate`.
fn format_date(value: Option<&Value>, zone: Option<&Value>) -> String {
    let Some(at) = value.filter(|v| truthy(Some(v))).and_then(js_date) else {
        return "—".into();
    };
    let zone = zone.and_then(Value::as_str).filter(|z| !z.is_empty());
    format_in_zone(at, zone.unwrap_or("UTC"))
}

/// `new Date(options.dtstart)` as superjson sends it: the ISO string.
fn dtstart(invocation: &Invocation<'_>) -> Result<Option<String>, CliError> {
    let Some(raw) = invocation.string("dtstart").filter(|d| !d.is_empty()) else {
        return Ok(None);
    };
    js_date(&json!(raw))
        .map(|at| Some(at.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()))
        .ok_or_else(|| CliError::new("Invalid time value", None))
}

/// `Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC"`.
fn default_timezone(env: &Env) -> String {
    let valid = |zone: &str| zone.parse::<chrono_tz::Tz>().is_ok();
    if let Some(zone) = env.trimmed("TZ").map(|z| z.trim_start_matches(':')) {
        return if valid(zone) {
            zone.to_owned()
        } else {
            "UTC".into()
        };
    }
    std::fs::read_link("/etc/localtime")
        .ok()
        .and_then(|link| {
            let link = link.to_string_lossy().into_owned();
            let (_, zone) = link.split_once("zoneinfo/")?;
            valid(zone).then(|| zone.to_owned())
        })
        .unwrap_or_else(|| "UTC".into())
}

/// A file read failure worded as Node words it.
pub(crate) fn read_error(path: &str, error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::NotFound => {
            format!("ENOENT: no such file or directory, open '{path}'")
        }
        std::io::ErrorKind::PermissionDenied => format!("EACCES: permission denied, open '{path}'"),
        _ => error.to_string(),
    }
}

fn read_file(path: &str) -> Result<String, CliError> {
    std::fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .map_err(|e| CliError::new(read_error(path, &e), None))
}

const TRIGGERS_HINT: &str = r#"Expected a JSON array of {config: {...}}, e.g. [{"config":{"kind":"slack","event":"reaction_added","channels":{"mode":"list","ids":["C123"]},"emoji":{"mode":"list","ids":["bug"]},"actor":{"mode":"any"}}}]."#;

/// `TRIGGER_KIND_CONNECTOR`, and the connectors' display names.
const TRIGGER_KINDS: [(&str, Option<(&str, &str)>); 9] = [
    ("schedule", None),
    ("webhook", None),
    ("github", None),
    ("slack", Some(("slack", "Slack"))),
    ("linear", Some(("linear", "Linear"))),
    ("sentry", Some(("sentry", "Sentry"))),
    ("notion", Some(("notion", "Notion"))),
    (
        "microsoft_teams",
        Some(("microsoft_teams", "Microsoft Teams")),
    ),
    ("gmail", Some(("google", "Google"))),
];

fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, n)| g.len() == n && g.chars().all(|c| c.is_ascii_hexdigit()))
}

/// `draftTriggerSchema.array().max(25)`, as far as the CLI checks it.
// shortcut: checks the shape, the kind and the ids; the host validates each kind's config.
fn trigger_issues(items: &[Value]) -> Vec<String> {
    if items.len() > 25 {
        return vec!["(root): Too big: expected array to have <=25 items".into()];
    }
    let mut issues = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let Some(map) = item.as_object() else {
            issues.push(format!(
                "{i}: Invalid input: expected object, received {}",
                js_type(item)
            ));
            continue;
        };
        if map
            .get("id")
            .is_some_and(|id| !id.as_str().is_some_and(is_uuid))
        {
            issues.push(format!("{i}.id: Invalid UUID"));
        }
        if map
            .get("connectionId")
            .is_some_and(|id| !id.is_null() && !id.as_str().is_some_and(is_uuid))
        {
            issues.push(format!("{i}.connectionId: Invalid UUID"));
        }
        let kind = item.pointer("/config/kind").and_then(Value::as_str);
        if !kind.is_some_and(|k| TRIGGER_KINDS.iter().any(|(name, _)| *name == k)) {
            issues.push(format!("{i}.config: Invalid input"));
        }
    }
    issues
}

fn js_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// `resolveTriggers`: the trigger set of `--triggers` or `--triggers-file`, `None` for neither.
fn resolve_triggers(invocation: &Invocation<'_>) -> Result<Option<Value>, CliError> {
    let inline = invocation.string("triggers").filter(|t| !t.is_empty());
    let file = invocation.string("triggers-file").filter(|t| !t.is_empty());
    let raw = match (inline, file) {
        (Some(_), Some(_)) => {
            return Err(CliError::new(
                "Pass either --triggers or --triggers-file, not both",
                Some(
                    "A trigger write replaces the whole set, so the one that lost would have silently deleted its triggers.",
                ),
            ));
        }
        (Some(inline), None) => inline.to_owned(),
        (None, Some(path)) => std::fs::read_to_string(path).map_err(|e| {
            CliError::new(
                format!(
                    "Could not read the trigger file {path}: {}",
                    read_error(path, &e)
                ),
                Some(TRIGGERS_HINT),
            )
        })?,
        (None, None) => return Ok(None),
    };
    let parsed: Value = serde_json::from_str(&raw).map_err(|e| {
        CliError::new(
            format!("Could not parse the trigger set as JSON: JSON Parse error: {e}"),
            Some(TRIGGERS_HINT),
        )
    })?;
    let Some(items) = parsed.as_array() else {
        return Err(CliError::new(
            "The trigger set must be a JSON array",
            Some(TRIGGERS_HINT),
        ));
    };
    let issues = trigger_issues(items);
    if !issues.is_empty() {
        return Err(CliError::new(
            format!("Invalid trigger set — {}", issues.join("; ")),
            Some(TRIGGERS_HINT),
        ));
    }
    Ok(Some(parsed))
}

/// `missingConnectionError`: the triggers whose connector is not connected, or `None`.
fn missing_connection_error(triggers: &[Value], status: &Value) -> Option<CliError> {
    let mut problems: Vec<(&str, &str, &str)> = Vec::new();
    for trigger in triggers {
        let kind = trigger.pointer("/config/kind").and_then(Value::as_str);
        let Some((connector, name)) = TRIGGER_KINDS
            .iter()
            .find(|(k, _)| Some(*k) == kind)
            .and_then(|(_, c)| *c)
        else {
            continue;
        };
        if problems.iter().any(|(c, _, _)| *c == connector) {
            continue;
        }
        let state = status.get(connector);
        let problem = match trigger
            .get("connectionId")
            .and_then(Value::as_str)
            .filter(|c| !c.is_empty())
        {
            Some(pin) => {
                let account = state
                    .and_then(|s| s.get("accounts"))
                    .and_then(Value::as_array)
                    .and_then(|a| {
                        a.iter()
                            .find(|a| a.get("id").and_then(Value::as_str) == Some(pin))
                    });
                match account {
                    None => Some("foreignPin"),
                    Some(a) if truthy(a.get("needsReauth")) => Some("expired"),
                    Some(_) => None,
                }
            }
            None if truthy(state.and_then(|s| s.get("connected"))) => None,
            None if truthy(state.and_then(|s| s.get("needsReauth"))) => Some("expired"),
            None => Some("missing"),
        };
        if let Some(problem) = problem {
            problems.push((connector, name, problem));
        }
    }
    if problems.is_empty() {
        return None;
    }
    let (mut reasons, mut steps) = (Vec::new(), Vec::new());
    for (_, n, problem) in problems {
        match problem {
            "expired" => {
                reasons.push(format!("your {n} connection expired"));
                steps.push(format!("Reconnect {n} in Settings → Integrations."));
            }
            "foreignPin" => {
                reasons.push(format!(
                    "a {n} trigger is pinned to an account you have not connected"
                ));
                steps.push(format!(
                    "Drop its connectionId, or set it to one of your {n} accounts."
                ));
            }
            _ => {
                reasons.push(format!("you have not connected {n}"));
                steps.push(format!("Connect {n} in Settings → Integrations."));
            }
        }
    }
    steps.push("Then run this command again.".into());
    Some(CliError::new(
        format!("These triggers would never fire: {}", reasons.join("; ")),
        Some(&steps.join(" ")),
    ))
}

/// `assertTriggersConnected`: a failed status read lets the triggers through.
async fn assert_triggers_connected(
    ctx: &crate::context::Context,
    triggers: Option<&Value>,
) -> Result<(), Failure> {
    let (Some(organization), Some(triggers)) = (
        ctx.organization_id.as_deref(),
        triggers.and_then(Value::as_array).filter(|t| !t.is_empty()),
    ) else {
        return Ok(());
    };
    let input = json!({ "organizationId": organization });
    let Ok(Some(status)) = ctx
        .api
        .query("integration.connectionStatus", Some(&input), None)
        .await
    else {
        return Ok(());
    };
    if !truthy(Some(&status)) {
        return Ok(());
    }
    match missing_connection_error(triggers, &status) {
        Some(error) => Err(error.into()),
        None => Ok(()),
    }
}

/// `resolveHostFilter`, which needs no organization.
fn host_filter(invocation: &Invocation<'_>, env: &Env) -> Result<Option<String>, CliError> {
    let host = invocation.string("host").filter(|h| !h.is_empty());
    let local = invocation.boolean("local").unwrap_or(false);
    if host.is_some() && local {
        return Err(CliError::new(
            "Pass either --host or --local, not both",
            Some("Use --local for this machine, --host <id> for a specific host."),
        ));
    }
    if local {
        return Ok(Some(host_id::host_id(env.get("HOST_CLIENT_ID"))));
    }
    Ok(invocation.string("host").map(str::to_owned))
}

/// `resolveAutomationTarget`: `(targetHostId, v2ProjectId)`, with the workspace or project checked
/// on that host.
async fn resolve_target(
    scope: &Scope,
    host: Option<String>,
    workspace: Option<&str>,
    project: Option<&str>,
) -> Result<(String, Value), Failure> {
    let named = host.is_some();
    let target_host = host.unwrap_or_else(|| scope.local_host_id.clone());
    let input = json!({ "organizationId": scope.organization_id });
    let hosts = scope.ctx.api.query("host.list", Some(&input), None).await?;
    let registered = hosts.as_ref().and_then(Value::as_array).is_some_and(|h| {
        h.iter()
            .any(|h| h.get("id").and_then(Value::as_str) == Some(&target_host))
    });
    if !registered {
        return Err(if named {
            CliError::new(
                format!("Host {target_host} is not registered in this organization"),
                Some("Run: organon hosts list"),
            )
        } else {
            CliError::new(
                format!("This machine (host {target_host}) isn't registered with the cloud"),
                Some("Restart the host service (organon stop && organon start), then check: organon hosts list"),
            )
        }
        .into());
    }
    let project = project.filter(|p| !p.is_empty());
    if let Some(workspace) = workspace.filter(|w| !w.is_empty()) {
        let (row, _) = scope.workspace_on(&target_host, workspace).await?;
        let owner = row.get("projectId").cloned().unwrap_or(Value::Null);
        if let Some(project) = project
            && owner.as_str() != Some(project)
        {
            let hint = match owner.as_str() {
                None if owner.is_null() => {
                    format!("Workspace {workspace} is a session (no project)")
                }
                _ => format!(
                    "Workspace {workspace} belongs to project {}",
                    js_text(row.get("projectId"))
                ),
            };
            return Err(CliError::new(
                "--project does not match the workspace's project",
                Some(&hint),
            )
            .into());
        }
        return Ok((target_host, owner));
    }
    let Some(project) = project else {
        return Ok((target_host, Value::Null));
    };
    let host = scope.target(&target_host).await?;
    let projects = host.client.query("project.list", None, None).await?;
    if !projects
        .as_ref()
        .and_then(Value::as_array)
        .is_some_and(|p| {
            p.iter()
                .any(|p| p.get("id").and_then(Value::as_str) == Some(project))
        })
    {
        return Err(CliError::new(
            format!("Project {project} is not set up on host {target_host}"),
            Some("Run: organon projects list"),
        )
        .into());
    }
    Ok((target_host, json!(project)))
}

fn id<'a>(invocation: &'a Invocation<'_>) -> &'a str {
    invocation.arg("id").unwrap_or_default()
}

async fn call(
    invocation: &Invocation<'_>,
    env: &Env,
    mutation: bool,
    path: &str,
    input: Value,
) -> Result<Value, Failure> {
    let ctx = target::context(env, invocation).await?;
    let api = &ctx.api;
    let answer = if mutation {
        api.mutation(path, Some(&input), None).await?
    } else {
        api.query(path, Some(&input), None).await?
    };
    Ok(answer.unwrap_or(Value::Null))
}

fn ok(message: String) -> Outcome {
    Outcome::Data {
        data: Some(json!({ "ok": true })),
        message: Some(message),
    }
}

pub async fn list(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let mut input = Map::new();
    if let Some(name) = invocation.string("name").filter(|n| !n.is_empty()) {
        input.insert("name".into(), json!(name));
    }
    if invocation.boolean("archived") == Some(true) {
        input.insert("archived".into(), json!(true));
    }
    let rows = call(
        invocation,
        env,
        false,
        "automation.list",
        Value::Object(input),
    )
    .await?;
    // `normalizeAutomationGroup`.
    let group = invocation
        .string("group")
        .map(|g| {
            g.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        })
        .filter(|g| !g.is_empty());
    let data = match (group, rows) {
        (Some(group), Value::Array(rows)) => Value::Array(
            rows.into_iter()
                .filter(|r| {
                    r.get("group")
                        .and_then(Value::as_str)
                        .is_some_and(|g| g.to_lowercase() == group)
                })
                .collect(),
        ),
        (_, rows) => rows,
    };
    let shown: Vec<Value> = data
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| {
            let present = |key: &str| target::field(row, key).cloned();
            let count = row
                .get("triggerCount")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let schedule = present("scheduleText")
                .or_else(|| present("rrule"))
                .unwrap_or_else(|| {
                    json!(if count > 0.0 {
                        "event triggered"
                    } else {
                        "no triggers"
                    })
                });
            json!({
                "id": row.get("id"),
                "name": row.get("name"),
                "group": present("group").unwrap_or_else(|| json!("—")),
                "agent": row.get("agent"),
                "schedule": schedule,
                "enabled": if truthy(row.get("enabled")) { "yes" } else { "no" },
                "nextRun": format_date(row.get("nextRunAt"), row.get("timezone")),
            })
        })
        .collect();
    let text = table(
        &Value::Array(shown),
        &[
            "id", "name", "group", "agent", "schedule", "enabled", "nextRun",
        ],
        &[
            "ID", "NAME", "GROUP", "AGENT", "SCHEDULE", "ENABLED", "NEXT RUN",
        ],
        &[],
    );
    Ok(Outcome::Display { data, text })
}

pub async fn get(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let ctx = target::context(env, invocation).await?;
    let input = json!({ "id": id(invocation) });
    let data = ctx.api.query("automation.get", Some(&input), None).await?;
    Ok(Outcome::Data {
        data,
        message: None,
    })
}

pub async fn logs(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let input = json!({
        "automationId": id(invocation),
        "limit": invocation.number("limit").map(crate::output::js_number),
    });
    let data = call(invocation, env, false, "automation.listRuns", input).await?;
    let shown: Vec<Value> = data
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| {
            json!({
                "id": row.get("id"),
                "status": row.get("status"),
                "scheduledFor": format_date(row.get("scheduledFor"), None),
                "dispatchedAt": format_date(row.get("dispatchedAt"), None),
                "host": target::field(row, "hostId").cloned().unwrap_or_else(|| json!("—")),
            })
        })
        .collect();
    let text = table(
        &Value::Array(shown),
        &["id", "status", "scheduledFor", "dispatchedAt", "host"],
        &["RUN ID", "STATUS", "SCHEDULED", "DISPATCHED", "HOST"],
        &[],
    );
    Ok(Outcome::Display { data, text })
}

pub async fn run(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let id = id(invocation);
    let result = call(
        invocation,
        env,
        true,
        "automation.runNow",
        json!({ "id": id }),
    )
    .await?;
    Ok(Outcome::Data {
        message: Some(format!(
            "Dispatched automation {id}. Run id: {}",
            js_text(result.get("runId"))
        )),
        data: Some(result),
    })
}

pub async fn set_enabled(
    invocation: &Invocation<'_>,
    env: &Env,
    enabled: bool,
) -> Result<Outcome, Failure> {
    let id = id(invocation);
    let input = json!({ "id": id, "enabled": enabled });
    let result = call(invocation, env, true, "automation.setEnabled", input).await?;
    let message = if enabled {
        format!(
            "Resumed automation {id}. Next run: {}",
            format_date(result.get("nextRunAt"), result.get("timezone"))
        )
    } else {
        format!("Paused automation {id}")
    };
    Ok(Outcome::Data {
        data: Some(result),
        message: Some(message),
    })
}

/// archive, unarchive and delete: `{ ok: true }` and a line.
pub async fn archive(
    invocation: &Invocation<'_>,
    env: &Env,
    path: &str,
) -> Result<Outcome, Failure> {
    let id = id(invocation);
    call(invocation, env, true, path, json!({ "id": id })).await?;
    Ok(ok(match path {
        "automation.archive" => format!("Archived automation {id}"),
        "automation.unarchive" => format!("Restored automation {id} (paused)"),
        _ => format!("Deleted automation {id}"),
    }))
}

pub async fn prompt_get(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let id = id(invocation);
    let result = call(
        invocation,
        env,
        false,
        "automation.getPrompt",
        json!({ "id": id }),
    )
    .await?;
    let prompt = result.get("prompt").cloned().unwrap_or(Value::Null);
    // `--quiet` is ignored: the raw prompt is the machine-friendly output.
    if invocation.boolean("json") == Some(true) || crate::output::is_agent_mode(env) {
        return Ok(Outcome::Data {
            data: Some(json!({ "id": id, "prompt": prompt })),
            message: None,
        });
    }
    // No trailing newline, so `prompt get > f` and `prompt set --from-file f` round-trip.
    Ok(Outcome::Raw(prompt.as_str().unwrap_or_default().to_owned()))
}

pub async fn prompt_set(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let id = id(invocation);
    let from = invocation.string("from-file").unwrap_or_default();
    let next = if from == "-" {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut std::io::stdin(), &mut bytes)
            .map_err(|e| CliError::new(e.to_string(), None))?;
        String::from_utf8_lossy(&bytes).into_owned()
    } else {
        read_file(from)?
    };
    if next.trim().is_empty() {
        return Err(CliError::new("Refusing to write an empty prompt.", None).into());
    }
    let input = json!({ "id": id, "prompt": next });
    let result = call(invocation, env, true, "automation.setPrompt", input).await?;
    let length = crate::output::js_len(&next);
    Ok(Outcome::Data {
        data: Some(json!({ "id": result.get("id"), "name": result.get("name"), "length": length })),
        message: Some(format!(
            "Updated prompt for \"{}\" ({length} chars).",
            js_text(result.get("name"))
        )),
    })
}

fn put(input: &mut Map<String, Value>, key: &str, value: Option<&str>) {
    if let Some(value) = value {
        input.insert(key.into(), json!(value));
    }
}

pub async fn create(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let ctx = target::context(env, invocation).await?;
    let prompt = match (
        invocation.string("prompt").filter(|p| !p.is_empty()),
        invocation.string("prompt-file").filter(|p| !p.is_empty()),
    ) {
        (Some(prompt), _) => prompt.to_owned(),
        (None, Some(path)) => read_file(path)?.trim().to_owned(),
        (None, None) => String::new(),
    };
    if prompt.is_empty() {
        return Err(CliError::new("Provide --prompt <text> or --prompt-file <path>", None).into());
    }
    let triggers = resolve_triggers(invocation)?;
    let rrule = invocation.string("rrule").filter(|r| !r.is_empty());
    if triggers.is_none() && rrule.is_none() {
        return Err(CliError::new(
            "An automation needs something to fire it",
            Some(
                "Pass --rrule <RRULE> for a schedule, or --triggers-file <path> for event triggers",
            ),
        )
        .into());
    }
    let scope = target::scope(env, ctx)?;
    let workspace = invocation.string("workspace");
    let (host, project) = resolve_target(
        &scope,
        host_filter(invocation, env)?,
        workspace,
        invocation.string("project"),
    )
    .await?;
    assert_triggers_connected(&scope.ctx, triggers.as_ref()).await?;

    let mut input = Map::new();
    put(&mut input, "name", invocation.string("name"));
    input.insert("prompt".into(), json!(prompt));
    put(&mut input, "agent", invocation.string("agent"));
    input.insert("targetHostId".into(), json!(host));
    input.insert("v2ProjectId".into(), project);
    put(&mut input, "v2WorkspaceId", workspace);
    if let Some(continue_session) = invocation.boolean("continue-session") {
        input.insert("continueAgentSession".into(), json!(continue_session));
    }
    put(&mut input, "rrule", invocation.string("rrule"));
    put(&mut input, "dtstart", dtstart(invocation)?.as_deref());
    let timezone = invocation.string("timezone").map(str::to_owned);
    input.insert(
        "timezone".into(),
        json!(timezone.unwrap_or_else(|| default_timezone(env))),
    );
    if let Some(triggers) = triggers {
        input.insert("triggers".into(), triggers);
    }
    if let Some(tags) = invocation.strings("tag").filter(|t| !t.is_empty()) {
        input.insert("tags".into(), json!(tags));
    }
    put(
        &mut input,
        "group",
        invocation.string("group").filter(|g| !g.is_empty()),
    );

    let input = Value::Object(input);
    let result = scope
        .ctx
        .api
        .mutation("automation.create", Some(&input), None)
        .await?
        .unwrap_or(Value::Null);
    let schedule = if truthy(result.get("nextRunAt")) {
        format!(
            "\nNext run: {}",
            format_date(result.get("nextRunAt"), result.get("timezone"))
        )
    } else {
        String::new()
    };
    Ok(Outcome::Data {
        message: Some(format!(
            "Created automation \"{}\" ({}){schedule}",
            js_text(result.get("name")),
            js_text(result.get("id")),
        )),
        data: Some(result),
    })
}

pub async fn update(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let ctx = target::context(env, invocation).await?;
    let id = id(invocation);
    let given = |name: &str| invocation.string(name).is_some_and(|v| !v.is_empty());
    let on = |name: &str| invocation.boolean(name) == Some(true);
    let tags = invocation.strings("tag").filter(|t| !t.is_empty());
    // Every refusal before any mutation: `setEnabled` below must not run for one.
    if on("session") && (given("workspace") || given("project")) {
        return Err(CliError::new(
            "--session cannot be combined with --project or --workspace",
            None,
        )
        .into());
    }
    if tags.is_some() && on("clear-tags") {
        return Err(CliError::new(
            "Cannot combine --tag and --clear-tags",
            Some("Pass one or the other"),
        )
        .into());
    }
    if given("group") && on("clear-group") {
        return Err(CliError::new(
            "Cannot combine --group and --clear-group",
            Some("Pass one or the other"),
        )
        .into());
    }
    if given("rrule") && (given("triggers") || given("triggers-file")) {
        return Err(CliError::new(
            "Pass a schedule either as --rrule or inside the trigger set, not both",
            Some("The server refuses the combination; add a schedule trigger to the set instead."),
        )
        .into());
    }
    let triggers = resolve_triggers(invocation)?;
    assert_triggers_connected(&ctx, triggers.as_ref()).await?;
    let target_host = host_filter(invocation, env)?;
    let (target, ctx) = if given("workspace") || given("project") {
        let scope = target::scope(env, ctx)?;
        let target = resolve_target(
            &scope,
            target_host.clone(),
            invocation.string("workspace"),
            invocation.string("project"),
        )
        .await?;
        (Some(target), scope.ctx)
    } else {
        (None, ctx)
    };
    if let Some(enabled) = invocation.boolean("enabled") {
        let input = json!({ "id": id, "enabled": enabled });
        ctx.api
            .mutation("automation.setEnabled", Some(&input), None)
            .await?;
    }

    let mut input = Map::new();
    input.insert("id".into(), json!(id));
    put(&mut input, "name", invocation.string("name"));
    put(&mut input, "rrule", invocation.string("rrule"));
    put(&mut input, "timezone", invocation.string("timezone"));
    put(&mut input, "dtstart", dtstart(invocation)?.as_deref());
    put(&mut input, "agent", invocation.string("agent"));
    if let Some(triggers) = triggers {
        input.insert("triggers".into(), triggers);
    }
    put(&mut input, "targetHostId", target_host.as_deref());
    put(&mut input, "v2ProjectId", invocation.string("project"));
    put(&mut input, "v2WorkspaceId", invocation.string("workspace"));
    if on("session") {
        input.insert("v2ProjectId".into(), Value::Null);
        input.insert("v2WorkspaceId".into(), Value::Null);
    }
    if let Some(continue_session) = invocation.boolean("continue-session") {
        input.insert("continueAgentSession".into(), json!(continue_session));
    }
    if on("clear-tags") {
        input.insert("tags".into(), json!([]));
    } else if let Some(tags) = tags {
        input.insert("tags".into(), json!(tags));
    }
    if on("clear-group") {
        input.insert("group".into(), Value::Null);
    } else if given("group") {
        put(&mut input, "group", invocation.string("group"));
    }
    if let Some((host, project)) = target {
        input.insert("targetHostId".into(), json!(host));
        input.insert("v2ProjectId".into(), project);
    }
    let input = Value::Object(input);
    let result = ctx
        .api
        .mutation("automation.update", Some(&input), None)
        .await?
        .unwrap_or(Value::Null);
    Ok(Outcome::Data {
        message: Some(format!(
            "Updated automation \"{}\"",
            js_text(result.get("name"))
        )),
        data: Some(result),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(iso: &str) -> DateTime<Utc> {
        js_date(&json!(iso)).unwrap()
    }

    #[test]
    fn dates_read_as_intl_en_us_prints_them() {
        assert_eq!(
            format_in_zone(at("2026-01-02T09:00:00.000Z"), "UTC"),
            "Jan 2, 2026 at 9:00 AM UTC"
        );
        assert_eq!(
            format_in_zone(at("2026-07-02T00:05:00Z"), "America/New_York"),
            "Jul 1, 2026 at 8:05 PM EDT"
        );
        assert_eq!(
            format_in_zone(at("2026-01-02T12:30:00Z"), "Asia/Jakarta"),
            "Jan 2, 2026 at 7:30 PM GMT+7"
        );
        assert_eq!(
            format_in_zone(at("2026-01-02T12:30:00Z"), "Asia/Kolkata"),
            "Jan 2, 2026 at 6:00 PM GMT+5:30"
        );
        assert_eq!(
            format_in_zone(at("2026-01-02T12:30:00Z"), "Europe/London"),
            "Jan 2, 2026 at 12:30 PM GMT"
        );
        assert_eq!(
            format_in_zone(at("2026-01-02T12:30:00Z"), "Not/AZone"),
            "Jan 2, 2026 at 12:30 PM UTC"
        );
        assert_eq!(format_date(Some(&json!(null)), None), "—");
        assert_eq!(format_date(Some(&json!("soon")), None), "—");
    }

    #[test]
    fn unconnected_trigger_kinds_are_refused_as_the_ts_cli_refuses_them() {
        let triggers = [
            json!({ "config": { "kind": "slack" } }),
            json!({ "config": { "kind": "schedule" } }),
            json!({ "config": { "kind": "gmail" }, "connectionId": "c1" }),
            json!({ "config": { "kind": "linear" } }),
        ];
        let status = json!({
            "google": { "accounts": [{ "id": "c2", "needsReauth": false }] },
            "linear": { "connected": false, "needsReauth": true },
        });
        let error = missing_connection_error(&triggers, &status).unwrap();
        assert_eq!(
            error.message,
            "These triggers would never fire: you have not connected Slack; a Google trigger is pinned to an account you have not connected; your Linear connection expired"
        );
        assert_eq!(
            error.hint.as_deref(),
            Some(
                "Connect Slack in Settings → Integrations. Drop its connectionId, or set it to one of your Google accounts. Reconnect Linear in Settings → Integrations. Then run this command again."
            )
        );
        assert!(missing_connection_error(&triggers[1..2], &json!({})).is_none());
    }

    #[test]
    fn trigger_sets_are_checked_before_they_are_sent() {
        let items = [json!(1), json!({ "id": "x", "config": { "kind": "nope" } })];
        assert_eq!(
            trigger_issues(&items),
            [
                "0: Invalid input: expected object, received number",
                "1.id: Invalid UUID",
                "1.config: Invalid input"
            ]
        );
        let many = vec![json!({ "config": { "kind": "schedule" } }); 26];
        assert_eq!(
            trigger_issues(&many),
            ["(root): Too big: expected array to have <=25 items"]
        );
        assert!(trigger_issues(&many[..25]).is_empty());
    }
}
