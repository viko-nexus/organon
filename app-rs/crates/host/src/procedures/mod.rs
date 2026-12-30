//! host-service procedures answered in Rust. Everything else goes to the original.
//!
//! A procedure can also hand one call back to the original (`Answer::Original`): for input
//! it does not validate itself, or a case it does not cover, so the original's own answer,
//! errors included, is what the client gets.

mod account_pools;
pub(crate) mod agent_configs;
pub(crate) mod agent_profiles;
pub(crate) mod agent_skills;
mod agents;
pub(crate) mod attachments;
mod boot_backfill;
pub(crate) mod browser;
mod config;
mod contributors;
mod external_worktrees;
mod filesystem;
pub(crate) use filesystem::{is_search_ignored_dir, workspace_root};
mod fs_write;
mod git;
mod git_branch;
mod git_remote;
pub(crate) mod git_status;
pub(crate) mod git_write;
mod github;
mod github_repositories;
mod host_info;
mod input;
mod installed_agents;
mod issue_search;
mod issues;
mod link_preview;
mod mcp_servers;
pub(crate) mod panes;
mod pr_search;
mod project;
mod project_clone;
mod project_create;
mod project_settings;
mod prompt_suggestions;
pub(crate) mod provider_keys;
pub(crate) mod providers;
pub(crate) mod pull_request_rows;
mod pull_requests;
pub mod role_agents;
mod search;
pub(crate) mod sessions;
pub(crate) mod settings;
mod skill_learning;
mod skill_library;
pub(crate) mod snapshots;
mod tag_folders;
pub(crate) mod terminals;
mod usage;
pub(crate) use usage::{Env as UsageEnv, capture_session_account};
mod workspace;
mod workspace_cleanup;
mod workspace_create;
mod workspace_creation;
pub(crate) mod workspace_naming;
mod workspace_restore;
mod workspace_update;

pub(crate) use attachments::sweep_daily as sweep_attachment_store;
pub(crate) use boot_backfill::run as boot_backfill;
pub(crate) use pull_request_rows::iso_millis;
pub(crate) use usage::provision_selected_accounts;
pub(crate) use usage::quota_accounts;
pub(crate) use workspace_cleanup::project_deletion::sweep as purge_deleted_projects;
pub(crate) use workspace_cleanup::reconcile::run as reconcile_archived_workspaces;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, OnceLock, RwLock};

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::trpc::{Call, Output};

/// host-service's `HOST_SERVICE_VERSION`: the version in its package.json, built from the same
/// revision as this host.
static HOST_SERVICE_VERSION: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    serde_json::from_str::<Value>(include_str!(
        "../../../../../app/packages/host-service/package.json"
    ))
    .ok()
    .and_then(|package| package["version"].as_str().map(str::to_owned))
    .unwrap_or_default()
});

/// What the procedures read about this host.
#[derive(Debug, Clone)]
pub struct Ctx {
    /// The original host-service's version, read from it; `None` until known.
    original_version: Arc<RwLock<Option<String>>>,
    /// `ORGANON_NEXT_SELF_START=1` (7-8a): this host's parts wait for its own migrations, not
    /// for the original to answer, and `health.check` gives this build's version. A plain
    /// `health.check` is then answered here even when the original hangs. If this host's
    /// migrations fail, all of it goes back to the original's version, as with the flag off.
    pub next_self_start: bool,
    /// This host's own migrations of the host database succeeded.
    migrated: Arc<std::sync::atomic::AtomicBool>,
    /// This host's own migrations of the host database failed or could not run.
    migration_failed: Arc<std::sync::atomic::AtomicBool>,
    pub install_source: String,
    /// A relay host registers with the cloud; the original keeps that state.
    pub registers_with_cloud: bool,
    pub organization_id: Option<String>,
    /// The host database, read-only here: the original still writes it.
    pub db_path: Option<PathBuf>,
    host_client_id: Option<String>,
    host_id: Arc<OnceLock<String>>,
    /// `HOME`, which `statPath` and `browseHost` read.
    pub home: Option<String>,
    /// `ORGANON_HOME_DIR`, trimmed; `resolveAppHomeDir()` falls back to `$HOME/.organon`.
    organon_home_dir: Option<String>,
    /// `CLAUDE_CONFIG_DIR`, trimmed; `claudeConfigDir()` falls back to `$HOME/.claude`.
    claude_config_dir: Option<String>,
    /// `HOST_MANIFEST_DIR`, trimmed: the org's host folder, where attachments are kept.
    host_manifest_dir: Option<String>,
    /// `HOST_MANIFEST_DIR`, `ORGANON_HOME_DIR` or `HOME` is not UTF-8: Node reads it with the
    /// bad bytes replaced, so the attachment store cannot be found the same way.
    pub paths_not_unicode: bool,
    /// `os.tmpdir()`, where workspace-fs keeps the path locks both hosts share; `None` when it
    /// cannot be the original's (an environment value that is not UTF-8).
    pub tmpdir: Option<String>,
    /// The way to the original's event bus and git status cache; set by the front door.
    pub bridge: Option<crate::bridge::Bridge>,
    /// Where Octokit reaches GitHub's API: `ORGANON_GITHUB_API_URL` (test-only), else GitHub's.
    pub github_api_url: String,
    /// The desktop app's bridge, which edits its pane layout.
    pub desktop_bridge: Option<panes::DesktopBridge>,
    /// `ORGANON_NEXT_PANES=1`: this host answers `panes` (6-4e-1).
    pub next_panes: bool,
    /// `ORGANON_NEXT_PANES_CHAT=1`: with `next_panes`, a Rust chat's `panes.newTab` and a
    /// `panes.close` that ends a terminal no Node chat runs on are answered here too (7-2, D-108).
    pub next_panes_chat: bool,
    /// `ORGANON_NEXT_AGENTS_RUN=1`: this host answers `agents.run` for terminal agents (6-4e-2b).
    pub next_agents_run: bool,
    /// `ORGANON_NEXT_AGENT_RESUME=1`: this host answers `terminalAgents.resume`, `getOrCreate`
    /// and the account restarts (6-4e-2c).
    pub next_agent_resume: bool,
    /// `ORGANON_NEXT_WORKSPACE_CLEANUP=1`: this host answers `workspaceCleanup` (6-4e-3).
    pub next_workspace_cleanup: bool,
    /// `ORGANON_NEXT_WORKSPACE_CREATE=1`: this host answers `workspaces.create`,
    /// `workspaces.createLocal` and their `Enqueued` variants (6-4e-4).
    pub next_workspace_create: bool,
    /// `ORGANON_NEXT_LIVE_LAUNCH_OPTIONS=1`: a create's chat launch may take a model, effort or
    /// `fast` value its agent reported live (phase 23 step 1d-2).
    pub next_live_launch_options: bool,
    /// `ORGANON_NEXT_WORKSPACE_SESSION=1`: this host answers `workspaces.createSession`.
    pub next_workspace_session: bool,
    /// `ORGANON_NEXT_WORKSPACE_RESTORE=1`: this host answers `workspaces.restore` (6-4e-6).
    pub next_workspace_restore: bool,
    /// `ORGANON_NEXT_EVENTS=1`: `/events` broadcasts come from this host's queue (6-4e-5a).
    pub next_events: bool,
    /// `ORGANON_NEXT_HOST_ONLY=1` (7-8c): the desktop starts no original, from its
    /// `next-host-only` file. Nothing is posted to the original's bridge (7-8c-2).
    pub next_host_only: bool,
    /// `ORGANON_NEXT_FILE_EVENTS=1`: this host answers the `fs:` watches on `/events` (6-4f).
    pub next_file_events: bool,
    /// `ORGANON_NEXT_EVENTS_DIRECT=1`: with `next_events` and `next_file_events`, this host serves
    /// `/events` itself, without a socket to the original (phase 13 7-7a).
    pub next_events_direct: bool,
    /// `ORGANON_NEXT_PR_CREATED=1`: with `next_events`, the pull request runtime syncs a new
    /// workspace from the clients' queue itself, not when host-service tells it (phase 13 7-7c).
    pub next_pr_created: bool,
    /// `ORGANON_NEXT_USAGE=1`: this host answers `usage.logins` and `usage.sessionAccount` (6-3a),
    /// and `usage.history` and `usage.leaderboardPayload` (6-3d).
    pub next_usage: bool,
    /// `ORGANON_NEXT_HOST_REST=1`: this host answers the last calls that reached the original
    /// (6-5): `git.getStatus`'s refusals and `listMcpServers` on a slow login shell (6-5b),
    /// `sessions.installedAgents` (6-5c), `host.info`, `host.apiToken`, `system.updateStatus`
    /// and `system.update` (6-5d), and `promptSuggestions.next` (6-5e).
    pub next_host_rest: bool,
    /// `ORGANON_NEXT_HOST_REST_2=1`: what the 6-5f E2E still found on the original (6-5h):
    /// `searchBranches`' first page (`refresh`), `searchPullRequests` refusing a project it cannot
    /// resolve, and `settings.agentConfigs.list` seeding an empty table.
    pub next_host_rest_2: bool,
    /// `ORGANON_NEXT_CHAT_DIRECT=1`: this host answers `sessions.create` for an agent it runs, and
    /// refuses a resume of its own chat that has no agent session, without host-service (7-3).
    pub next_chat_direct: bool,
    /// `ORGANON_NEXT_AUTH_QUARANTINE=1`: an unusable `auth-token.enc` is moved aside here, as
    /// `loadToken` does, and the mint takes the boot `AUTH_TOKEN`, instead of the call going to
    /// the original (7, after 6-5g).
    pub next_auth_quarantine: bool,
    /// `ORGANON_NEXT_AUTH_UNDECIDED=1` (7-8b), with `next_auth_quarantine`: a token file only the
    /// original could judge counts as no stored token, as no original is left to ask.
    pub next_auth_undecided: bool,
    /// `ORGANON_NEXT_ATTACHMENT_SWEEP=1` (7-14): the attachment store's daily sweep runs here,
    /// not in the original.
    pub next_attachment_sweep: bool,
    /// `ORGANON_NEXT_HOST_MANIFEST=1` (7-8c-1): this host writes and claims the host manifest
    /// with its own pid and port, as the original's desktop entry does.
    pub next_host_manifest: bool,
    /// `ORGANON_NEXT_BOOT_BACKFILL=1` (7-8b): the project name backfill and the worktrees' Claude
    /// context backfill run here at start, not in the original.
    pub next_boot_backfill: bool,
    /// `ORGANON_NEXT_FIRST_AGENTS=1` (7-13): a create starts the first agents this host's
    /// `agents.run` answers itself, and sends only the rest to the original.
    pub next_first_agents: bool,
    /// `ORGANON_NEXT_DESTROY_LOCK=1` (7-12): the delete and restore guard is held here, and the
    /// original claims it at `/next/workspace-lock`.
    pub next_destroy_lock: bool,
    /// `ORGANON_NEXT_ACTIVITY=1` (7-11a): a lifecycle event of a terminal or chat this host runs
    /// stamps its workspace's `lastActivityAt` here, and the original's fan-out skips that part.
    pub next_activity: bool,
    /// `ORGANON_NEXT_CHAT_BINDINGS=1` (7-11b): a Rust chat's binding and ports are written into
    /// this host's terminal layer directly, and the original keeps only its own copy.
    pub next_chat_bindings: bool,
    /// `ORGANON_NEXT_SESSION_ACCOUNT=1` (7-11c): a terminal agent's `Attached` hook captures its
    /// session's account here, not through the original's `/front-door/session-account`.
    pub next_session_account: bool,
    /// `ORGANON_NEXT_PARALLEL_START=1`: Rust chats start side by side, each holding a slot of the
    /// chat cap while its agent starts (7-5).
    pub next_parallel_start: bool,
    /// `ORGANON_NEXT_CHAT_EVICT=1`: a Rust chat start at the cap stops the agent of the chat that
    /// rested longest, or is refused when none rests, instead of going to Node (7-4, D-119).
    pub next_chat_evict: bool,
    /// `ORGANON_NEXT_FORK_IMPORT_EVICT=1`: with `next_chat_evict`, a fork or an import at the cap
    /// stops a resting chat too, never the fork's own source, or is refused when none rests
    /// (7-4 follow-up, phase 20 7-r2).
    pub next_fork_import_evict: bool,
    /// `ORGANON_NEXT_NO_NODE_FALLBACK=1`: a chat this host serves is never handed to Node; a start
    /// that fails here is refused with its error (phase 20 7-r3, D-128).
    pub next_no_node_fallback: bool,
    /// `ORGANON_NEXT_NODE_CHATLESS=1` with `ORGANON_NEXT_NO_NODE_FALLBACK=1`, or host-only mode:
    /// Node runs no chats, so this host takes over, closes, streams, undoes and purges the chats
    /// Node left (phase 20 7-r4, D-128). Alone the flag counts for nothing, since a chat this host
    /// cannot start would still start in Node, unseen here.
    pub next_node_chatless: bool,
    /// `ORGANON_NEXT_NAMING=1`: with `next_events`, the workspace AI naming job runs here, and
    /// this host answers the bridge's naming messages itself (7-10a).
    pub next_naming: bool,
    /// `ORGANON_NEXT_BROWSER=1`: this host sends the `browser.*` procedures to the desktop's
    /// browser bridge itself (7-6a).
    pub next_browser: bool,
    /// `ORGANON_LEGACY_WORKTREE_BASE_DIR`: the v1 worktree location the desktop hands a first-run
    /// host, which seeds the `host_settings` row.
    pub(crate) legacy_worktree_base_dir: Option<String>,
    /// `ORGANON_API_URL`: the desktop's local API, which mints this host's JWT.
    pub(crate) api_url: Option<String>,
    /// `AUTH_TOKEN`, the boot session token the JWT is minted from. A standalone host with a
    /// config file (`ORGANON_AUTH_CONFIG_PATH`) reads it from there instead, which only the
    /// original does: `None` then. A desktop host without `ORGANON_HOME_DIR` is `None` too.
    pub(crate) auth_token: Option<host_info::Secret>,
    /// A desktop-started host's `auth-token.enc` in `ORGANON_HOME_DIR`, read before
    /// `AUTH_TOKEN` on every mint, as its `getSessionToken` reads `loadToken()`.
    pub(crate) auth_token_file: Option<PathBuf>,
    /// The JWT and organization caches, one per host run.
    pub(crate) host_rest: Arc<host_info::State>,
    /// What the `usage` reads take from the environment.
    pub(crate) usage: usage::Env,
    /// The quota cache and the history reads in flight, one per host run.
    pub(crate) usage_state: Arc<usage::State>,
    /// `ORGANON_TEST_GIT_ISOLATED=1`, read only in debug builds: git skips the owner's git
    /// config and commits as a fixed identity, for integration tests.
    pub(crate) test_git_isolated: bool,
}

