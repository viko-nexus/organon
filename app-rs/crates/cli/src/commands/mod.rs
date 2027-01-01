//! The ported commands (`app/packages/cli/src/commands/<path>/command.ts`) and the tree they make.

mod agent_wait;
mod agents;
mod auth;
mod automations;
mod browser;
mod completion;
mod config;
mod handoff;
mod hosts;
mod notifications;
mod organization;
mod pane_ops;
mod panes;
mod plugins;
mod projects;
mod scripts;
mod sessions;
mod settings;
mod skills;
mod snapshot;
mod start;
mod status;
mod stop;
mod target;
mod terminal_attach;
mod terminals;
mod themes;
mod workspace_ops;
mod workspaces;
mod worktrees;

use std::io::Write;

use organon_host_client::CliError;

use crate::output::Outcome;
use crate::parse::Invocation;
use crate::spec::{Cmd, Opt};
use crate::{Env, Failure};

/// The TS CLI's top-level names in the order its runner tries them for a suggestion: the groups,
/// then the commands, each sorted, then their aliases. The golden test checks it against the
/// schema golden.
pub const TS_ROOT_NAMES: &[&str] = &[
    "agents",
    "auth",
    "automations",
    "browser",
    "config",
    "hosts",
    "notifications",
    "organization",
    "panes",
    "plugins",
    "projects",
    "scripts",
    "sessions",
    "settings",
    "skills",
    "terminals",
    "workspaces",
    "worktrees",
    "completion",
    "schema",
    "snapshot",
    "start",
    "status",
    "stop",
    "auto",
    "org",
    "plugin",
    "presets",
    "term",
    "ws",
];

/// The whole tree: the root's options are cli.config.ts's `globals`.
pub fn tree() -> Cmd {
    let mut root = Cmd::command(crate::NAME, "");
    root.description = None;
    root.runnable = false;
    root.options = vec![
        Opt::boolean("json").desc("Output as JSON (auto-on under CI/agent envs)"),
        Opt::boolean("quiet").desc("Output IDs only"),
        Opt::string("api-key")
            .env("ORGANON_API_KEY")
            .desc("Use an Organon API key (sk_live_…)"),
    ];
    root.children = vec![
        Cmd::command(
            "schema",
            "Print every command, option and argument as JSON, for tooling that must not parse --help",
        ),
        completion::spec(),
        start::spec(),
        status::spec(),
        stop::spec(),
        snapshot::spec(),
        Cmd::group("agents", "Manage and run agents", agents::specs()),
        Cmd::group("auth", "Manage authentication", auth::specs()),
        Cmd::group(
            "automations",
            "Manage automations that run on a schedule or on events",
            automations::specs(),
        )
        .alias("auto"),
        Cmd::group(
            "config",
            "Inspect the CLI's local config file",
            config::specs(),
        ),
        Cmd::group("hosts", "Manage hosts", hosts::specs()),
        Cmd::group(
            "organization",
            "Manage organizations",
            organization::specs(),
        )
        .alias("org"),
        Cmd::group(
            "browser",
            "Drive the in-app browser panes of a workspace",
            browser::specs(),
        ),
        Cmd::group(
            "notifications",
            "Show desktop notifications from scripts and agents",
            notifications::specs(),
        ),
        Cmd::group(
            "panes",
            "Script the pane layout of a workspace in the desktop app",
            panes::specs(),
        ),
        Cmd::group(
            "plugins",
            "Manage installed plugins, and author them in a marketplace repo",
            plugins::specs(),
        )
        .alias("plugin"),
        Cmd::group("projects", "Manage projects", projects::specs()),
        Cmd::group("scripts", "Manage terminal scripts", scripts::specs()).alias("presets"),
        Cmd::group(
            "settings",
            "Read and update Organon desktop app settings",
            settings::specs(),
        ),
        Cmd::group(
            "sessions",
            "Manage chat agent sessions in a workspace",
            sessions::specs(),
        ),
        Cmd::group(
            "skills",
            "Skills installed from plugins, and the library of your own",
            skills::specs(),
        ),
        Cmd::group("terminals", "Manage terminals", terminals::specs()).alias("term"),
        Cmd::group(
            "workspaces",
            "Manage workspaces",
            workspaces::specs()
                .into_iter()
                .chain(workspace_ops::specs())
                .collect(),
        )
        .alias("ws"),
        Cmd::group(
            "worktrees",
            "List and open a project's git worktrees as workspaces",
            worktrees::specs(),
        ),
    ];
    root
}

