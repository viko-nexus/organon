# Phase 32 · Follow-ups from phases 28 to 30

**Status: done 2027-01-02, installed as install-742 (D-137).** Phase 31 (Codex app-server) waits for the Codex quota on 2027-01-21.

## Survey (2027-01-02, main `5eab16f88e`)

The follow-ups of [phase 28](phase-28-rust-pty-daemon.md#follow-ups),
[phase 29](phase-29-rust-main-logic.md#follow-ups) and [phase 30](phase-30-rust-cli.md#follow-ups)
were checked against the code, read-only. None touches the owner's chats.

- Already done: the failed-import message on the automations page
  ([page.tsx L809-810](https://github.com/viko-nexus/organon/blob/5eab16f88e/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/automations/page.tsx#L809-L810)).
- `REALTIME_URL` and `RELAY_URL` default to Superset hosts in
  [env.ts L99-100](https://github.com/viko-nexus/organon/blob/5eab16f88e/app/packages/trpc/src/env.ts#L99-L100).
  The desktop bundle does not load them, since the desktop imports `@organon/trpc` for types only.
- `host.db`, `chat.db` and the `local.db` backup are created 0644
  ([migrate.rs L162-168](https://github.com/viko-nexus/organon/blob/5eab16f88e/app-rs/crates/host/src/migrate.rs#L162-L168),
  [automations_import.rs L156-178](https://github.com/viko-nexus/organon/blob/5eab16f88e/app-rs/crates/host/src/automations_import.rs#L156-L178)).
- CI runs no `cargo test` in `cli-bundle.yml`, and has no cargo cache.

## Steps

- [x] 32-1 Rust DB file permissions: `host.db`, `chat.db` and the backups become 0600 on create, and
  existing files are fixed at start.
  Done 2027-01-02 ([#735](https://github.com/viko-nexus/organon/pull/735)): new files and backups 0600; existing 0644 files fixed at start, a chmod failure only logs.
- [x] 32-2 `organon start` from the packaged app:
  - the migration folders `host-migrations` and `chat-migrations` (check `lib/node*` too);
  - an early host exit is reported as an exit, not as a 600000 ms timeout;
  - a start lock.
  Done 2027-01-02 ([#737](https://github.com/viko-nexus/organon/pull/737)): `host-migrations`/`chat-migrations`, Node = `Contents/MacOS/Organon` with `app.asar/node_modules`, early exit reported, `start.lock`.
- [x] 32-3 Pty daemon polish:
  - the OSC 10/11/12 reply uses the query's terminator;
  - one `ps` table per shutdown;
  - `cargo fmt` on the 28-5 files.
  Done 2027-01-02 ([#739](https://github.com/viko-nexus/organon/pull/739)): BEL query gets a BEL reply; one `ps` table per shutdown; workspace fmt clean.
- [x] 32-4 Host small fixes:
  - `no_proxy()` in `host_info` and `front_door`;
  - `canonical()` walks every missing level (F-A), with a unit test;
  - the system-detect timeout kills the process group.
  Done 2027-01-02 ([#740](https://github.com/viko-nexus/organon/pull/740)): also: a delete path with `.` or `..` is refused, closing an escape through `symlink/..` found in review.
- [x] 32-5 Hard rules 1 and 2 sweep:
  - drop the Superset URL defaults;
  - rename Superset in comments, test data, `organization-plugins/rules.ts` and the
    `noreply@superset.sh` sender.

  No behaviour change.
  Done 2027-01-02 ([#736](https://github.com/viko-nexus/organon/pull/736)): `RELAY_URL`/`REALTIME_URL` required with no default.
- [x] 32-6 Desktop UI fixes:
  - the PR viewer says "Sign in to GitHub on this machine" instead of a raw error;
  - remove the dead "Set up over SSH" dialog;
  - move the "You're all set" toast off the Send button;
  - the resource guard holds scheduled runs only on `critical` (D-137).
  Done 2027-01-02 ([#738](https://github.com/viko-nexus/organon/pull/738)).
- [x] 32-7 Dev, CI and test upkeep:
  - `DESKTOP_NOTIFICATIONS_PORT` in the dev shim, and drop `REALTIME_URL`;
  - remap the repo path in Rust builds;
  - cargo cache in CI;
  - the dead test branch;
  - the flaky `chats_start_side_by_side`;
  - the `plugins.ts` type errors;
  - a doc line on the shared target dir.
  Done 2027-01-02 ([#741](https://github.com/viko-nexus/organon/pull/741)): the cargo cache was dropped: the repo allows only listed actions.
- [x] E2E in the dev app.
  Done 2027-01-02 on main `4e081ad3c4` (QA1, dev app, app home under a symlink): 8 of 8 cases PASS.
  - DB files 0600, with content unchanged.
  - `organon start` from the packaged layout, including the early exit and the concurrent start lock.
  - OSC BEL and ST replies.
  - Worktree create and delete with a symlinked home.
  - Dead `*_PROXY`.
  - PR viewer message, no SSH button, toast top-right.
  - The dev shim nudges the dev desktop.
  - Zero Superset or Paradev hosts and no home or repo path in the bundled binaries.

  UNVERIFIED: a `..` delete path through the API (paths come from the DB; unit test) and the
  resource guard (unit test). Evidence: `~/.organon/evidence/phase-32-e2e/` (summary.md), kept local.
- [x] Install: one build and install at the end. Rollback: the previous install bundle.
  Done 2027-01-02 13:06 as install-742 (merge `599688b2f5`, [#742](https://github.com/viko-nexus/organon/pull/742)): signature, bundle and CLI
  hashes, local API, chats, profile migration and CLI PASS; the owner's `host.db`, `chat.db` and
  their `-wal`/`-shm` are 0600; `/next/stats` 227 Rust calls, 0 fallback. Rollback:
  `~/.organon/install-742/Organon-prev.app` (the install-732 app).

## Follow-ups (from E2E)

- The "You're all set" toast at top-right now covers half of the two New Workspace header buttons
  ([StarNagToast.tsx L96](https://github.com/viko-nexus/organon/blob/4e081ad3c4/app/apps/desktop/src/renderer/components/StarNagToast/StarNagToast.tsx#L96)).
- The Hosts settings page says "No hosts yet." while the local host runs.
- 4 `trpc/plugins.test.ts` tests fail on main: they need a first-party `notion` manifest, and the bundle is empty since phase 27.
- The cargo cache in CI needs `Swatinem/rust-cache` allowed in the repo's Actions settings.

## Deferred

- Drop the empty automation tables from `local.db`: the rows stay until the import succeeds
  everywhere.
- A scoped, short-lived CDP token for `browser cdp`.
- Remove the Node pty daemon code, with its byte-fidelity flake.
- Move v1 terminals off `node-pty`: a phase of its own, with live terminals at risk.

## Dropped

- The 64 MiB body limit: attachments are capped at 25 MiB.
- Settings and local-api stay in main: that is a decision, not a task.
- Connector triggers are refused locally by design.
- Strict UTF-8 in `--triggers-file`: bad bytes break the JSON anyway.
- The strip warning: `strip -S` already runs.
- Close-signal validation: the only callers send `SIGHUP`, over a 0600 socket.