impl Ctx {
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Self {
        const INSTALL_SOURCES: [&str; 4] = ["desktop", "cli", "dev", "unknown"];
        // `uptime` counts from here, as `process.uptime()` counts from the process start.
        LazyLock::force(&host_info::STARTED);
        let install_source = get("ORGANON_HOST_INSTALL_SOURCE")
            .filter(|v| INSTALL_SOURCES.contains(&v.as_str()))
            .unwrap_or_else(|| "unknown".into());
        // The desktop's host-service entry mints from `loadToken()`, whatever the config path.
        let desktop = install_source == "desktop";
        let auth_token_file = get("ORGANON_HOME_DIR")
            .filter(|dir| desktop && !dir.is_empty())
            .map(|dir| PathBuf::from(dir).join("auth-token.enc"));
        Self {
            original_version: Arc::default(),
            next_self_start: get("ORGANON_NEXT_SELF_START").as_deref() == Some("1"),
            migrated: Arc::default(),
            migration_failed: Arc::default(),
            install_source,
            registers_with_cloud: get("RELAY_URL").is_some(),
            organization_id: get("ORGANIZATION_ID"),
            db_path: get("HOST_DB_PATH").map(PathBuf::from),
            host_client_id: get("HOST_CLIENT_ID"),
            host_id: Arc::default(),
            home: get("HOME"),
            organon_home_dir: get("ORGANON_HOME_DIR")
                .map(|v| crate::js::trim(&v).to_owned())
                .filter(|v| !v.is_empty()),
            claude_config_dir: get("CLAUDE_CONFIG_DIR")
                .map(|v| crate::js::trim(&v).to_owned())
                .filter(|v| !v.is_empty()),
            host_manifest_dir: get("HOST_MANIFEST_DIR")
                .map(|v| crate::js::trim(&v).to_owned())
                .filter(|v| !v.is_empty()),
            paths_not_unicode: false,
            tmpdir: Some(tmpdir(&get)),
            bridge: None,
            github_api_url: get("ORGANON_GITHUB_API_URL")
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| "https://api.github.com".into()),
            desktop_bridge: panes::DesktopBridge::from_env(&get),
            next_panes: get("ORGANON_NEXT_PANES").as_deref() == Some("1"),
            next_panes_chat: get("ORGANON_NEXT_PANES_CHAT").as_deref() == Some("1"),
            next_agents_run: get("ORGANON_NEXT_AGENTS_RUN").as_deref() == Some("1"),
            next_agent_resume: get("ORGANON_NEXT_AGENT_RESUME").as_deref() == Some("1"),
            next_workspace_cleanup: get("ORGANON_NEXT_WORKSPACE_CLEANUP").as_deref() == Some("1"),
            next_workspace_create: get("ORGANON_NEXT_WORKSPACE_CREATE").as_deref() == Some("1"),
            next_live_launch_options: get("ORGANON_NEXT_LIVE_LAUNCH_OPTIONS").as_deref()
                == Some("1"),
            next_workspace_session: get("ORGANON_NEXT_WORKSPACE_SESSION").as_deref() == Some("1"),
            next_workspace_restore: get("ORGANON_NEXT_WORKSPACE_RESTORE").as_deref() == Some("1"),
            next_events: get("ORGANON_NEXT_EVENTS").as_deref() == Some("1"),
            next_host_only: get("ORGANON_NEXT_HOST_ONLY").as_deref() == Some("1"),
            next_file_events: get("ORGANON_NEXT_FILE_EVENTS").as_deref() == Some("1"),
            next_events_direct: get("ORGANON_NEXT_EVENTS_DIRECT").as_deref() == Some("1"),
            next_pr_created: get("ORGANON_NEXT_PR_CREATED").as_deref() == Some("1"),
            next_usage: get("ORGANON_NEXT_USAGE").as_deref() == Some("1"),
            next_host_rest: get("ORGANON_NEXT_HOST_REST").as_deref() == Some("1"),
            next_host_rest_2: get("ORGANON_NEXT_HOST_REST_2").as_deref() == Some("1"),
            next_chat_direct: get("ORGANON_NEXT_CHAT_DIRECT").as_deref() == Some("1"),
            next_auth_quarantine: get("ORGANON_NEXT_AUTH_QUARANTINE").as_deref() == Some("1"),
            next_auth_undecided: get("ORGANON_NEXT_AUTH_UNDECIDED").as_deref() == Some("1"),
            next_attachment_sweep: get("ORGANON_NEXT_ATTACHMENT_SWEEP").as_deref() == Some("1"),
            next_host_manifest: get("ORGANON_NEXT_HOST_MANIFEST").as_deref() == Some("1"),
            next_boot_backfill: get("ORGANON_NEXT_BOOT_BACKFILL").as_deref() == Some("1"),
            next_first_agents: get("ORGANON_NEXT_FIRST_AGENTS").as_deref() == Some("1"),
            next_destroy_lock: get("ORGANON_NEXT_DESTROY_LOCK").as_deref() == Some("1"),
            next_activity: get("ORGANON_NEXT_ACTIVITY").as_deref() == Some("1"),
            next_chat_bindings: get("ORGANON_NEXT_CHAT_BINDINGS").as_deref() == Some("1"),
            next_session_account: get("ORGANON_NEXT_SESSION_ACCOUNT").as_deref() == Some("1"),
            next_parallel_start: get("ORGANON_NEXT_PARALLEL_START").as_deref() == Some("1"),
            next_chat_evict: get("ORGANON_NEXT_CHAT_EVICT").as_deref() == Some("1"),
            next_fork_import_evict: get("ORGANON_NEXT_FORK_IMPORT_EVICT").as_deref() == Some("1"),
            next_no_node_fallback: get("ORGANON_NEXT_NO_NODE_FALLBACK").as_deref() == Some("1"),
            next_node_chatless: [
                "ORGANON_NEXT_NODE_CHATLESS",
                "ORGANON_NEXT_NO_NODE_FALLBACK",
            ]
            .iter()
            .all(|key| get(key).as_deref() == Some("1"))
                || get("ORGANON_NEXT_HOST_ONLY").as_deref() == Some("1"),
            next_naming: get("ORGANON_NEXT_NAMING").as_deref() == Some("1"),
            next_browser: get("ORGANON_NEXT_BROWSER").as_deref() == Some("1"),
            legacy_worktree_base_dir: get("ORGANON_LEGACY_WORKTREE_BASE_DIR"),
            api_url: get("ORGANON_API_URL").filter(|v| !v.is_empty()),
            auth_token: get("AUTH_TOKEN")
                .filter(|v| {
                    !v.is_empty()
                        && if desktop {
                            auth_token_file.is_some()
                        } else {
                            get("ORGANON_AUTH_CONFIG_PATH").is_none()
                        }
                })
                .map(host_info::Secret),
            auth_token_file,
            host_rest: Arc::default(),
            usage: usage::Env::from_env(&get),
            usage_state: Arc::default(),
            test_git_isolated: cfg!(debug_assertions)
                && get("ORGANON_TEST_GIT_ISOLATED").as_deref() == Some("1"),
        }
    }

    /// `claudeConfigDir()` (claude-roles.ts): `CLAUDE_CONFIG_DIR`, else `$HOME/.claude`.
    pub fn claude_config_dir(&self) -> Option<String> {
        self.claude_config_dir.clone().or_else(|| {
            self.home
                .as_deref()
                .map(|home| crate::node_path::join(&[home, ".claude"]))
        })
    }

    /// `HOST_MANIFEST_DIR`, trimmed, when it is set.
    pub fn host_manifest_dir(&self) -> Option<String> {
        self.host_manifest_dir.clone()
    }

    /// `resolveAppHomeDir()` (agent-setup/paths.ts): `ORGANON_HOME_DIR`, else `$HOME/.organon`.
    pub fn app_home(&self) -> Option<String> {
        self.organon_home_dir.clone().or_else(|| {
            self.home
                .as_deref()
                .map(|home| crate::node_path::join(&[home, ".organon"]))
        })
    }

    pub fn original_version(&self) -> Option<String> {
        self.original_version.read().ok().and_then(|v| v.clone())
    }

    pub fn set_original_version(&self, version: String) {
        if let Ok(mut slot) = self.original_version.write() {
            *slot = Some(version);
        }
    }

    /// The original is restarting or gone: its next version is not known yet.
    pub fn forget_original_version(&self) {
        if let Ok(mut slot) = self.original_version.write() {
            *slot = None;
        }
    }

    /// This host's migrations of the host database failed or could not run: with
    /// `next_self_start`, the original's version path is taken again.
    pub fn set_migration_failed(&self) {
        self.migration_failed
            .store(true, std::sync::atomic::Ordering::Release);
    }

    pub fn migration_failed(&self) -> bool {
        self.migration_failed
            .load(std::sync::atomic::Ordering::Acquire)
    }

    /// `next_self_start`, while this host's own migrations have not failed.
    pub fn self_starts(&self) -> bool {
        self.next_self_start && !self.migration_failed()
    }

    /// This host's migrations of the host database succeeded.
    pub fn set_migrated(&self) {
        self.migrated
            .store(true, std::sync::atomic::Ordering::Release);
    }

    /// The version `health.check` and `host.info` give, once the host database is ready: the
    /// original's while it is the one that migrates the database, else this build's
    /// (`HOST_SERVICE_VERSION`, host-service's package.json, which the bundle ships beside it).
    pub fn host_version(&self) -> Option<String> {
        if !self.self_starts() {
            return self.original_version();
        }
        self.migrated
            .load(std::sync::atomic::Ordering::Acquire)
            .then(|| HOST_SERVICE_VERSION.clone())
    }

    /// Waits until the host database is migrated, by the original or with `next_self_start` by
    /// this host, before a part that reads it starts.
    pub async fn database_ready(&self) {
        while self.host_version().is_none() {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    }

    /// `getHostId()` (shared/host-info.ts): `HOST_CLIENT_ID` when the desktop passes it, else
    /// HMAC-SHA256 of the machine's IOPlatformUUID, first 32 hex characters.
    pub fn host_id(&self) -> &str {
        self.host_id.get_or_init(|| {
            self.host_client_id
                .as_deref()
                .map(crate::js::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| host_id_from_machine_id(&machine_id()))
        })
    }
}

