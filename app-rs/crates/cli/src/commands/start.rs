//! `organon start` (commands/start/command.ts).

use std::io::Write;
use std::time::Duration;

use organon_host_client::{CliError, manifest};
use serde_json::json;

use crate::clack::Clack;
use crate::context::{AuthSource, config_path};
use crate::host::{self, SpawnOptions};
use crate::output::Outcome;
use crate::parse::Invocation;
use crate::spec::{Cmd, Opt};
use crate::{Env, Failure};

/// `CHECK_INTERVAL_MS` of the liveness watch.
const CHECK_INTERVAL: Duration = Duration::from_secs(10);

pub fn spec() -> Cmd {
    Cmd::command("start", "Start the host service")
        .opt(Opt::boolean("daemon").desc("Run in background"))
        .opt(
            Opt::boolean("auto-update")
                .desc("Automatically update and restart this host hourly (requires --daemon)"),
        )
        .opt(Opt::number("port").desc("Port to listen on"))
        .opt(Opt::string("org").desc("Organization to register under (id, slug, or name)"))
}

/// SIGINT or SIGTERM, which the TS runner turns into its abort signal.
async fn interrupted() {
    use tokio::signal::unix::{SignalKind, signal};
    match (
        signal(SignalKind::interrupt()),
        signal(SignalKind::terminate()),
    ) {
        (Ok(mut int), Ok(mut term)) => {
            tokio::select! {
                _ = int.recv() => {}
                _ = term.recv() => {}
            }
        }
        _ => std::future::pending().await,
    }
}

pub async fn run(
    invocation: &Invocation<'_>,
    env: &Env,
    out: &mut dyn Write,
) -> Result<Outcome, Failure> {
    let daemon = invocation.boolean("daemon").unwrap_or(false);
    let auto_update = invocation.boolean("auto-update").unwrap_or(false);
    if auto_update && !daemon {
        return Err(CliError::new(
            "--auto-update requires --daemon because updates replace the host process.",
            Some("Run organon start --daemon --auto-update."),
        )
        .into());
    }
    // A host this spawns outlives the hour a borrowed host token lasts.
    let ctx = crate::context::resolve(env, invocation.string("api-key"), false).await?;
    let orgs = crate::org::memberships(&ctx).await?;
    let option = invocation
        .string("org")
        .or_else(|| env.get("ORGANON_ORGANIZATION_ID"));
    let org = crate::org::resolve(&orgs, option, None)?;

    let dir = manifest::dir(&ctx.app_home, &org.id);
    if let Some(existing) = manifest::read(&dir) {
        if host::is_manifest_live(&existing).await {
            return Ok(Outcome::Data {
                data: Some(json!({ "pid": existing.pid, "endpoint": existing.endpoint })),
                message: Some(format!(
                    "Host service already running for {} (pid {})",
                    org.name, existing.pid
                )),
            });
        }
        manifest::remove_if_owned_by(&dir, existing.pid);
    }

    let port = match invocation.number("port") {
        None => None,
        Some(port) if port.fract() == 0.0 && (0.0..=65_535.0).contains(&port) => Some(port as u16),
        // Node's listen refuses it too, with its own wording.
        Some(port) => {
            return Err(CliError::new(format!("Invalid port: {port}"), None).into());
        }
    };
    let mut clack = Clack::new(out, env);
    clack.intro(&format!("organon start ({})", org.name));
    clack.spinner_start();
    let spawned = host::spawn(
        env,
        SpawnOptions {
            organization_id: &org.id,
            session_token: &ctx.bearer,
            auth_config_path: (ctx.auth_source == AuthSource::Oauth)
                .then(|| config_path(&ctx.app_home)),
            port,
            daemon,
            auto_update,
        },
    )
    .await;
    let mut running = match spawned {
        Ok(running) => running,
        Err(message) => {
            clack.spinner_stop("Failed to start host service");
            return Err(CliError::new(message, None).into());
        }
    };
    clack.spinner_stop(&format!(
        "Host service running on port {} (pid {})",
        running.port, running.pid
    ));
    let data = json!({ "pid": running.pid, "port": running.port, "organizationId": org.id });
    if daemon {
        clack.outro("Running in background.");
        return Ok(Outcome::Data {
            data: Some(data),
            message: Some(format!("Host service started for {}", org.name)),
        });
    }
    clack.outro("Press Ctrl+C to stop.");

    let endpoint = format!("http://127.0.0.1:{}", running.port);
    let failure = tokio::select! {
        exit = running.child.wait() => Some(format!(
            "exited unexpectedly ({})",
            exit.map(host::describe_exit).unwrap_or_else(|_| "exit code unknown".into())
        )),
        () = host::wait_until_unresponsive(&endpoint, &running.secret, CHECK_INTERVAL) => {
            Some("stopped answering health checks".to_owned())
        }
        () = interrupted() => None,
    };
    if let Some(failure) = failure {
        // A wedged event loop never runs a SIGTERM handler.
        if manifest::is_process_alive(running.pid) {
            let _ = running.child.start_kill();
        }
        manifest::remove_if_owned_by(&dir, running.pid);
        return Err(CliError::new(
            format!("Host service {failure}"),
            Some("Run it under a supervisor that restarts on failure, e.g. systemd with Restart=on-failure and KillMode=process."),
        )
        .into());
    }
    let pid = running.pid;
    host::terminate(pid, Some(&mut running.child))
        .await
        .map_err(|e| CliError::new(e, None))?;
    manifest::remove_if_owned_by(&dir, pid);
    Ok(Outcome::Data {
        data: Some(data),
        message: Some("Host service stopped".into()),
    })
}
