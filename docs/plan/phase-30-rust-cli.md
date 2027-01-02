# Phase 30 · The `organon` CLI in Rust

**Status: approved 2027-01-02 (D-135) after its survey. The step list below is fixed (D-129). Done 2027-01-02: installed as install-732.**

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
- [x] 30-3 Rust crates: `organon-cli` and a shared host client (manifest, host target,
  token, tRPC call); `schema` and `--version` match the goldens byte for byte.
  Done 2027-01-02 ([#720](https://github.com/viko-nexus/organon/pull/720)): `app-rs/crates/cli` and `app-rs/crates/host-client`; no clap (D-135 amended).
- [x] 30-4 `status`, `start`, `stop`.
  Done 2027-01-02 ([#722](https://github.com/viko-nexus/organon/pull/722)): desktop-started hosts recognized, `stop` checks the owner, `--port 0` refused.
- [x] 30-5 Host read commands: terminals list/read, agents list/read/explain, panes list,
  workspaces list/get, projects list, sessions list/read, notifications, snapshot.
  Done 2027-01-02 ([#724](https://github.com/viko-nexus/organon/pull/724)).
- [x] 30-6 Host mutations: panes, terminals create/send/close/wait, agents create/wait, browser
  (without `cdp`), skills, worktrees, projects create/setup, local workspaces, sessions.
  Done 2027-01-02 ([#726](https://github.com/viko-nexus/organon/pull/726)).
- [x] 30-7 Local-api commands: auth whoami/logout/mcp-headers, organization, automations, hosts
  list (remove/wake dropped in 30-1).
  Done 2027-01-02 ([#727](https://github.com/viko-nexus/organon/pull/727)).
- [x] 30-8 Local work: settings and scripts in `local.db`, config, completion.
  Done 2027-01-02 ([#729](https://github.com/viko-nexus/organon/pull/729)): a `terminal_presets` value that is not a JSON array is refused, nothing written.
- [x] 30-9 Terminal attach over WS with raw mode, the `browser cdp` proxy, `attach --ssh`.
  Done 2027-01-02 ([#728](https://github.com/viko-nexus/organon/pull/728)): `hosts add` was dropped in 30-1.
- [x] 30-10 Plugins: authoring in Rust, machine commands through the desktop (D-136).
  Done 2027-01-02 ([#730](https://github.com/viko-nexus/organon/pull/730)).
- [x] 30-11 Switch the bundle and `cli-bundle.yml` to the Rust binary, keep the shim, remove
  `@organon/cli` and `packages/cli-framework`.
  Done 2027-01-02 ([#731](https://github.com/viko-nexus/organon/pull/731)): goldens moved to `app-rs/crates/cli/tests/golden` and frozen.
- [x] E2E in the dev app: every golden matches, the skills' commands work, terminal attach, CDP
  proxy.
  Done 2027-01-02 on main `2b002da9a2` (QA1, dev app, throwaway HOME): 8 of 8 cases PASS: build
  and all 134 help goldens byte-identical; `start`/`status`/`stop`; host reads and mutations;
  `browser cdp` over WS; attach in a real pty with the tty restored; settings applied live;
  scripts; completion; automations without a model run; plugins with the desktop open and closed.
  UNVERIFIED: "Stopped before attaching" (a local attach is too fast) and the installed app's
  `~/.organon/bin` shim (checked by the installer). Evidence: `~/.organon/evidence/phase-30-e2e/`
  (summary.md), kept local.
- [x] Install: one build and install at the end. Rollback: the previous install bundle.
  Done 2027-01-02 10:24 as install-732 (merge `ecab4663e2`, [#732](https://github.com/viko-nexus/organon/pull/732)): signature, bundle
  hashes, local API, chats and profile migration PASS; the bundled CLI is an arm64 Mach-O signed
  with the local certificate, `schema` and `--help` match the goldens, and `~/.organon/bin/organon
  --version` prints 2.0.9; `/next/stats` 121 Rust calls, 0 fallback. Rollback:
  `~/.organon/install-732/Organon-prev.app` (the install-716 app). The installer now reads a WAL
  `chat.db` with no open connection as `immutable=1` (no `-wal` file, nothing unmerged).

## Risks

- Agents and skills parse `organon schema` and `--json`: the goldens guard the contract.
- TTY raw mode in terminal attach.
- 11 steps: the largest phase so far; the TS CLI stays the shipped one until 30-11.

## Follow-ups

- Carried from phase 29: see its [follow-ups](phase-29-rust-main-logic.md#follow-ups).
- Goldens for write commands (agents create, browser open, automations run) are covered by E2E only.
- `organon start` has no lock against two starts at once.
- `browser cdp` prints the full host bearer token; a scoped, short-lived CDP token would be safer.
- `chats_start_side_by_side` in the host tests is timing-flaky (front_door.rs).
- Connector automation triggers are always refused locally.
- `packages/trpc/src/router/plugins/plugins.ts` has 6 type errors on main (`version` on `never`).
- The dead `without_plugins` helper in `crates/cli/tests/local_work.rs`.
- The cargo target dir shared by worktrees can pick up another worktree's rlib; `touch` the sources
  or use one target dir per worktree.
- CI runs the CLI tests on Linux only: the `/bin/ps` owner check and the attach tty code are covered
  by E2E only; `cli-bundle.yml` has no cargo cache.
- The bundle path remap covers only `$HOME`; the repo on `/Volumes/Storage` leaves its path in panic
  messages.
- `--triggers-file` reads UTF-8 strictly.
- The "Set up over SSH" desktop dialog (`buildHostsAddCommand.ts`) still offers the dropped
  `hosts add`.
- E2E F-A (older than phase 30): creating a worktree workspace is refused when the app home sits
  under a symlink and `<home>/worktrees/<project>` does not exist yet: `canonical()` resolves only
  one missing level
  ([ops.rs L67-75](https://github.com/viko-nexus/organon/blob/2b002da9a2/app-rs/crates/host/src/procedures/workspace_cleanup/ops.rs#L67-L75)).
  The owner's `~/.organon` is not under a symlink.
- E2E F-B (older than phase 30, the TS CLI had the same paths): `organon start` from the packaged
  app looks for `share/migrations` and `lib/chat-migrations`, but the bundle ships
  `host-migrations` and `chat-migrations`
  ([host.rs L271-282](https://github.com/viko-nexus/organon/blob/2b002da9a2/app-rs/crates/cli/src/host.rs#L271-L282)).
- E2E F-C: a host that dies fast is reported as "failed to start within 600000ms".
- E2E F-D (dev only): `DESKTOP_NOTIFICATIONS_PORT` is not passed to terminals, so a dev terminal's
  CLI nudges the installed app's `/settings-changed`.
- The dev shim still exports `ORGANON_WEB_URL` and `REALTIME_URL`; the bundled CLI is not stripped
  (rust-objcopy warning).
- "Superset" in shared-package comments and test data (`agent-catalog.ts`, `agent-identity.ts`,
  `account-labels.test.ts`).