/// `os.tmpdir()` on POSIX: `TMPDIR`, `TMP` or `TEMP`, the first one set and not empty, else
/// `/tmp`, with one trailing slash dropped.
pub(crate) fn tmpdir(get: &impl Fn(&str) -> Option<String>) -> String {
    let dir = ["TMPDIR", "TMP", "TEMP"]
        .iter()
        .find_map(|key| get(key).filter(|v| !v.is_empty()))
        .unwrap_or_else(|| "/tmp".into());
    match dir.strip_suffix('/') {
        Some(stripped) if dir.len() > 1 => stripped.to_owned(),
        _ => dir,
    }
}

fn machine_id() -> String {
    let output = std::process::Command::new("/usr/sbin/ioreg")
        .args(["-rd1", "-c", "IOPlatformExpertDevice"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    output
        .lines()
        .find_map(|line| {
            let (_, rest) = line.split_once("\"IOPlatformUUID\"")?;
            let value = rest.split('"').nth(1)?;
            (!value.is_empty()).then(|| value.to_owned())
        })
        .unwrap_or_else(|| {
            let host = std::process::Command::new("hostname")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                .unwrap_or_default();
            let home = std::env::var("HOME").unwrap_or_default();
            format!("{host}-{home}-organon-fallback")
        })
}

pub fn host_id_from_machine_id(machine_id: &str) -> String {
    use hmac::{Hmac, KeyInit, Mac};
    let Ok(mut mac) = Hmac::<sha2::Sha256>::new_from_slice(b"organon-desktop-device-id-v1") else {
        return String::new();
    };
    mac.update(machine_id.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Who is calling: `x-organon-user-id` (trimmed, empty means none), as host-service reads it.
#[derive(Clone, Default)]
pub struct Caller {
    pub user_id: Option<String>,
    /// `x-organon-client-machine-id`, as sent.
    pub client_machine_id: Option<String>,
    /// The chats that run now, on either host, for a `sessions.*` call; `None` when unknown.
    pub chats: Option<crate::chat_reads::LiveSessions>,
    /// Runs this host's chats, for a `sessions.*` call.
    pub(crate) native: Option<std::sync::Arc<crate::native_chat::NativeChat>>,
    pub gone: Gone,
    /// `x-organon-relayed` is set: the call came through the relay, not from this machine.
    pub relayed: bool,
}

/// The request's `signal` in tRPC: done once the client has gone and the answer stream, which
/// holds the sending end, is dropped. It holds nothing open itself.
#[derive(Debug, Clone, Default)]
pub struct Gone(Option<tokio::sync::watch::Receiver<()>>);

impl Gone {
    pub fn watching(stream: tokio::sync::watch::Receiver<()>) -> Self {
        Self(Some(stream))
    }

    /// Waits until the client has gone; never, for a call with no stream.
    pub async fn wait(&self) {
        match &self.0 {
            Some(stream) => {
                let mut stream = stream.clone();
                while stream.changed().await.is_ok() {}
            }
            None => std::future::pending().await,
        }
    }

    pub fn is_gone(&self) -> bool {
        self.0.as_ref().is_some_and(|s| s.has_changed().is_err())
    }
}

pub enum Answer {
    Value(Output),
    Error(Value, BTreeMap<String, Value>),
    /// Let the original answer this call.
    Original,
}

impl Answer {
    pub fn not_found(message: &str, path: &str) -> Self {
        let (shape, meta) = crate::trpc::procedure_error("NOT_FOUND", message, path);
        Self::Error(shape, meta)
    }
}

pub struct Procedure {
    /// `protectedProcedure` in host-service: needs the pre-shared secret.
    pub protected: bool,
    /// `queryProcedure`'s limit (`meta.timeoutMs`, default 5 s); `None` for other procedures.
    pub timeout_ms: Option<u64>,
    pub run: fn(Ctx, Call, Caller) -> BoxFuture<'static, Answer>,
}

/// Runs a procedure to its answer: a panic answers like an uncaught error, and a query past its
/// limit answers `TIMEOUT` as `timeoutMiddleware` (trpc/index.ts) does.
pub async fn settle(procedure: &Procedure, ctx: Ctx, call: Call, caller: Caller) -> Answer {
    let path = call.path.clone();
    let run = tokio::spawn((procedure.run)(ctx, call, caller));
    let finished = match procedure.timeout_ms {
        None => Ok(run.await),
        Some(ms) => tokio::time::timeout(std::time::Duration::from_millis(ms), run).await,
    };
    let (code, message) = match finished {
        Ok(Ok(answer)) => return answer,
        Ok(Err(_)) => ("INTERNAL_SERVER_ERROR", "Internal server error".to_owned()),
        Err(_) => (
            "TIMEOUT",
            format!(
                "{path} timed out after {}ms",
                procedure.timeout_ms.unwrap_or_default()
            ),
        ),
    };
    let (shape, meta) = crate::trpc::procedure_error(code, &message, &path);
    Answer::Error(shape, meta)
}

/// The Rust procedures host-service declares with `.mutation(...)`. tRPC batches mutations
/// apart from queries (both arrive as POST, the client overrides the method), so one of these
/// in a batch makes it a batch of mutations, which writes in the order it was sent.
pub fn is_mutation(path: &str) -> bool {
    (path.starts_with("panes.") && path != "panes.list")
        || browser::is_mutation(path)
        || matches!(
            path,
            "accountPools.set"
                | "agents.run"
                | "system.update"
                | "promptSuggestions.next"
                | "pullRequests.refreshByWorkspaces"
                | "terminal.createSession"
                | "terminal.launchSession"
                | "terminal.writeInput"
                | "terminal.send"
                | "terminal.rename"
                | "terminal.killSession"
                | "terminal.disposeWorkspaceSessions"
                | "terminal.disposeWorktreeSessions"
                | "terminal.daemon.restart"
                | "terminal.daemon.update"
                | "terminalAgents.seedResumeCandidate"
                | "terminalAgents.clearWorkspaceStatuses"
                | "terminalAgents.resume"
                | "terminalAgents.restartAccountSessions"
                | "terminalAgents.getOrCreate"
                | "notifications.hook"
                | "usage.setDefaultAccount"
                | "usage.prepareAccount"
                | "usage.removeAccount"
                | "ports.kill"
                | "agentProfiles.create"
                | "sessions.resume"
                | "sessions.create"
                | "providers.saveKey"
                | "providers.deleteKey"
                | "agentProfiles.update"
                | "agentProfiles.delete"
                | "agentProfiles.seedDefault"
                | "agentProfiles.installSkill"
                | "agentProfiles.setSkillEnabled"
                | "agentProfiles.removeSkill"
                | "skillLearning.save"
                | "skillLearning.set"
                | "skillLibrary.write"
                | "skillLibrary.saveFolder"
                | "skillLibrary.remove"
                | "attachments.upload"
                | "attachments.delete"
                | "config.updateConfig"
                | "config.writeConfigFile"
                | "filesystem.statPath"
                | "filesystem.writeFile"
                | "filesystem.createDirectory"
                | "filesystem.createUniqueEntry"
                | "filesystem.removeEmptyDirectory"
                | "filesystem.removeFileIfUnchanged"
                | "filesystem.deletePath"
                | "filesystem.movePath"
                | "git.stageFile"
                | "git.unstageFile"
                | "git.stageAll"
                | "git.unstageAll"
                | "git.discardChanges"
                | "git.discardAllUnstaged"
                | "git.discardAllStaged"
                | "git.setBaseBranch"
                | "git.commit"
                | "git.fetchBranches"
                | "git.push"
                | "git.checkoutBranch"
                | "git.renameBranch"
                | "project.update"
                | "project.setIcon"
                | "project.setColor"
                | "project.setWorktreeBaseDir"
                | "project.setNamingInstructions"
                | "project.setSparseCheckoutPaths"
                | "project.setBranchPrefix"
                | "project.create"
                | "project.initializeGit"
                | "project.setup"
                | "project.restore"
                | "project.remove"
                | "project.purge"
                | "tagFolders.upsert"
                | "tagFolders.delete"
                | "workspace.update"
                | "workspaces.create"
                | "workspaces.createLocal"
                | "workspaces.createEnqueued"
                | "workspaces.createLocalEnqueued"
                | "workspaces.createSession"
                | "workspaces.restore"
                | "workspace.delete"
                | "workspaceCleanup.destroy"
                | "pullRequests.unlinkFromWorkspace"
                | "settings.agentConfigs.add"
                | "settings.agentConfigs.update"
                | "settings.agentConfigs.restoreDefault"
                | "settings.agentConfigs.remove"
                | "settings.agentConfigs.reorder"
                | "settings.agentConfigs.resetToDefaults"
                | "settings.branchPrefix.set"
                | "settings.chatRetention.set"
                | "memory.autoUpdate.set"
                | "settings.claudeInstructions.set"
                | "settings.claudeInstructions.reset"
                | "settings.worktreeLocation.set"
        )
}

/// The pull request runtime, when the front door runs it.
pub(crate) fn pull_request_runtime(
    ctx: &Ctx,
) -> Option<std::sync::Arc<crate::pull_request_runtime::Runtime>> {
    ctx.bridge.as_ref()?.pull_requests()
}

/// The Rust procedure for `path`, if this host answers it.
pub fn lookup(path: &str, ctx: &Ctx) -> Option<Procedure> {
    let with_db = ctx.db_path.is_some();
    match path {
        "health.check" if !ctx.registers_with_cloud && ctx.host_version().is_some() => {
            Some(Procedure {
                protected: false,
                timeout_ms: None,
                run: |ctx, _, _| Box::pin(async move { Answer::Value(health_check(&ctx)) }),
            })
        }
        "workspace.get" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(workspace::get(ctx, call)),
        }),
        "workspace.repositories" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(workspace::repositories(ctx, call)),
        }),
        "workspace.list" if with_db && ctx.organization_id.is_some() => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, caller| Box::pin(workspace::list(ctx, call, caller)),
        }),
        "filesystem.listDirectory" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(5_000),
            run: |ctx, call, _| Box::pin(filesystem::list_directory(ctx, call)),
        }),
        "filesystem.readFile" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(30_000),
            run: |ctx, call, _| Box::pin(filesystem::read_file(ctx, call)),
        }),
        "filesystem.getMetadata" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(5_000),
            run: |ctx, call, _| Box::pin(filesystem::get_metadata(ctx, call)),
        }),
        "filesystem.statPath" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(filesystem::stat_path(ctx, call)),
        }),
        "filesystem.browseHost" if ctx.home.is_some() => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(filesystem::browse_host(ctx, call)),
        }),
        "workspace.gitStatus" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(git::workspace_git_status(ctx, call)),
        }),
        "git.stageFile" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(git_write::stage_file(ctx, call)),
        }),
        "git.unstageFile" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(git_write::unstage_file(ctx, call)),
        }),
        "git.stageAll" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(git_write::stage_all(ctx, call)),
        }),
        "git.unstageAll" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(git_write::unstage_all(ctx, call)),
        }),
        "git.discardChanges" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(git_write::discard_changes(ctx, call)),
        }),
        "git.discardAllUnstaged" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(git_write::discard_all_unstaged(ctx, call)),
        }),
        "git.discardAllStaged" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(git_write::discard_all_staged(ctx, call)),
        }),
        "git.commit" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(git_write::commit(ctx, call)),
        }),
        "git.fetchBranches" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(git_remote::fetch_branches(ctx, call)),
        }),
        "git.push" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(git_remote::push(ctx, call)),
        }),
        "git.checkoutBranch" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(git_branch::checkout_branch(ctx, call)),
        }),
        "git.renameBranch" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(git_branch::rename_branch(ctx, call)),
        }),
        "git.setBaseBranch" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(git_write::set_base_branch(ctx, call)),
        }),
        "git.listBranches" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(5_000),
            run: |ctx, call, _| Box::pin(git::list_branches(ctx, call)),
        }),
        "git.getBaseBranch" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(5_000),
            run: |ctx, call, _| Box::pin(git::get_base_branch(ctx, call)),
        }),
        "git.listCommits" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(30_000),
            run: |ctx, call, _| Box::pin(git::list_commits(ctx, call)),
        }),
        "git.getCommitFiles" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(15_000),
            run: |ctx, call, _| Box::pin(git::get_commit_files(ctx, call)),
        }),
        "git.getStatus" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(15_000),
            run: |ctx, call, _| Box::pin(git_status::get_status(ctx, call)),
        }),
        "git.getDiffStatsByWorkspaces" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(60_000),
            run: |ctx, call, _| Box::pin(git_status::get_diff_stats_by_workspaces(ctx, call)),
        }),
        "git.getBranchSyncStatus" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(30_000),
            run: |ctx, call, _| Box::pin(git::get_branch_sync_status(ctx, call)),
        }),
        "git.getDiff" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(30_000),
            run: |ctx, call, _| Box::pin(git::get_diff(ctx, call)),
        }),
        "git.getDiffBulk" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(60_000),
            run: |ctx, call, _| Box::pin(git::get_diff_bulk(ctx, call)),
        }),
        "git.readDiffSideFile" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(30_000),
            run: |ctx, call, _| Box::pin(git::read_diff_side_file(ctx, call)),
        }),
        "git.getDiffPatch" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(60_000),
            run: |ctx, call, _| Box::pin(git::get_diff_patch(ctx, call)),
        }),
        "git.getPullRequest" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(5_000),
            run: |ctx, call, _| Box::pin(pull_requests::get_pull_request(ctx, call)),
        }),
        "git.getCheckJobLogs" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(30_000),
            run: |ctx, call, _| Box::pin(pull_requests::get_check_job_logs(ctx, call)),
        }),
        "agentTooling.listMcpServers" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(5_000),
            run: |ctx, call, _| Box::pin(mcp_servers::list(ctx, call)),
        }),
        "linkPreview.get" => Some(Procedure {
            protected: true,
            timeout_ms: Some(20_000),
            run: |ctx, call, _| Box::pin(link_preview::get(ctx, call)),
        }),
        "project.listGitHubRepositories" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |_, _, _| Box::pin(github_repositories::list()),
        }),
        "config.getConfigContent" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(config::get_config_content(ctx, call)),
        }),
        "config.shouldShowSetupCard" if with_db && ctx.app_home().is_some() => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(config::should_show_setup_card(ctx, call)),
        }),
        "config.getWorkspaceRunDefinition" if with_db && ctx.app_home().is_some() => {
            Some(Procedure {
                protected: true,
                timeout_ms: None,
                run: |ctx, call, _| Box::pin(config::get_workspace_run_definition(ctx, call)),
            })
        }
        "config.updateConfig" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(config::update_config(ctx, call)),
        }),
        "config.writeConfigFile" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(config::write_config_file(ctx, call)),
        }),
        "config.getConfigFiles" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(config::get_config_files(ctx, call)),
        }),
        "filesystem.resolveFileReference" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(30_000),
            run: |ctx, call, _| Box::pin(filesystem::resolve_file_reference(ctx, call)),
        }),
        "filesystem.searchFiles" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(30_000),
            run: |ctx, call, _| Box::pin(search::search_files(ctx, call)),
        }),
        "filesystem.searchContent" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(60_000),
            run: |ctx, call, _| Box::pin(search::search_content(ctx, call)),
        }),
        "filesystem.writeFile" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(fs_write::write_file(ctx, call)),
        }),
        "filesystem.createDirectory" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(fs_write::create_directory(ctx, call)),
        }),
        "filesystem.createUniqueEntry" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(fs_write::create_unique_entry(ctx, call)),
        }),
        "filesystem.removeEmptyDirectory" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(fs_write::remove_empty_directory(ctx, call)),
        }),
        "filesystem.removeFileIfUnchanged" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(fs_write::remove_file_if_unchanged(ctx, call)),
        }),
        "filesystem.deletePath" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(fs_write::delete_path(ctx, call)),
        }),
        "filesystem.movePath" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(fs_write::move_path(ctx, call)),
        }),
        "attachments.upload" if attachments::root(ctx).is_some() => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(attachments::upload(ctx, call)),
        }),
        "attachments.read" if attachments::root(ctx).is_some() => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(attachments::read(ctx, call)),
        }),
        "attachments.delete" if attachments::root(ctx).is_some() => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(attachments::delete(ctx, call)),
        }),
        "settings.agentConfigs.list" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, _, _| Box::pin(agent_configs::list(ctx)),
        }),
        "settings.agentConfigs.add" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(agent_configs::add(ctx, call)),
        }),
        "settings.agentConfigs.update" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(agent_configs::update(ctx, call)),
        }),
        "settings.agentConfigs.restoreDefault" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(agent_configs::restore_default(ctx, call)),
        }),
        "settings.agentConfigs.remove" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(agent_configs::remove(ctx, call)),
        }),
        "settings.agentConfigs.reorder" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(agent_configs::reorder(ctx, call)),
        }),
        "settings.agentConfigs.resetToDefaults" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, _, _| Box::pin(agent_configs::reset_to_defaults(ctx)),
        }),
        "sessions.list" | "sessions.get" | "sessions.read" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, caller| Box::pin(sessions::answer(ctx, call, caller)),
        }),
        "sessions.installedAgents" if ctx.next_host_rest => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, _, _| Box::pin(installed_agents::answer(ctx)),
        }),
        "sessions.create" if with_db && ctx.next_chat_direct => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, caller| Box::pin(sessions::create(ctx, call, caller)),
        }),
        // `queryProcedure` (5 s) for the list, `protectedProcedure` for its two answers.
        "sessions.closedMidTurn" if ctx.next_host_only => Some(Procedure {
            protected: true,
            timeout_ms: Some(5_000),
            run: |ctx, call, caller| Box::pin(sessions::cut_off(ctx, call, caller)),
        }),
        "sessions.resumeClosedMidTurn" | "sessions.keepClosedMidTurnPaused"
            if ctx.next_host_only =>
        {
            Some(Procedure {
                protected: true,
                timeout_ms: None,
                run: |ctx, call, caller| Box::pin(sessions::cut_off(ctx, call, caller)),
            })
        }
        "sessions.resume" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, caller| Box::pin(sessions::resume(ctx, call, caller)),
        }),
        "agentProfiles.list" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(5_000),
            run: |ctx, _, _| Box::pin(agent_profiles::list(ctx)),
        }),
        "agentProfiles.get" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(5_000),
            run: |ctx, call, _| Box::pin(agent_profiles::get(ctx, call)),
        }),
        "agentProfiles.create" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(agent_profiles::create_agent(ctx, call)),
        }),
        "agentProfiles.update" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(agent_profiles::update_agent(ctx, call)),
        }),
        "agentProfiles.delete" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(agent_profiles::delete_agent(ctx, call)),
        }),
        "agentProfiles.listSkills" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(agent_skills::list(ctx, call)),
        }),
        "agentProfiles.installSkill" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(agent_skills::install(ctx, call)),
        }),
        "agentProfiles.setSkillEnabled" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(agent_skills::set_enabled(ctx, call)),
        }),
        "agentProfiles.removeSkill" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(agent_skills::remove(ctx, call)),
        }),
        "accountPools.get" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |_, call, caller| Box::pin(account_pools::get(call, caller)),
        }),
        "accountPools.set" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |_, call, caller| Box::pin(account_pools::set(call, caller)),
        }),
        "skillLearning.get" if ctx.app_home().is_some() => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(skill_learning::mode(ctx, call, false)),
        }),
        "skillLearning.set" if ctx.app_home().is_some() => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(skill_learning::mode(ctx, call, true)),
        }),
        "skillLearning.save" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |_, call, caller| Box::pin(skill_learning::save(call, caller)),
        }),
        "skillLibrary.list" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(skill_library::list(ctx, call)),
        }),
        "skillLibrary.get" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(skill_library::get(ctx, call)),
        }),
        "skillLibrary.write" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(skill_library::write(ctx, call)),
        }),
        "skillLibrary.saveFolder" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(skill_library::save_folder(ctx, call)),
        }),
        "skillLibrary.remove" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(skill_library::remove(ctx, call)),
        }),
        "agentProfiles.seedDefault" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(agent_profiles::seed(ctx, call)),
        }),
        "providers.saveKey" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |_, call, _| Box::pin(provider_keys::save(call)),
        }),
        "providers.deleteKey" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |_, call, _| Box::pin(provider_keys::delete(call)),
        }),
        "providers.diagnostics" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |_, call, _| Box::pin(providers::diagnostics(call)),
        }),
        "providers.liveOptions" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(providers::live_options(ctx, call)),
        }),
        "settings.branchPrefix.get" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, _, _| Box::pin(settings::branch_prefix_get(ctx)),
        }),
        "github.getWorkItem" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(github::get_work_item(ctx, call)),
        }),
        "settings.branchPrefix.gitInfo" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, _, _| Box::pin(settings::branch_prefix_git_info(ctx)),
        }),
        "settings.branchPrefix.set" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(settings::branch_prefix_set(ctx, call)),
        }),
        "memory.autoUpdate.get" if ctx.app_home().is_some() => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(settings::memory_auto_update(ctx, call, false)),
        }),
        "memory.autoUpdate.set" if ctx.app_home().is_some() => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(settings::memory_auto_update(ctx, call, true)),
        }),
        "settings.chatRetention.get" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, _, _| Box::pin(settings::chat_retention_get(ctx)),
        }),
        "settings.chatRetention.set" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(settings::chat_retention_set(ctx, call)),
        }),
        "settings.claudeInstructions.get" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, _, _| Box::pin(settings::claude_instructions_get(ctx)),
        }),
        "settings.claudeInstructions.set" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(settings::claude_instructions_set(ctx, call)),
        }),
        "settings.claudeInstructions.reset" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, _, _| Box::pin(settings::claude_instructions_reset(ctx)),
        }),
        "settings.worktreeLocation.get" if with_db && ctx.app_home().is_some() => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, _, _| Box::pin(settings::worktree_location_get(ctx)),
        }),
        "settings.worktreeLocation.set" if with_db && ctx.app_home().is_some() => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(settings::worktree_location_set(ctx, call)),
        }),
        "tagFolders.list" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, _, caller| Box::pin(tag_folders::list(ctx, caller)),
        }),
        "project.list" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, _, caller| Box::pin(project::list(ctx, caller)),
        }),
        "project.get" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(project::get(ctx, call)),
        }),
        "project.findBackfillConflict" => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |_, call, _| Box::pin(project::find_backfill_conflict(call)),
        }),
        "project.listDeleted" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, _, _| Box::pin(project::list_deleted(ctx)),
        }),
        "workspaceCreation.listProjectWorktrees" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(workspace_creation::list_project_worktrees(ctx, call)),
        }),
        "workspaceCreation.getRepoContributors" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(contributors::get_repo_contributors(ctx, call)),
        }),
        "workspaceCreation.getPullRequestRowDetails" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| {
                Box::pin(pull_request_rows::get_pull_request_row_details(ctx, call))
            },
        }),
        "workspaceCreation.searchPullRequests" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(pr_search::search_pull_requests(ctx, call)),
        }),
        "workspaceCreation.searchGitHubIssues" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(issue_search::search_github_issues(ctx, call)),
        }),
        "workspaceCreation.searchBranches" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(workspace_creation::search_branches(ctx, call)),
        }),
        "project.findByPath" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(project::find_by_path(ctx, call)),
        }),
        "project.update" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(project_settings::update(ctx, call)),
        }),
        "project.setIcon" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(project_settings::set_icon(ctx, call)),
        }),
        "project.setColor" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(project_settings::set_color(ctx, call)),
        }),
        "project.setWorktreeBaseDir" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(project_settings::set_worktree_base_dir(ctx, call)),
        }),
        "project.setNamingInstructions" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(project_settings::set_naming_instructions(ctx, call)),
        }),
        "project.setSparseCheckoutPaths" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(project_settings::set_sparse_checkout_paths(ctx, call)),
        }),
        "project.setBranchPrefix" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(project_settings::set_branch_prefix(ctx, call)),
        }),
        "project.create" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, caller| Box::pin(project_create::create(ctx, call, caller)),
        }),
        "project.initializeGit" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(project_create::initialize_git(ctx, call)),
        }),
        "project.setup" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(project_clone::setup(ctx, call)),
        }),
        "project.restore" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(project_clone::restore(ctx, call)),
        }),
        "tagFolders.upsert" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, caller| Box::pin(tag_folders::upsert(ctx, call, caller)),
        }),
        "tagFolders.delete" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, caller| Box::pin(tag_folders::delete(ctx, call, caller)),
        }),
        "workspace.update" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, caller| Box::pin(workspace_update::update(ctx, call, caller)),
        }),
        "issues.getContent" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(issues::get_content(ctx, call)),
        }),
        _ if agents::answers(path, ctx) => Some(Procedure {
            protected: true,
            // The one query among them: the original's five-second query limit.
            timeout_ms: (path == "terminalAgents.accountRestartCandidates").then_some(5_000),
            run: |ctx, call, _| Box::pin(agents::run(ctx, call)),
        }),
        // `protectedProcedure`, not `queryProcedure`: no query limit.
        _ if browser::answers(path, ctx) => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(browser::run(ctx, call)),
        }),
        _ if panes::answers(path, ctx) => Some(Procedure {
            protected: true,
            // `panes.list` is a query: the original's five-second query limit.
            timeout_ms: (path == "panes.list").then_some(5_000),
            run: |ctx, call, caller| Box::pin(panes::run(ctx, call, caller)),
        }),
        _ if path.starts_with("terminal.")
            || path.starts_with("terminalAgents.")
            || path.starts_with("ports.")
            || path == "notifications.hook" =>
        {
            if terminals::layer(ctx).is_none() {
                // The layer is starting, and the original has handed its terminals over.
                ctx.bridge.as_ref().filter(|b| b.terminals_expected())?;
                return Some(Procedure {
                    protected: path != "notifications.hook",
                    timeout_ms: None,
                    run: |ctx, call, caller| Box::pin(terminals::after_start(ctx, call, caller)),
                });
            }
            let run: fn(Ctx, Call, Caller) -> BoxFuture<'static, Answer> = match path {
                "terminal.createSession" => {
                    |ctx, call, _| Box::pin(terminals::create_session(ctx, call, false))
                }
                "terminal.launchSession" => {
                    |ctx, call, _| Box::pin(terminals::create_session(ctx, call, true))
                }
                "terminal.list" => |ctx, call, _| Box::pin(terminals::list(ctx, call)),
                "terminal.hasRunningProcess" => {
                    |ctx, call, _| Box::pin(terminals::has_running_process(ctx, call))
                }
                "terminal.writeInput" => |ctx, call, _| Box::pin(terminals::write_input(ctx, call)),
                "terminal.send" => |ctx, call, _| Box::pin(terminals::send(ctx, call)),
                "terminal.snapshot" => |ctx, call, _| Box::pin(terminals::snapshot(ctx, call)),
                "terminal.transcript" => |ctx, call, _| Box::pin(terminals::transcript(ctx, call)),
                "terminal.rename" => |ctx, call, _| Box::pin(terminals::rename(ctx, call)),
                "terminal.killSession" => {
                    |ctx, call, _| Box::pin(terminals::kill_session(ctx, call))
                }
                "terminal.disposeWorkspaceSessions" => {
                    |ctx, call, _| Box::pin(terminals::dispose_workspace_sessions(ctx, call))
                }
                "terminal.disposeWorktreeSessions" => {
                    |ctx, call, _| Box::pin(terminals::dispose_worktree_sessions(ctx, call))
                }
                "terminal.daemon.getUpdateStatus"
                | "terminal.daemon.getHealth"
                | "terminal.daemon.listSessions"
                | "terminal.daemon.restart"
                | "terminal.daemon.update" => |ctx, call, _| Box::pin(terminals::daemon(ctx, call)),
                "terminalAgents.list"
                | "terminalAgents.listByWorkspace"
                | "terminalAgents.subagentTranscript"
                | "terminalAgents.findActive"
                | "terminalAgents.resumeCandidate"
                | "terminalAgents.transcript"
                | "terminalAgents.get"
                | "terminalAgents.resumedSuccessor"
                | "terminalAgents.seedResumeCandidate"
                | "terminalAgents.clearWorkspaceStatuses" => {
                    |ctx, call, _| Box::pin(terminals::agents(ctx, call))
                }
                "notifications.hook" => {
                    |ctx, call, _| Box::pin(terminals::notification_hook(ctx, call))
                }
                "ports.getAll" => |ctx, call, _| Box::pin(terminals::ports_get_all(ctx, call)),
                "ports.kill" => |ctx, call, _| Box::pin(terminals::ports_kill(ctx, call)),
                // `resume`, `getOrCreate` and the account restarts start an agent: `agents.rs`
                // answers them with `ORGANON_NEXT_AGENT_RESUME=1` (6-4e-2c).
                _ => return None,
            };
            Some(Procedure {
                protected: path != "notifications.hook",
                timeout_ms: None,
                run,
            })
        }
        "pullRequests.getByWorkspaces" if pull_request_runtime(ctx).is_some() => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(pull_requests::get_by_workspaces(ctx, call)),
        }),
        "pullRequests.refreshByWorkspaces" if pull_request_runtime(ctx).is_some() => {
            Some(Procedure {
                protected: true,
                timeout_ms: None,
                run: |ctx, call, _| Box::pin(pull_requests::refresh_by_workspaces(ctx, call)),
            })
        }
        "pullRequests.historyByWorkspaces" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(pull_requests::history_by_workspaces(ctx, call)),
        }),
        "pullRequests.getLinkedWorkspace" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(pull_requests::get_linked_workspace(ctx, call)),
        }),
        "pullRequests.unlinkFromWorkspace" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(pull_requests::unlink_from_workspace(ctx, call)),
        }),
        "project.detectExternalWorktrees" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: Some(5_000),
            run: |ctx, _, _| Box::pin(external_worktrees::detect(ctx)),
        }),
        // Queries: the original's five-second query limit.
        // No limit of their own, as in the original.
        "host.info" if ctx.next_host_rest => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(host_info::info(ctx, call)),
        }),
        "host.apiToken" if ctx.next_host_rest => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, caller| Box::pin(host_info::api_token(ctx, call, caller)),
        }),
        "system.updateStatus" if ctx.next_host_rest => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, _, _| Box::pin(host_info::update_status(ctx)),
        }),
        "system.update" if ctx.next_host_rest => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, caller| Box::pin(host_info::update(ctx, call, caller)),
        }),
        // Its own 30-second limit on the agent, none on the call, as in the original.
        "promptSuggestions.next" if ctx.next_host_rest => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, caller| Box::pin(prompt_suggestions::next(ctx, call, caller)),
        }),
        "usage.logins" if ctx.next_usage => Some(Procedure {
            protected: true,
            timeout_ms: Some(5_000),
            run: |ctx, call, _| Box::pin(usage::logins(ctx, call)),
        }),
        "usage.sessionAccount" if ctx.next_usage => Some(Procedure {
            protected: true,
            timeout_ms: Some(5_000),
            run: |ctx, call, _| Box::pin(usage::session_account(ctx, call)),
        }),
        // The original's `meta.timeoutMs` for the provider reads and the two history scans.
        "usage.quota" if with_db && ctx.next_usage => Some(Procedure {
            protected: true,
            timeout_ms: Some(15_000),
            run: |ctx, call, _| Box::pin(usage::usage_quota(ctx, call)),
        }),
        "usage.history" if with_db && ctx.next_usage => Some(Procedure {
            protected: true,
            timeout_ms: Some(120_000),
            run: |ctx, call, _| Box::pin(usage::usage_history(ctx, call)),
        }),
        "usage.leaderboardPayload" if with_db && ctx.next_usage => Some(Procedure {
            protected: true,
            timeout_ms: Some(120_000),
            run: |ctx, call, _| Box::pin(usage::leaderboard_payload(ctx, call)),
        }),
        "usage.removeAccount" if with_db && ctx.next_usage => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(usage::remove_account(ctx, call)),
        }),
        "usage.setDefaultAccount" if with_db && ctx.next_usage => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(usage::set_default_account(ctx, call)),
        }),
        "usage.prepareAccount" if ctx.next_usage => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(usage::prepare_account(ctx, call)),
        }),
        "workspaceCleanup.inspect" if with_db && ctx.next_workspace_cleanup => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(workspace_cleanup::inspect(ctx, call)),
        }),
        "project.remove" if with_db && ctx.next_workspace_cleanup => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, caller| {
                Box::pin(workspace_cleanup::project_deletion::remove(
                    ctx, call, caller,
                ))
            },
        }),
        "project.purge" if with_db && ctx.next_workspace_cleanup => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(workspace_cleanup::project_deletion::purge(ctx, call)),
        }),
        // A delete runs for minutes (teardown, worktree removal): no time limit, as a write.
        "workspaceCleanup.destroy" | "workspace.delete"
            if with_db && ctx.next_workspace_cleanup && ctx.bridge.is_some() =>
        {
            Some(Procedure {
                protected: true,
                timeout_ms: None,
                run: if path == "workspace.delete" {
                    |ctx, call, _| Box::pin(workspace_cleanup::delete(ctx, call))
                } else {
                    |ctx, call, _| Box::pin(workspace_cleanup::destroy(ctx, call))
                },
            })
        }
        // Its worktree task runs up to two minutes: no time limit, as a write.
        "workspaces.restore" if with_db && ctx.next_workspace_restore && ctx.bridge.is_some() => {
            Some(Procedure {
                protected: true,
                timeout_ms: None,
                run: |ctx, call, _| Box::pin(workspace_restore::restore(ctx, call)),
            })
        }
        // A create runs for minutes (fetch, worktree add, agents): no time limit, as a write.
        "workspaces.create" | "workspaces.createLocal"
            if with_db && ctx.next_workspace_create && ctx.bridge.is_some() =>
        {
            Some(Procedure {
                protected: true,
                timeout_ms: None,
                run: |ctx, call, caller| {
                    Box::pin(workspace_create::saga::create(ctx, call, caller))
                },
            })
        }
        "workspaces.createEnqueued" | "workspaces.createLocalEnqueued"
            if with_db && ctx.next_workspace_create && ctx.bridge.is_some() =>
        {
            Some(Procedure {
                protected: true,
                timeout_ms: None,
                run: |ctx, call, caller| {
                    Box::pin(workspace_create::saga::create_enqueued(ctx, call, caller))
                },
            })
        }
        "workspaces.createSession"
            if with_db && ctx.next_workspace_session && ctx.bridge.is_some() =>
        {
            Some(Procedure {
                protected: true,
                timeout_ms: None,
                run: |ctx, call, caller| {
                    Box::pin(workspace_create::saga::create_session(ctx, call, caller))
                },
            })
        }
        "project.deletionImpact" if with_db => Some(Procedure {
            protected: true,
            timeout_ms: None,
            run: |ctx, call, _| Box::pin(project::deletion_impact(ctx, call)),
        }),
        _ => None,
    }
}

