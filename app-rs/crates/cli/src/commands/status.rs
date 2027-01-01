//! `organon status` (commands/status/command.ts).

use organon_host_client::{host_id, manifest};
use serde_json::{Map, Value, json};

use crate::context::{Context, now_ms};
use crate::host;
use crate::output::Outcome;
use crate::parse::Invocation;
use crate::spec::{Cmd, Opt};
use crate::{Env, Failure};

pub fn spec() -> Cmd {
    Cmd::command("status", "Check host service status")
        .opt(Opt::string("org").desc("Organization (id, slug, or name); defaults to active"))
}

/// `fetchHostName`: the host's name from the API's host list; both `None` when the API does not
/// answer, which is not evidence of a missing registration.
async fn host_name(
    ctx: &Context,
    organization_id: &str,
    host_id: &str,
) -> (Option<String>, Option<bool>) {
    let input = json!({ "organizationId": organization_id });
    let Ok(hosts) = ctx.api.query("host.list", Some(&input), None).await else {
        return (None, None);
    };
    let row = hosts.as_ref().and_then(Value::as_array).and_then(|rows| {
        rows.iter()
            .find(|r| r.get("id").and_then(Value::as_str) == Some(host_id))
    });
    let name = row
        .and_then(|r| r.get("name"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    (name, Some(row.is_some()))
}

/// `new URL(endpoint).port` as a number: 0 when there is none or it is the scheme's default.
fn port(endpoint: &str) -> u16 {
    let (scheme, rest) = endpoint.split_once("://").unwrap_or(("", endpoint));
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let port = authority
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok())
        .unwrap_or(0);
    match (scheme, port) {
        ("http" | "ws", 80) | ("https" | "wss", 443) => 0,
        _ => port,
    }
}

/// `formatDistanceToNowStrict` (date-fns 4, en-US, rounding to nearest).
pub fn distance_strict(milliseconds: i64) -> String {
    let milliseconds = milliseconds.abs() as f64;
    let minutes = milliseconds / 60_000.0;
    const DAY: f64 = 1_440.0;
    const MONTH: f64 = 43_200.0;
    const YEAR: f64 = 525_600.0;
    // Math.round: halves go up.
    let round = |n: f64| (n + 0.5).floor() as i64;
    let (count, unit) = if minutes < 1.0 {
        (round(milliseconds / 1000.0), "second")
    } else if minutes < 60.0 {
        (round(minutes), "minute")
    } else if minutes < DAY {
        (round(minutes / 60.0), "hour")
    } else if minutes < MONTH {
        (round(minutes / DAY), "day")
    } else if minutes < YEAR {
        match round(minutes / MONTH) {
            12 => (1, "year"),
            months => (months, "month"),
        }
    } else {
        (round(minutes / YEAR), "year")
    };
    if count == 1 {
        format!("1 {unit}")
    } else {
        format!("{count} {unit}s")
    }
}

pub async fn run(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let ctx = crate::context::resolve(env, invocation.string("api-key"), true).await?;
    let org = crate::org::from_context(&ctx, invocation.string("org")).await?;
    let local_host_id = host_id::host_id(env.get("HOST_CLIENT_ID"));
    let Some(held) = manifest::read(&manifest::dir(&ctx.app_home, &org.id)) else {
        return Ok(Outcome::Data {
            data: Some(
                json!({ "running": false, "organizationId": org.id, "hostId": local_host_id }),
            ),
            message: Some(format!(
                "Not running for {} (hostId {local_host_id})",
                org.name
            )),
        });
    };
    let stale = |why: &str| Outcome::Data {
        data: Some(json!({
            "running": false, "stale": true, "pid": held.pid,
            "organizationId": org.id, "hostId": local_host_id,
        })),
        message: Some(format!(
            "Stale manifest for {} (pid {} {why})",
            org.name, held.pid
        )),
    };
    if !manifest::is_process_alive(held.pid) {
        return Ok(stale("is dead"));
    }
    // A live pid alone doesn't prove it's ours: pids are recycled.
    if !host::owns_manifest(&held).await {
        return Ok(stale("belongs to a different process"));
    }
    let (health, (name, listed)) = tokio::join!(
        host::check_health(&held.endpoint, &held.auth_token),
        host_name(&ctx, &org.id, &local_host_id),
    );
    let now = now_ms();
    let uptime = distance_strict(now - held.started_at);
    // Trust the host's own registration state when it reports one.
    let registered = health.cloud_registered.or(listed);
    let warning = if health.healthy && registered == Some(false) {
        let why = health
            .registration_error
            .as_ref()
            .map(|e| format!(" ({e})"))
            .unwrap_or_default();
        format!(
            "\nWarning: not registered with the cloud for {}{why} — hosts list and automations won't see this machine\nHint: check host-service.log; registration retries automatically, or run: organon stop && organon start",
            org.name
        )
    } else {
        String::new()
    };
    let mut data = Map::new();
    data.insert("running".into(), json!(true));
    data.insert("healthy".into(), json!(health.healthy));
    data.insert("pid".into(), json!(held.pid));
    data.insert("port".into(), json!(port(&held.endpoint)));
    data.insert("endpoint".into(), json!(held.endpoint));
    data.insert("organizationId".into(), json!(org.id));
    data.insert("hostId".into(), json!(local_host_id));
    data.insert("hostName".into(), json!(name));
    if let Some(version) = &health.version {
        data.insert("hostServiceVersion".into(), json!(version));
    }
    if let Some(registered) = registered {
        data.insert("cloudRegistered".into(), json!(registered));
    }
    if let Some(error) = health.registration_error.as_ref().filter(|e| !e.is_empty()) {
        data.insert("registrationError".into(), json!(error));
    }
    data.insert(
        "uptimeSec".into(),
        json!(((now - held.started_at) as f64 / 1000.0).floor() as i64),
    );
    let short: String = local_host_id.chars().take(8).collect();
    let who = match &name {
        Some(name) if !name.is_empty() => format!("{name} ({short}…)"),
        _ => format!("host {short}…"),
    };
    let unhealthy = if health.healthy {
        ""
    } else {
        " — not responding to health check"
    };
    Ok(Outcome::Data {
        data: Some(Value::Object(data)),
        message: Some(format!(
            "{}: {who} running (pid {}, up {uptime}){unhealthy}{warning}",
            org.name, held.pid
        )),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_as_date_fns_words_it() {
        let cases = [
            (0, "0 seconds"),
            (1_000, "1 second"),
            (59_000, "59 seconds"),
            (60_000, "1 minute"),
            (89_000, "1 minute"),
            (90_000, "2 minutes"),
            (3_599_000, "60 minutes"),
            (3_600_000, "1 hour"),
            (86_400_000, "1 day"),
            (45 * 86_400_000, "2 months"),
            (359 * 86_400_000, "1 year"),
            (800 * 86_400_000, "2 years"),
        ];
        for (ms, text) in cases {
            assert_eq!(distance_strict(ms), text, "{ms}");
        }
    }

    #[test]
    fn port_as_url_reads_it() {
        assert_eq!(port("http://127.0.0.1:5123"), 5123);
        assert_eq!(port("http://127.0.0.1"), 0);
        assert_eq!(port("http://127.0.0.1:80/x"), 0);
    }
}
