use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use organon_next_host::{NativeAgent, acp_stdio, db, front_door, git, migrate, procedures, record};
use serde_json::json;

const USAGE: &str = "usage: organon-next-host [serve | check-refs | record --calls F --out F [--effects F] | replay --cases F [--normalize F] [--effects F]]";

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn flag(args: &[String], name: &str) -> Option<PathBuf> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
}

fn main() -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    runtime.block_on(run(std::env::args().skip(1).collect()))
}

async fn run(args: Vec<String>) -> Result<()> {
    match args.first().map(String::as_str) {
        None | Some("serve") => serve().await,
        Some("check-refs" | "--check-refs") => check_refs().await,
        Some("record") => {
            let upstream =
                env("ORGANON_NEXT_UPSTREAM").context("ORGANON_NEXT_UPSTREAM is required")?;
            let secret = env("HOST_SERVICE_SECRET").context("HOST_SERVICE_SECRET is required")?;
            let calls = flag(&args, "--calls").context(USAGE)?;
            let out = flag(&args, "--out").context(USAGE)?;
            let effects = flag(&args, "--effects");
            record::record(&upstream, &secret, &calls, &out, effects.as_deref()).await
        }
        Some("replay") => {
            let target = env("ORGANON_NEXT_TARGET").context("ORGANON_NEXT_TARGET is required")?;
            let secret = env("HOST_SERVICE_SECRET").context("HOST_SERVICE_SECRET is required")?;
            let cases = flag(&args, "--cases").context(USAGE)?;
            record::replay(
                &target,
                &secret,
                &cases,
                flag(&args, "--normalize").as_deref(),
                flag(&args, "--effects").as_deref(),
            )
            .await
            .map(|_| ())
        }
        Some(other) => bail!("unknown command {other:?}\n{USAGE}"),
    }
}

const NATIVE_CHAT_SWITCH: &str = "rust-chat-on";
/// Its name for Claude on a gateway: 9Router, or a custom provider.
const GATEWAYS: &str = "9router";

/// The agents whose new chats run in this host instead of host-service, and those it only opens
/// its own earlier chats for. None of the first unless the owner created
/// `<app home>/rust-chat-on`, read at start. An empty file means Antigravity; otherwise it names
/// the agents: `agy`, `opencode`, `claude`, `codex`, and `9router` beside `claude` for its chats on
/// a gateway. The desktop says where its Node and the translators for Claude and Codex are.
fn native_agents(ctx: &procedures::Ctx) -> (Vec<NativeAgent>, Vec<NativeAgent>) {
    let named = ctx
        .app_home()
        .map(|home| Path::new(&home).join(NATIVE_CHAT_SWITCH))
        .filter(|file| file.is_file())
        .map(|file| match std::fs::read_to_string(&file) {
            Ok(named) if named.trim().is_empty() => "agy".to_owned(),
            Ok(named) => named,
            Err(error) => {
                eprintln!("[front-door] could not read {NATIVE_CHAT_SWITCH}: {error}");
                String::new()
            }
        })
        .unwrap_or_default();
    let named: Vec<&str> = named
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|preset| !preset.is_empty())
        .collect();
    // Claude on a gateway is Claude's own translator, so it takes both names.
    let gateways = named.contains(&GATEWAYS) && named.contains(&"claude");
    let node = env("ORGANON_NEXT_NODE").map(PathBuf::from);
    let modules = env("ORGANON_NEXT_NODE_MODULES").map(PathBuf::from);
    let translators = node.as_deref().zip(modules.as_deref());
    let new_chats = named
        .iter()
        .filter(|preset| **preset != GATEWAYS)
        .filter_map(|preset| {
            let mut agent = NativeAgent::for_preset(preset, translators);
            if let Some(agent) = agent.as_mut().filter(|_| *preset == "claude") {
                agent.gateways = gateways;
            }
            if agent.is_none() {
                eprintln!("[front-door] {NATIVE_CHAT_SWITCH}: cannot run {preset:?} here");
            }
            agent
        })
        .collect();
    let resume_only = ["agy", "opencode", "claude", "codex"]
        .into_iter()
        .filter(|preset| !named.contains(preset))
        .filter_map(|preset| NativeAgent::for_preset(preset, translators))
        .collect();
    (new_chats, resume_only)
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