/// Runs the command; `out` is stdout, for the progress lines a command prints while it runs.
pub async fn run(
    invocation: &Invocation<'_>,
    env: &Env,
    out: &mut dyn Write,
) -> Result<Outcome, Failure> {
    match invocation.path[..] {
        ["schema"] => Ok(Outcome::Data {
            data: Some(crate::schema::generate(
                crate::NAME,
                crate::VERSION,
                &tree(),
            )),
            message: None,
        }),
        ["start"] => start::run(invocation, env, out).await,
        ["status"] => status::run(invocation, env).await,
        ["stop"] => stop::run(invocation, env).await,
        ["snapshot"] => snapshot::run(invocation, env).await,
        ["agents", "create"] => agents::create(invocation, env).await,
        ["agents", "list"] => agents::list(invocation, env).await,
        ["agents", "read"] => agents::read(invocation, env).await,
        ["agents", "explain"] => agents::explain(invocation, env).await,
        ["agents", "wait"] => agents::wait(invocation, env).await,
        ["auth", "whoami"] => auth::whoami(invocation, env).await,
        ["auth", "logout"] => auth::logout(env),
        ["auth", "mcp-headers"] => auth::mcp_headers(invocation, env).await,
        ["automations", "list"] => automations::list(invocation, env).await,
        ["automations", "get"] => automations::get(invocation, env).await,
        ["automations", "logs"] => automations::logs(invocation, env).await,
        ["automations", "run"] => automations::run(invocation, env).await,
        ["automations", "pause"] => automations::set_enabled(invocation, env, false).await,
        ["automations", "resume"] => automations::set_enabled(invocation, env, true).await,
        ["automations", "archive"] => {
            automations::archive(invocation, env, "automation.archive").await
        }
        ["automations", "unarchive"] => {
            automations::archive(invocation, env, "automation.unarchive").await
        }
        ["automations", "delete"] => {
            automations::archive(invocation, env, "automation.deleteArchived").await
        }
        ["automations", "prompt", "get"] => automations::prompt_get(invocation, env).await,
        ["automations", "prompt", "set"] => automations::prompt_set(invocation, env).await,
        ["automations", "create"] => automations::create(invocation, env).await,
        ["automations", "update"] => automations::update(invocation, env).await,
        ["completion"] => Ok(completion::run(invocation)),
        ["config", "check"] => config::run(env),
        ["scripts", "add"] => scripts::add(invocation, env).await,
        ["scripts", "delete"] => scripts::delete(invocation, env).await,
        ["scripts", "edit"] => scripts::edit(invocation, env).await,
        ["scripts", "list"] => scripts::list(env),
        ["settings", "get"] => settings::get(invocation, env).await,
        ["settings", "list"] => settings::list(env).await,
        ["settings", "reset"] => settings::reset(invocation, env).await,
        ["settings", "set"] => settings::set(invocation, env).await,
        ["settings", "theme", "export"] => themes::export(invocation, env),
        ["settings", "theme", "get"] => themes::get(env),
        ["settings", "theme", "import"] => themes::import(invocation, env).await,
        ["settings", "theme", "list"] => themes::list(env),
        ["settings", "theme", "remove"] => themes::remove(invocation, env).await,
        ["settings", "theme", "set"] => themes::set(invocation, env).await,
        ["hosts", "list"] => hosts::list(invocation, env).await,
        ["organization", "list"] => organization::list(invocation, env).await,
        ["organization", "switch"] => organization::switch(invocation, env).await,
        ["organization", "members", "list"] => organization::members_list(invocation, env).await,
        ["notifications", "show"] => notifications::show(invocation, env).await,
        ["panes", "list"] => panes::list(invocation, env).await,
        ["panes", ref rest @ ..] => pane_ops::run(rest, invocation, env).await,
        ["plugins", ref rest @ ..] => plugins::run(rest, invocation, env).await,
        ["browser", ref rest @ ..] => browser::run(rest, invocation, env).await,
        ["projects", "create"] => projects::create(invocation, env).await,
        ["projects", "list"] => projects::list(invocation, env).await,
        ["projects", "setup"] => projects::setup(invocation, env).await,
        ["sessions", "list"] => sessions::list(invocation, env).await,
        ["sessions", "read"] => sessions::read(invocation, env).await,
        ["sessions", ref rest @ ..] => sessions::mutate(rest, invocation, env).await,
        ["skills", ref rest @ ..] => skills::run(rest, invocation, env).await,
        ["terminals", "attach"] => terminal_attach::attach(invocation, env).await,
        ["terminals", "close"] => terminals::close(invocation, env).await,
        ["terminals", "create"] => terminals::create(invocation, env).await,
        ["terminals", "list"] => terminals::list(invocation, env).await,
        ["terminals", "read"] => terminals::read(invocation, env).await,
        ["terminals", "send"] => terminals::send(invocation, env).await,
        ["terminals", "wait"] => terminals::wait(invocation, env).await,
        ["workspaces", "archive"] => workspace_ops::archive(invocation, env).await,
        ["workspaces", "create"] => workspace_ops::create(invocation, env).await,
        ["workspaces", "list"] => workspaces::list(invocation, env).await,
        ["workspaces", "get"] => workspaces::get(invocation, env).await,
        ["workspaces", "open"] => workspace_ops::open(invocation, env).await,
        ["workspaces", "update"] => workspace_ops::update(invocation, env).await,
        ["worktrees", "list"] => worktrees::list(invocation, env).await,
        ["worktrees", "open"] => worktrees::open(invocation, env).await,
        _ => Err(CliError::new(
            format!("Not ported yet: {}", invocation.path.join(" ")),
            None,
        )
        .into()),
    }
}