/// Runs a read against the host database off the async threads. Any database error hands the
/// call back to the original.
pub(crate) async fn read_db<T: Send + 'static>(
    ctx: &Ctx,
    read: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T> + Send + 'static,
) -> Option<T> {
    read_db_at(ctx.db_path.clone(), read).await
}

/// [`read_db`] for a part of this host that holds the database's path, not a `Ctx`.
pub(crate) async fn read_db_at<T: Send + 'static>(
    path: Option<PathBuf>,
    read: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T> + Send + 'static,
) -> Option<T> {
    let path = path?;
    tokio::task::spawn_blocking(move || {
        // One read-only connection per blocking thread, reused across calls. In WAL mode
        // each read still sees the latest commit the original made.
        thread_local! {
            static CONNECTION: std::cell::RefCell<Option<(PathBuf, rusqlite::Connection)>> =
                const { std::cell::RefCell::new(None) };
        }
        CONNECTION.with(|slot| {
            let mut slot = slot.borrow_mut();
            if slot.as_ref().is_none_or(|(p, _)| *p != path) {
                let conn = crate::db::open_read_only(&path).ok()?;
                conn.busy_timeout(std::time::Duration::from_secs(5)).ok()?;
                *slot = Some((path.clone(), conn));
            }
            let (_, conn) = slot.as_ref()?;
            let result = read(conn);
            if result.is_err() {
                // A broken connection is not kept for the next call.
                *slot = None;
            }
            result.ok()
        })
    })
    .await
    .ok()
    .flatten()
}

