# Phase 30 · The `organon` CLI in Rust

**Status: approved 2027-01-02 (D-135) after its survey. The step list below is fixed (D-129).**

## Survey (2027-01-02, main `08f5f87501`)

- `app/packages/cli`: about 12.3K lines of commands plus its libraries. Three transports: host
  tRPC (the manifest endpoint and token,
  [resolveHostTarget.ts L81](https://github.com/viko-nexus/organon/blob/08f5f87501/app/packages/cli/src/lib/host-target/resolveHostTarget.ts#L81)),
  the loopback API answered by Electron main's local-api, and local work (git, files, terminal
  attach over WS, CDP proxy, `local.db` through drizzle for settings and scripts).
- Local-api serves only a short list
  ([procedures.ts L69-131](https://github.com/viko-nexus/organon/blob/08f5f87501/app/apps/desktop/src/main/lib/local-api/procedures.ts#L69-L131))
  plus `automation.*` and `host.list`; everything else answers NOT_FOUND. Dead end to end:
  connections, environments, tasks, integrations, feedback, mcp, most of plugins, the cloud paths
  of workspaces, `auth login`, `hosts set-wake`, `automations trigger-options`.
  `organization members list` calls `organization.members.list` while local serves
  `organization.listMembers`.
- `organon schema` comes from `packages/cli-framework/src/schema.ts`; skills in
  `plugins/organon/skills` read `.commands[].path`, and several skill scripts parse `--json`.
  `--json` turns on by itself when an agent env var is set. The desktop app does not parse CLI
  output.
- The bundled binary is built by `apps/desktop/scripts/build-bundled-cli.ts` into
  `resources/bin/organon`, next to the Rust host; the desktop installs a shim in `~/.organon/bin`.
- No golden fixtures exist; 75 bun unit tests. No Lingui macros in the CLI.
- Reusable Rust: `host_manifest.rs` (`Manifest`, `read()`), reqwest and tokio-tungstenite. The host
  parses its subcommands by hand; the CLI gets its own crate.

## Steps

Fixed after the survey (D-129, D-135).

- [x] 30-1 Drop the dead cloud commands, `organon update`, the standalone distribution and the
  `cli-latest` download from the TS CLI; point `organization members list` at
  `organization.listMembers`; update the skills and docs that name removed commands.
  Done 2027-01-02 ([#721](https://github.com/viko-nexus/organon/pull/721)): also `hosts add/remove/wake`, `sessions search` and
  `--host cloud`; `system.update*` kept as typed stubs because the desktop calls them.
- [x] 30-2 Golden fixtures from the TS CLI: `organon schema`, `--help` and `--json` for the local
  and host commands against a fixture host, with a bun test that diffs them.
  Done 2027-01-02 ([#723](https://github.com/viko-nexus/organon/pull/723)): `app/packages/cli/test/golden`, byte-stable over repeated runs.
- [ ] 30-3 Rust crates: `organon-cli` (clap) and a shared host client (manifest, host target,
  token, tRPC call); `schema` and `--version` match the goldens byte for byte.
- [ ] 30-4 `status`, `start`, `stop`.
- [ ] 30-5 Host read commands: terminals list/read, agents list/read/explain, panes list,
  workspaces list/get, projects list, sessions list/read, notifications, snapshot.
- [ ] 30-6 Host mutations: panes, terminals create/send/close/wait, agents create/wait, browser
  (without `cdp`), skills, worktrees, projects create/setup, local workspaces, sessions.
- [ ] 30-7 Local-api commands: auth whoami/logout/mcp-headers, organization, automations, hosts
  list/remove/wake.
- [ ] 30-8 Local work: settings and scripts in `local.db`, config, completion.
- [ ] 30-9 Terminal attach over WS with raw mode, the `browser cdp` proxy, `hosts add` (ssh).
- [ ] 30-10 Plugins, local parts only.
- [ ] 30-11 Switch the bundle and `cli-bundle.yml` to the Rust binary, keep the shim, remove
  `@organon/cli` and `packages/cli-framework`.
- [ ] E2E in the dev app: every golden matches, the skills' commands work, terminal attach, CDP
  proxy.
- [ ] Install: one build and install at the end. Rollback: the previous install bundle.

## Risks

- Agents and skills parse `organon schema` and `--json`: the goldens guard the contract.
- TTY raw mode in terminal attach.
- 11 steps: the largest phase so far; the TS CLI stays the shipped one until 30-11.

## Follow-ups
- Carried from phase 29: see its [follow-ups](phase-29-rust-main-logic.md#follow-ups).
