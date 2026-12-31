# Environment variables

Organon has no deploy: the desktop app and the Rust host in `app-rs/` run on this machine, and the
only CI is the repository's own [workflows](https://github.com/viko-nexus/organon/tree/9b16019a11b78dd9a6316f02f6b8d92b9afc78af/.github/workflows).
A new variable needs no GitHub secret and no deploy-workflow wiring. Read it where it is used, give
it a fallback when it may be absent, and add a placeholder to `.env.local.example` only if local
development needs a value.

## Launcher-owned runtime values

These are set by a launcher or the host at runtime. They do not belong in `.env` templates.

`ORGANON_HOST_INSTALL_SOURCE` is set on the host child process by the desktop coordinator
(`desktop`, [host-service-coordinator.ts L1001](https://github.com/viko-nexus/organon/blob/9b16019a11b78dd9a6316f02f6b8d92b9afc78af/app/apps/desktop/src/main/lib/host-service-coordinator.ts#L1001))
or the CLI spawner (`cli`, [spawn.ts L197](https://github.com/viko-nexus/organon/blob/9b16019a11b78dd9a6316f02f6b8d92b9afc78af/app/packages/cli/src/lib/host/spawn.ts#L197)).
A checkout may set `dev`. The Rust host reports any other value as `unknown`
([procedures/mod.rs L153](https://github.com/viko-nexus/organon/blob/9b16019a11b78dd9a6316f02f6b8d92b9afc78af/app-rs/crates/host/src/procedures/mod.rs#L153)).

`ORGANON_AGENT_LAUNCH_ID` is set by the outer agent wrapper to a process-and-start-time identifier
([agent-wrappers-common.ts L256](https://github.com/viko-nexus/organon/blob/9b16019a11b78dd9a6316f02f6b8d92b9afc78af/app/packages/agent-setup/src/agent-wrappers-common.ts#L256)).
Hook children inherit it, so a new launch in the same terminal does not inherit the previous login
attribution.

`ORGANON_ACCOUNT_ATTRIBUTION_TOKEN` is issued by the Rust host for each new terminal at PTY creation
([terminal/launch.rs L299](https://github.com/viko-nexus/organon/blob/9b16019a11b78dd9a6316f02f6b8d92b9afc78af/app-rs/crates/host/src/terminal/launch.rs#L299)).
It authorizes only that terminal's login-attribution hook metadata and is not the host
authentication token.