/// The front door. The original host-service runs at `ORGANON_NEXT_UPSTREAM` with the same secret.
async fn serve() -> Result<()> {
    allow_many_watches();
    let host_only = env("ORGANON_NEXT_HOST_ONLY").as_deref() == Some("1");
    let upstream = front_door::upstream_for(host_only, env("ORGANON_NEXT_UPSTREAM"))?;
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
    // The original reads its login shell once at start; with 6-5b's calls this host does too.
    if ctx.next_host_rest {
        tokio::spawn(organon_next_host::git_env::tool_environment_once());
    }
    // Before the chats start: they settle and purge `chat.db`, which host-service makes only on
    // its first chat, so a fresh data folder would have none yet (7-8c-5 N3).
    migrate_chat_db().await;
    let (new_chats, resume_only) = native_agents(&ctx);
    let door = front_door::FrontDoor::new(upstream, secret, ctx, origins);
    door.track_original_version();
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
    if !new_chats.is_empty() {
        let harnesses: Vec<&str> = new_chats
            .iter()
            .flat_map(|agent| {
                std::iter::once(agent.harness.as_str()).chain(agent.gateways.then_some(GATEWAYS))
            })
            .collect();
        println!(
            "[front-door] new chats run in this host for {} ({NATIVE_CHAT_SWITCH})",
            harnesses.join(", ")
        );
    }
    let app = front_door::router_with_chats(door.clone(), new_chats, resume_only, None);
    let app = if host_only {
        front_door::host_only_cors(app, door.clone())
    } else {
        app
    };
    let (stop, stopping) = tokio::sync::oneshot::channel();
    let chats = tokio::spawn(async move {
        stopped().await;
        let _ = stop.send(());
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

/// `chat.db` is created and migrated here (7-8c-4, in normal mode too since 7-8c-5). A failure is
/// logged: the chats then fail as before, and the rest of the host serves. Host-service's own
/// `createChatDb` runs the same migrations; this run takes the write lock before it reads what is
/// applied, so the two never apply one twice.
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

/// The host database's migrations (phase 13). A failure is logged and the front door keeps
/// serving: host-service runs the same migrations at the same start and stops on its own
/// failure, so this adds no new way for the host not to start.
/// The role agents of earlier versions become agents after it.
async fn migrate_host_db(ctx: procedures::Ctx) {
    let claude = ctx.claude_config_dir();
    let (Some(db), Some(folder)) = (env("HOST_DB_PATH"), env("HOST_MIGRATIONS_FOLDER")) else {
        eprintln!("[front-door] HOST_DB_PATH or HOST_MIGRATIONS_FOLDER is unset; not migrating");
        migration_failed(&ctx);
        return;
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
        anyhow::Ok(count)
    })
    .await;
    if matches!(run, Ok(Ok(_))) {
        // With `ORGANON_NEXT_SELF_START`, the parts that read the database start now.
        ctx.set_migrated();
    } else {
        migration_failed(&ctx);
    }
    match run {
        Ok(Ok(0)) => {}
        Ok(Ok(count)) => println!("[front-door] applied {count} host database migration(s)"),
        Ok(Err(error)) => eprintln!("[front-door] host database migration failed: {error:#}"),
        Err(error) => eprintln!("[front-door] host database migration stopped: {error}"),
    }
}

/// The parts that read the database wait for the original again, as with the flag off.
fn migration_failed(ctx: &procedures::Ctx) {
    ctx.set_migration_failed();
    if ctx.next_self_start {
        eprintln!(
            "[front-door] ORGANON_NEXT_SELF_START is on but this host did not migrate the database: waiting for the original's migrations instead"
        );
    }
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