/// Runs a write against the host database off the async threads, on the one write connection
/// this process keeps, in one `BEGIN IMMEDIATE` transaction: it waits for the original's
/// write lock (5 s, as host-service waits) instead of failing on a stale read snapshot.
///
/// The transaction commits only when `write` returns `Ok`. On any error nothing is committed,
/// so handing the call back to the original (`None`) runs it from the same state: a procedure
/// the original writes in several steps either commits all of its steps here or none. Once
/// this returns `Some`, the write is done: the procedure must not hand the call back. A write
/// procedure keeps `timeout_ms: None`: a timeout answers while the write may still commit.
/// One exception: `usage.setDefaultAccount` hands back after its write when the pointer file
/// fails, as the original's own upsert of the same value repeats it harmlessly.
pub(crate) async fn write_db<T: Send + 'static>(
    ctx: &Ctx,
    write: impl FnOnce(&rusqlite::Transaction<'_>) -> rusqlite::Result<T> + Send + 'static,
) -> Option<T> {
    write_db_at(ctx.db_path.clone(), write).await
}

/// [`write_db`] for a part of this host that holds the database's path, not a `Ctx`.
pub(crate) async fn write_db_at<T: Send + 'static>(
    path: Option<PathBuf>,
    write: impl FnOnce(&rusqlite::Transaction<'_>) -> rusqlite::Result<T> + Send + 'static,
) -> Option<T> {
    static WRITER: std::sync::Mutex<Option<(PathBuf, rusqlite::Connection)>> =
        std::sync::Mutex::new(None);
    let path = path?;
    tokio::task::spawn_blocking(move || {
        // A panic inside `write` rolls its transaction back while unwinding; the connection
        // is still sound, so a poisoned lock is taken as is.
        let mut slot = WRITER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if slot.as_ref().is_none_or(|(p, _)| *p != path) {
            *slot = Some((path.clone(), crate::db::open_read_write(&path).ok()?));
        }
        let (_, conn) = slot.as_mut()?;
        let result = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .and_then(|tx| {
                let value = write(&tx)?;
                tx.commit()?;
                Ok(value)
            });
        if result.is_err() {
            // Not kept for the next call: it may be broken.
            *slot = None;
        }
        result.ok()
    })
    .await
    .ok()
    .flatten()
}

