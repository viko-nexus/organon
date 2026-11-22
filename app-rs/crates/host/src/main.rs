use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use organon_next_host::{db, git, host};
use serde_json::json;

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// Compares the refs this host reads with what Organon stored in the database.
async fn check_refs(workspaces: &[db::Workspace]) -> Result<()> {
    let (mut same, mut different) = (0, 0);
    for workspace in workspaces.iter().filter(|w| !w.is_session()) {
        let read = git::read_workspace_refs(&workspace.worktree_path).await;
        let matches = read.as_ref().is_ok_and(|r| *r == workspace.stored_refs);
        if matches {
            same += 1;
        } else {
            different += 1;
        }
        println!(
            "{}",
            json!({
                "id": workspace.id,
                "match": matches,
                "stored": workspace.stored_refs,
                "read": read.map_err(|e| format!("{e:#}")),
            })
        );
    }
    println!("{}", json!({ "same": same, "different": different }));
    Ok(())
}

fn main() -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    runtime.block_on(run())
}

async fn run() -> Result<()> {
    let db_path = PathBuf::from(env("HOST_DB_PATH").context("HOST_DB_PATH is required")?);
    let workspaces = db::live_workspaces(&db::open_read_only(&db_path)?)?;

    if std::env::args().any(|arg| arg == "--check-refs") {
        return check_refs(&workspaces).await;
    }

    let secret = env("HOST_SERVICE_SECRET").context("HOST_SERVICE_SECRET is required")?;
    let port: u16 = env("ORGANON_NEXT_HOST_PORT").map_or(Ok(0), |p| p.parse())?;
    let sweep_secs: u64 = env("ORGANON_NEXT_SWEEP_SECS").map_or(Ok(300), |s| s.parse())?;

    let host = host::Host::new(workspaces, secret);
    let _watcher = host::start_watching(host.clone())?;
    host::start_sweep(host.clone(), Duration::from_secs(sweep_secs));

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    println!("[host] listening on {}", listener.local_addr()?);
    axum::serve(listener, host::router(host))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
