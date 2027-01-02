use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use organon_next_host::pty_daemon::server as pty_daemon;
use organon_next_host::{
    NativeAgent, acp_stdio, automations_import, db, front_door, git, migrate, procedures,
};
use serde_json::json;

const USAGE: &str = "usage: organon-next-host [serve | check-refs | pty-daemon --socket=PATH \
[--buffer-bytes=N] [--outbound-buffer-cap=N] [--outbound-pause-threshold=N] \
[--paused-conn-timeout-ms=N] | stop-daemons --home=PATH [--wait-pid=N]... \
| prune-resume-copies --db=PATH [--dry-run] [--vacuum-into=PATH | --vacuum]]";

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The shell helper execs at once, so it starts no runtime.
    if let Some((command, rest)) = args.split_first()
        && command == pty_daemon::EXEC_COMMAND
    {
        return pty_daemon::exec_child(rest);
    }
    // One thread, so no socket is accepted while a shell forks: macOS sets close-on-exec on an
    // accepted socket only after the accept, and the shell would keep it.
    if let Some((command, rest)) = args.split_first()
        && command == "pty-daemon"
    {
        allow_many_watches();
        let options = pty_daemon::parse_args(rest)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        return runtime.block_on(pty_daemon::run(options));
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    runtime.block_on(run(args))
}

async fn run(args: Vec<String>) -> Result<()> {
    match args.first().map(String::as_str) {
        None | Some("serve") => serve().await,
        Some("check-refs" | "--check-refs") => check_refs().await,
        Some("stop-daemons") => stop_daemons(&args[1..]).await,
        Some("prune-resume-copies") => prune_resume_copies(&args[1..]),
        Some(other) => bail!("unknown command {other:?}\n{USAGE}"),
    }
}

/// The agents whose chats run in this host: all of them (D-128). The desktop says where its Node
/// and the translators for Claude and Codex are; without them those two cannot run.
fn native_agents() -> Vec<NativeAgent> {
    let node = env("ORGANON_NEXT_NODE").map(PathBuf::from);
    let modules = env("ORGANON_NEXT_NODE_MODULES").map(PathBuf::from);
    let translators = node.as_deref().zip(modules.as_deref());
    ["claude", "opencode", "codex", "agy"]
        .into_iter()
        .filter_map(|preset| {
            let agent = NativeAgent::for_preset(preset, translators);
            if agent.is_none() {
                eprintln!("[front-door] cannot run {preset:?} chats here");
            }
            agent
        })
        .collect()
}

/// An app starts with 256 open files on macOS, and watching takes a tenth of the limit at most:
/// 12 linked worktrees (two folders each). This is the most macOS gives without asking its kernel.
fn allow_many_watches() {
    use rustix::process::{Resource, getrlimit, setrlimit};
    const WANTED: u64 = 10_240;
    let mut limit = getrlimit(Resource::Nofile);
    if limit.current.is_some_and(|current| current < WANTED) {
        limit.current = Some(limit.maximum.map_or(WANTED, |most| most.min(WANTED)));
        if let Err(error) = setrlimit(Resource::Nofile, limit) {
            eprintln!("[front-door] could not raise the open file limit: {error}");
        }
    }
}

