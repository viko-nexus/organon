# Phase 32 · Follow-ups from phases 28 to 30

**Status: approved 2027-01-02 (D-137) after its survey. The step list below is fixed (D-129).** Phase 31 (Codex app-server) waits for the Codex quota on 2027-01-21.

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

- [ ] 32-1 Rust DB file permissions: `host.db`, `chat.db` and the backups become 0600 on create, and
  existing files are fixed at start.
- [ ] 32-2 `organon start` from the packaged app:
  - the migration folders `host-migrations` and `chat-migrations` (check `lib/node*` too);
  - an early host exit is reported as an exit, not as a 600000 ms timeout;
  - a start lock.
- [ ] 32-3 Pty daemon polish:
  - the OSC 10/11/12 reply uses the query's terminator;
  - one `ps` table per shutdown;
  - `cargo fmt` on the 28-5 files.
- [ ] 32-4 Host small fixes:
  - `no_proxy()` in `host_info` and `front_door`;
  - `canonical()` walks every missing level (F-A), with a unit test;
  - the system-detect timeout kills the process group.
- [ ] 32-5 Hard rules 1 and 2 sweep:
  - drop the Superset URL defaults;
  - rename Superset in comments, test data, `organization-plugins/rules.ts` and the
    `noreply@superset.sh` sender.

  No behaviour change.
- [ ] 32-6 Desktop UI fixes:
  - the PR viewer says "Sign in to GitHub on this machine" instead of a raw error;
  - remove the dead "Set up over SSH" dialog;
  - move the "You're all set" toast off the Send button;
  - the resource guard holds scheduled runs only on `critical` (D-137).
- [ ] 32-7 Dev, CI and test upkeep:
  - `DESKTOP_NOTIFICATIONS_PORT` in the dev shim, and drop `REALTIME_URL`;
  - remap the repo path in Rust builds;
  - cargo cache in CI;
  - the dead test branch;
  - the flaky `chats_start_side_by_side`;
  - the `plugins.ts` type errors;
  - a doc line on the shared target dir.
- [ ] E2E in the dev app.
- [ ] Install: one build and install at the end. Rollback: the previous install bundle.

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
