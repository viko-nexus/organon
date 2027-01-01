//! The ported commands (`app/packages/cli/src/commands/<path>/command.ts`) and the tree they make.

mod start;
mod status;
mod stop;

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
        start::spec(),
        status::spec(),
        stop::spec(),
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
        _ => Err(CliError::new(
            format!("Not ported yet: {}", invocation.path.join(" ")),
            None,
        )
        .into()),
    }
}