/// The host: it answers every route and procedure host-service had (phase 13 R4).
async fn serve() -> Result<()> {
    allow_many_watches();
    let secret = env("HOST_SERVICE_SECRET").context("HOST_SERVICE_SECRET is required")?;
    let port: u16 = env("ORGANON_NEXT_HOST_PORT").map_or(Ok(0), |p| p.parse())?;
    let origins = env("DESKTOP_VITE_PORT")
        .map(|p| {
            vec![
                format!("http://localhost:{p}"),
                format!("http://127.0.0.1:{p}"),
            ]
        })
        .unwrap_or_default();
    let mut ctx = procedures::Ctx::from_env(env);
    // Node reads these as bytes; Rust's `env` skips one that is not UTF-8 and would pick
    // another folder for the path locks than the original.
    if ["TMPDIR", "TMP", "TEMP"]
        .iter()
        .any(|k| matches!(std::env::var(k), Err(std::env::VarError::NotUnicode(_))))
    {
        ctx.tmpdir = None;
    }
    ctx.paths_not_unicode = ["HOST_MANIFEST_DIR", "ORGANON_HOME_DIR", "HOME"]
        .iter()
        .any(|k| matches!(std::env::var(k), Err(std::env::VarError::NotUnicode(_))));
    // In the background: the desktop waits only 10 s for the front door to answer.
    tokio::spawn(migrate_host_db(ctx.clone()));
    // The login shell is read once at start, as host-service read it.
    tokio::spawn(organon_next_host::git_env::tool_environment_once());
    // Before the chats start: they settle and purge `chat.db`, which host-service makes only on
    // its first chat, so a fresh data folder would have none yet (7-8c-5 N3).
    migrate_chat_db().await;
    let new_chats = native_agents();
    let door = front_door::FrontDoor::new(secret, ctx, origins);
    door.start_pull_requests();
    door.start_project_purge();
    door.start_attachment_sweep();
    door.start_boot_backfill();
    door.start_workspace_reconcile();
    door.start_account_provisioning();
    if let Some(config) = door.terminal_config() {
        door.start_terminals(config);
    }
    watch_parent(env("HOST_PARENT_PID").as_deref(), door.clone());
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    println!("[front-door] listening on {}", listener.local_addr()?);
    door.start_host_manifest(listener.local_addr()?.port());
    door.start_automations(listener.local_addr()?.port());
    if !new_chats.is_empty() {
        let harnesses: Vec<&str> = new_chats
            .iter()
            .map(|agent| agent.harness.as_str())
            .collect();
        println!(
            "[front-door] chats run in this host for {}",
            harnesses.join(", ")
        );
    }
    let app = front_door::router_with_native_agents(door.clone(), new_chats, None);
    let (stop, stopping) = tokio::sync::oneshot::channel();
    let chats = tokio::spawn(async move {
        stopped().await;
        let _ = stop.send(());
        door.stop_command_sessions().await;
        door.stop_chats().await;
        acp_stdio::kill_agents();
    });
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = stopping.await;
        })
        .await?;
    chats.await?;
    // Dropping the runtime would wait for any blocking file work still running, with no limit;
    // nothing is left to finish once the server has stopped.
    std::process::exit(0)
}

/// Quit Completely: every pty daemon and its terminals (phase 33-6). Prints what it stopped as
/// JSON; a daemon that survived SIGKILL fails the command.
async fn stop_daemons(args: &[String]) -> Result<()> {
    use organon_next_host::pty_daemon::stop;
    let (home, pids) = stop::parse_args(args).map_err(|e| anyhow::anyhow!("{e}\n{USAGE}"))?;
    let result = stop::stop_all(&home, &pids, stop::Timeouts::default()).await;
    println!(
        "{}",
        json!({ "stopped": result.stopped, "failed": result.failed })
    );
    if !result.failed.is_empty() {
        bail!("{}", result.failed.join("; "));
    }
    Ok(())
}

/// One-time cleanup of the journal copies old resumes left in `chat.db`, with the app quit.
fn prune_resume_copies(args: &[String]) -> Result<()> {
    use organon_next_host::chat_prune;
    let options = chat_prune::parse_args(args).map_err(|e| anyhow::anyhow!("{e}\n{USAGE}"))?;
    println!("{}", chat_prune::run(&options)?);
    Ok(())
}

/// `chat.db` is created and migrated here (7-8c-4). A failure is logged: the chats then fail, and
/// the rest of the host serves.
async fn migrate_chat_db() {
    let (Some(db), Some(folder)) = (env("HOST_DB_PATH"), env("ORGANON_CHAT_V3_MIGRATIONS")) else {
        eprintln!("[front-door] HOST_DB_PATH or ORGANON_CHAT_V3_MIGRATIONS is unset; no chat.db");
        return;
    };
    let run = tokio::task::spawn_blocking(move || {
        migrate::migrate_chat_db(Path::new(&db), Path::new(&folder))
    })
    .await;
    match run {
        Ok(Ok(0)) => {}
        Ok(Ok(count)) => println!("[front-door] applied {count} chat database migration(s)"),
        Ok(Err(error)) => eprintln!("[front-door] chat database migration failed: {error:#}"),
        Err(error) => eprintln!("[front-door] chat database migration stopped: {error}"),
    }
}