/// `health.check` (health.ts): on a laptop host there is no cloud registration.
/// The version is the original's, which the desktop compares with the one it installed.
fn health_check(ctx: &Ctx) -> Output {
    Output::json(json!({
        "status": "ok",
        "pid": std::process::id(),
        "version": ctx.host_version(),
        "installSource": ctx.install_source,
        "cloudRegistered": false,
        "registrationError": null,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn ctx(pairs: &[(&str, &str)]) -> Ctx {
        let map: std::collections::HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect();
        Ctx::from_env(|key| map.get(key).cloned())
    }

    #[test]
    fn install_source_is_one_of_the_known_values() {
        assert_eq!(
            ctx(&[("ORGANON_HOST_INSTALL_SOURCE", "desktop")]).install_source,
            "desktop"
        );
        assert_eq!(
            ctx(&[("ORGANON_HOST_INSTALL_SOURCE", "brew")]).install_source,
            "unknown"
        );
        assert_eq!(ctx(&[]).install_source, "unknown");
    }

    #[test]
    fn health_check_stays_with_the_original_until_its_version_is_known() {
        let ctx = ctx(&[]);
        assert!(lookup("health.check", &ctx).is_none());
        ctx.set_original_version("2.0.9".into());
        assert!(lookup("health.check", &ctx).is_some());
        assert_eq!(health_check(&ctx).json_value()["version"], "2.0.9");
        ctx.forget_original_version();
        assert!(lookup("health.check", &ctx).is_none());
    }

    #[tokio::test]
    async fn self_start_waits_for_this_hosts_migrations_and_gives_its_version() {
        let own = ctx(&[("ORGANON_NEXT_SELF_START", "1")]);
        // The original's version does not count: this host migrates the database.
        own.set_original_version("1.0.0".into());
        assert!(lookup("health.check", &own).is_none());
        let wait =
            tokio::time::timeout(std::time::Duration::from_millis(1500), own.database_ready());
        assert!(wait.await.is_err());
        own.set_migrated();
        own.database_ready().await;
        assert!(lookup("health.check", &own).is_some());
        let version = health_check(&own).json_value()["version"].clone();
        assert_eq!(version.as_str(), Some(HOST_SERVICE_VERSION.as_str()));
        assert!(HOST_SERVICE_VERSION.split('.').count() >= 3);

        // Failed migrations: the original's version again, as with the flag off.
        let failed = ctx(&[("ORGANON_NEXT_SELF_START", "1")]);
        failed.set_migration_failed();
        assert!(lookup("health.check", &failed).is_none());
        failed.set_original_version("1.0.0".into());
        failed.database_ready().await;
        let version = health_check(&failed).json_value()["version"].clone();
        assert_eq!(version.as_str(), Some("1.0.0"));

        // Switched off, this host's migrations do not count.
        let original = ctx(&[]);
        original.set_migrated();
        assert!(lookup("health.check", &original).is_none());
        original.set_original_version("2.0.9".into());
        original.database_ready().await;
    }

    /// 7-r4: Node counts as running no chats only where it cannot start one: with no original,
    /// or with `ORGANON_NEXT_NO_NODE_FALLBACK` beside the flag.
    #[test]
    fn node_is_chatless_only_where_it_cannot_start_a_chat() {
        let chatless = |vars: &[(&str, &str)]| ctx(vars).next_node_chatless;
        assert!(!chatless(&[]));
        assert!(!chatless(&[("ORGANON_NEXT_NODE_CHATLESS", "1")]));
        assert!(!chatless(&[("ORGANON_NEXT_NO_NODE_FALLBACK", "1")]));
        assert!(chatless(&[
            ("ORGANON_NEXT_NODE_CHATLESS", "1"),
            ("ORGANON_NEXT_NO_NODE_FALLBACK", "1")
        ]));
        assert!(chatless(&[("ORGANON_NEXT_HOST_ONLY", "1")]));
    }

    /// Only with no original does this host answer its chats cut off by a restart (7-8c-3).
    #[tokio::test]
    async fn cut_off_chats_are_answered_here_only_when_host_only() {
        let paths = [
            "sessions.closedMidTurn",
            "sessions.resumeClosedMidTurn",
            "sessions.keepClosedMidTurnPaused",
        ];
        let both = ctx(&[]);
        assert!(paths.iter().all(|path| lookup(path, &both).is_none()));
        let only = ctx(&[("ORGANON_NEXT_HOST_ONLY", "1")]);
        assert!(paths.iter().all(|path| lookup(path, &only).is_some()));
        let answers = [json!([]), json!({"resumed":0}), json!({"ok":true})];
        for (path, expected) in paths.iter().zip(answers) {
            let call = crate::trpc::Call {
                path: (*path).into(),
                input: None,
            };
            let answer = sessions::cut_off(only.clone(), call, Caller::default()).await;
            let Answer::Value(crate::trpc::Output::Value { json, .. }) = answer else {
                panic!("{path}: no chats run here, so none was cut off");
            };
            assert_eq!(json, expected, "{path}");
        }
    }

    #[test]
    fn health_check_stays_with_the_original_when_it_registers_with_the_cloud() {
        let ctx = ctx(&[("RELAY_URL", "https://relay")]);
        ctx.set_original_version("2.0.9".into());
        assert!(lookup("health.check", &ctx).is_none());
    }

    #[test]
    fn database_procedures_need_the_database() {
        assert!(lookup("workspace.get", &ctx(&[])).is_none());
        assert!(lookup("workspace.get", &ctx(&[("HOST_DB_PATH", "/x")])).is_some());
        assert!(lookup("workspace.list", &ctx(&[("HOST_DB_PATH", "/x")])).is_none());
        assert!(lookup("git.status", &ctx(&[("HOST_DB_PATH", "/x")])).is_none());
    }

    #[test]
    fn the_app_home_is_organon_home_dir_or_home_dot_organon() {
        assert_eq!(
            ctx(&[("ORGANON_HOME_DIR", " /x/app "), ("HOME", "/h")]).app_home(),
            Some("/x/app".into())
        );
        assert_eq!(
            ctx(&[("ORGANON_HOME_DIR", " "), ("HOME", "/h/")]).app_home(),
            Some("/h/.organon".into())
        );
        assert_eq!(ctx(&[]).app_home(), None);
    }

    #[test]
    fn host_id_matches_the_desktop() {
        // Value printed by Node: createHmac("sha256", salt).update("ABC").digest("hex").slice(0, 32)
        assert_eq!(host_id_from_machine_id("ABC"), HOST_ID_OF_ABC);
        assert_eq!(ctx(&[("HOST_CLIENT_ID", " given ")]).host_id(), "given");
    }

    #[test]
    fn the_host_rest_calls_stay_with_the_original_until_their_flag_is_on() {
        const PATHS: [&str; 6] = [
            "sessions.installedAgents",
            "host.info",
            "host.apiToken",
            "system.updateStatus",
            "system.update",
            "promptSuggestions.next",
        ];
        let off = ctx(&[("HOME", "/h")]);
        let on = ctx(&[("HOME", "/h"), ("ORGANON_NEXT_HOST_REST", "1")]);
        for path in PATHS {
            assert!(lookup(path, &off).is_none(), "{path}");
            assert!(lookup(path, &on).is_some_and(|p| p.protected), "{path}");
        }
        assert!(is_mutation("system.update"));
        assert!(!is_mutation("system.updateStatus"));
        assert!(is_mutation("promptSuggestions.next"));
    }

    #[tokio::test]
    async fn a_query_past_its_limit_answers_timeout() {
        let slow = Procedure {
            protected: true,
            timeout_ms: Some(20),
            run: |_, _, _| {
                Box::pin(async {
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                    Answer::Original
                })
            },
        };
        let call = Call {
            path: "filesystem.listDirectory".into(),
            input: None,
        };
        let Answer::Error(shape, _) = settle(&slow, ctx(&[]), call, Caller::default()).await else {
            panic!("expected an error");
        };
        assert_eq!(
            shape["message"],
            "filesystem.listDirectory timed out after 20ms"
        );
        assert_eq!(shape["code"], -32008);
        assert_eq!(shape["data"]["code"], "TIMEOUT");
        assert_eq!(shape["data"]["httpStatus"], 408);
    }

    fn write_test_db() -> (tempfile::TempDir, Ctx) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("host.db");
        let created = rusqlite::Connection::open(&path).and_then(|c| {
            c.execute_batch(
                "pragma journal_mode = wal;
                 create table parent (id integer primary key);
                 create table child (id integer primary key,
                     parent_id integer not null references parent(id));
                 insert into parent values (1);",
            )
        });
        assert!(created.is_ok());
        let ctx = ctx(&[("HOST_DB_PATH", path.to_str().unwrap_or_default())]);
        (dir, ctx)
    }

    fn count(ctx: &Ctx, table: &str) -> i64 {
        let path = ctx.db_path.clone().unwrap_or_default();
        rusqlite::Connection::open(path)
            .and_then(|c| c.query_row(&format!("select count(*) from {table}"), [], |r| r.get(0)))
            .unwrap_or(-1)
    }

    #[tokio::test]
    async fn a_write_commits_when_it_succeeds_and_the_reads_see_it() {
        let (_dir, ctx) = write_test_db();
        let written = write_db(&ctx, |tx| tx.execute("insert into child values (1, 1)", [])).await;
        assert_eq!(written, Some(1));
        let read = read_db(&ctx, |c| {
            c.query_row("select count(*) from child", [], |r| r.get::<_, i64>(0))
        })
        .await;
        assert_eq!(read, Some(1));
    }

    #[tokio::test]
    async fn a_failed_write_commits_nothing() {
        let (_dir, ctx) = write_test_db();
        // The first insert succeeds, the second breaks the foreign key: neither is kept.
        let written = write_db(&ctx, |tx| {
            tx.execute("insert into child values (1, 1)", [])?;
            tx.execute("insert into child values (2, 99)", [])
        })
        .await;
        assert_eq!(written, None);
        assert_eq!(count(&ctx, "child"), 0);
    }

    #[tokio::test]
    async fn a_write_waits_for_the_other_writer() {
        let (_dir, ctx) = write_test_db();
        let path = ctx.db_path.clone().unwrap_or_default();
        let (locked_tx, locked_rx) = std::sync::mpsc::channel();
        let other = std::thread::spawn(move || {
            let conn = rusqlite::Connection::open(path)?;
            conn.execute_batch("begin immediate; insert into parent values (2);")?;
            let _ = locked_tx.send(());
            std::thread::sleep(std::time::Duration::from_millis(300));
            conn.execute_batch("commit")
        });
        let _ = locked_rx.recv();
        let written = write_db(&ctx, |tx| tx.execute("insert into child values (1, 2)", [])).await;
        assert!(matches!(other.join(), Ok(Ok(()))));
        assert_eq!(written, Some(1));
    }

    #[tokio::test]
    async fn a_panicking_write_commits_nothing_and_the_next_write_works() {
        let (_dir, ctx) = write_test_db();
        let panicked = write_db(&ctx, |tx| -> rusqlite::Result<()> {
            tx.execute("insert into child values (1, 1)", [])?;
            panic!("boom")
        })
        .await;
        assert_eq!(panicked, None);
        assert_eq!(count(&ctx, "child"), 0);
        let written = write_db(&ctx, |tx| tx.execute("insert into child values (2, 1)", [])).await;
        assert_eq!(written, Some(1));
    }

    #[tokio::test]
    async fn no_write_without_a_database() {
        assert_eq!(write_db(&ctx(&[]), |_| Ok(())).await, None);
        let missing = ctx(&[("HOST_DB_PATH", "/no/such/dir/host.db")]);
        assert_eq!(write_db(&missing, |_| Ok(())).await, None);
    }

    const HOST_ID_OF_ABC: &str = "a6f3aa9842871747486ab35a3777a556";
}
