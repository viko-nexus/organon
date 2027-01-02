//! `organon start` (commands/start/command.ts).

use std::io::Write;
use std::time::Duration;

use organon_host_client::{CliError, manifest};
use serde_json::json;

use crate::clack::Clack;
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

/// `<dir>/start.lock`, taken without waiting: `None` while another start holds it. The host does
/// not inherit it, as Rust opens files close-on-exec.
fn start_lock(dir: &std::path::Path) -> std::io::Result<Option<std::fs::File>> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join("start.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(error)) => Err(error),
    }
}

pub async fn run(
    invocation: &Invocation<'_>,
    env: &Env,
    out: &mut dyn Write,
) -> Result<Outcome, Failure> {
    let daemon = invocation.boolean("daemon").unwrap_or(false);
    // A host this spawns outlives the hour a borrowed host token lasts.
    let ctx = crate::context::resolve(env, invocation.string("api-key"), false).await?;
    let orgs = crate::org::memberships(&ctx).await?;
    let option = invocation
        .string("org")
        .or_else(|| env.get("ORGANON_ORGANIZATION_ID"));
    let org = crate::org::resolve(&orgs, option, None)?;

    let dir = manifest::dir(&ctx.app_home, &org.id);
    // Held over the check and the spawn, so two starts at once cannot spawn two hosts.
    let lock = start_lock(&dir)
        .map_err(|e| CliError::new(format!("Could not lock {}: {e}", dir.display()), None))?
        .ok_or_else(|| {
            CliError::new(
                format!(
                    "Another organon start is already starting the host for {}",
                    org.name
                ),
                None,
            )
        })?;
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
        Some(port) if port.fract() == 0.0 && (1.0..=65_535.0).contains(&port) => Some(port as u16),
        // Node's listen refuses most of these too, with its own wording; 0 would let the host
        // pick a port the manifest never learns, so it is refused here.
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
            port,
            daemon,
        },
    )
    .await;
    drop(lock);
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