/// The host database's migrations (phase 13). A failure stops the host (R3).
/// The role agents of earlier versions become agents after it.
async fn migrate_host_db(ctx: procedures::Ctx) {
    let claude = ctx.claude_config_dir();
    let organization = ctx.organization_id.clone();
    let (Some(db), Some(folder)) = (env("HOST_DB_PATH"), env("HOST_MIGRATIONS_FOLDER")) else {
        eprintln!("[front-door] HOST_DB_PATH or HOST_MIGRATIONS_FOLDER is unset; not migrating");
        migration_failed(EXIT_MIGRATION_RETRY);
    };
    // Beside the database: each organization has its own.
    let backups = Path::new(&db).parent().map(|dir| dir.join("backups"));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
    let run = tokio::task::spawn_blocking(move || {
        let count = migrate::migrate(Path::new(&db), Path::new(&folder), backups.as_deref(), now)?;
        if let Some(claude) = claude.filter(|dir| Path::new(dir).is_absolute()) {
            match procedures::role_agents::adopt(Path::new(&db), Path::new(&claude)) {
                Ok(0) => {}
                Ok(moved) => println!("[front-door] made {moved} role(s) an agent"),
                Err(error) => eprintln!("[front-door] roles were not made agents: {error:#}"),
            }
        }
        // The host serves `automation.*` since 29-4, so the desktop's rows move here at start.
        if let (Some(home), Some(organization)) = (env("ORGANON_HOME_DIR"), organization.as_deref())
        {
            let local_db = Path::new(&home).join("local.db");
            match automations_import::import(Path::new(&db), &local_db, organization, now) {
                Ok(None) => {}
                Ok(Some(moved)) => println!(
                    "[front-door] moved automations from local.db: {:?}, {} orphan row(s) left",
                    moved.counts, moved.orphans
                ),
                // Both databases are left as they were; the next start tries again.
                Err(error) => {
                    eprintln!("[front-door] automations not moved: {error:#}");
                    let kept = automations_import::record_failure(
                        Path::new(&db),
                        now,
                        &format!("{error:#}"),
                    );
                    if let Err(error) = kept {
                        eprintln!("[front-door] could not record the failed move: {error:#}");
                    }
                }
            }
        }
        anyhow::Ok(count)
    })
    .await;
    match &run {
        Ok(Ok(0)) => {}
        Ok(Ok(count)) => println!("[front-door] applied {count} host database migration(s)"),
        Ok(Err(error)) => eprintln!("[front-door] host database migration failed: {error:#}"),
        Err(error) => eprintln!("[front-door] host database migration stopped: {error}"),
    }
    match run {
        // The parts that read the database start now.
        Ok(Ok(_)) => ctx.set_migrated(),
        Ok(Err(error)) if migrate::refused(&error) => migration_failed(EXIT_MIGRATION_FAILED),
        _ => migration_failed(EXIT_MIGRATION_RETRY),
    }
}

/// The exit code of a host whose database refused a migration (R3). The desktop's
/// `HOST_MIGRATION_FAILED_EXIT_CODE` shows it to the user and does not start it again.
const EXIT_MIGRATION_FAILED: i32 = 78;

/// The exit code (EX_TEMPFAIL) of a host that could not migrate for a reason that may pass: a
/// busy database, a full disk, a failed backup. The desktop's `HOST_MIGRATION_RETRY_EXIT_CODE`
/// starts it again.
const EXIT_MIGRATION_RETRY: i32 = 75;

/// Nothing else migrates the database, so this host stops (R3).
fn migration_failed(code: i32) -> ! {
    eprintln!("[front-door] this host could not migrate its database: stopping");
    std::process::exit(code);
}

/// Ctrl-C, or the SIGTERM the desktop sends when it stops its host.
async fn stopped() {
    use tokio::signal::unix::{SignalKind, signal};
    let term = async {
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                term.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        () = term => {}
    }
}

/// `HOST_PARENT_PID`: the desktop that started this front door. Once it is gone and the front
/// door has a new parent (launchd), it exits, as host-service's watchdog does.
fn watch_parent(parent: Option<&str>, door: std::sync::Arc<front_door::FrontDoor>) {
    let Some(parent) = parent
        .and_then(|p| p.parse::<u32>().ok())
        .filter(|p| *p > 1)
    else {
        return;
    };
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            if std::os::unix::process::parent_id() != parent {
                println!("[front-door] the desktop ({parent}) is gone: exiting");
                door.stop_command_sessions().await;
                door.stop_chats().await;
                acp_stdio::kill_agents();
                std::process::exit(0);
            }
        }
    });
}

fn workspaces() -> Result<Vec<db::Workspace>> {
    let db_path = PathBuf::from(env("HOST_DB_PATH").context("HOST_DB_PATH is required")?);
    db::live_workspaces(&db::open_read_only(&db_path)?)
}

/// Compares the refs this host reads with what Organon stored in the database.
async fn check_refs() -> Result<()> {
    let (mut same, mut different) = (0, 0);
    for workspace in workspaces()?.iter().filter(|w| !w.is_session()) {
        let read = git::read_workspace_refs(&workspace.worktree_path).await;
        let matches = read.as_ref().is_ok_and(|r| *r == workspace.stored_refs);
        if matches {
            same += 1
        } else {
            different += 1
        }
        println!(
            "{}",
            json!({ "id": workspace.id, "match": matches, "stored": workspace.stored_refs, "read": read.map_err(|e| format!("{e:#}")) })
        );
    }
    println!("{}", json!({ "same": same, "different": different }));
    Ok(())
}
