//! `organon stop` (commands/stop/command.ts).

use organon_host_client::{CliError, manifest};
use serde_json::json;

use crate::host;
use crate::org::Org;
use crate::output::Outcome;
use crate::parse::Invocation;
use crate::spec::{Cmd, Opt};
use crate::{Env, Failure};

pub fn spec() -> Cmd {
    Cmd::command("stop", "Stop the host service daemon")
        .opt(Opt::boolean("terminals").desc(
            "Also stop the terminal daemon, ending every terminal and agent",
        ))
        .opt(Opt::string("org").desc(
            "Organization the host runs under (id, slug, or name); defaults to active. An id needs no network, so it works with a revoked key",
        ))
}

/// `ORGANIZATION_ID`: a UUID, which needs no lookup.
fn is_organization_id(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, len)| g.len() == len && g.chars().all(|c| c.is_ascii_hexdigit()))
}

pub async fn run(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let ctx = crate::context::resolve(env, invocation.string("api-key"), true).await?;
    let org = match invocation.string("org").filter(|o| !o.is_empty()) {
        Some(id) if is_organization_id(id) => Some(Org {
            id: id.to_owned(),
            name: id.to_owned(),
            slug: String::new(),
        }),
        Some(option) => Some(crate::org::from_context(&ctx, Some(option)).await?),
        None => crate::org::active(&ctx).await?,
    };
    let Some(org) = org else {
        return Err(CliError::new(
            "No active organization",
            Some("Run: organon organization switch <id-or-slug>"),
        )
        .into());
    };

    let dir = manifest::dir(&ctx.app_home, &org.id);
    let mut held = manifest::read(&dir);
    // A pid that is dead or runs something else is never signalled: pids are recycled.
    let mut stale = None;
    if let Some(found) = held.take() {
        if host::is_manifest_live(&found).await {
            held = Some(found);
        } else {
            manifest::remove_if_owned_by(&dir, found.pid);
            stale = Some(found.pid);
        }
    }
    if let Some(held) = &held {
        host::terminate(held.pid, None).await.map_err(|e| {
            CliError::new(
                format!("Failed to stop host service (pid {}): {e}", held.pid),
                None,
            )
        })?;
        manifest::remove_if_owned_by(&dir, held.pid);
    }
    let mut daemon_pids = Vec::new();
    if invocation.boolean("terminals").unwrap_or(false) {
        daemon_pids = host::stop_terminal_daemon(env, &org.id)
            .await
            .map_err(|e| CliError::new(format!("Failed to stop the terminal daemon: {e}"), None))?;
    }
    if let (None, Some(pid), true) = (&held, stale, daemon_pids.is_empty()) {
        return Ok(Outcome::Data {
            data: Some(json!({ "running": false, "stale": true, "pid": pid })),
            message: Some(format!(
                "Removed a stale manifest for {} (pid {pid} is not a running host)",
                org.name
            )),
        });
    }
    if held.is_none() && daemon_pids.is_empty() {
        return Ok(Outcome::Data {
            data: Some(json!({ "running": false })),
            message: Some(format!("No host service running for {}", org.name)),
        });
    }
    let stopped: Vec<&str> = [
        held.is_some().then_some("host service"),
        (!daemon_pids.is_empty()).then_some("terminal daemon"),
    ]
    .into_iter()
    .flatten()
    .collect();
    Ok(Outcome::Data {
        data: Some(json!({
            "pid": held.as_ref().map(|h| h.pid),
            "terminalDaemonPids": daemon_pids,
            "organizationId": org.id,
        })),
        message: Some(format!(
            "Stopped {} for {}",
            stopped.join(" and "),
            org.name
        )),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn organization_ids_are_uuids() {
        assert!(super::is_organization_id(
            "0f8fad5b-d9cb-469f-a165-70867728950E"
        ));
        assert!(!super::is_organization_id("acme"));
        assert!(!super::is_organization_id(
            "0f8fad5b-d9cb-469f-a165-70867728950"
        ));
    }
}
