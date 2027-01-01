# Phase 29 · Electron main logic in the Rust host

**Status: approved 2027-01-01 (D-134) after its survey. The step list below is fixed (D-129).**

The shell stays Electron (D-131). Main keeps windows, the browser pane and CDP, menus, tray,
the updater, notifications and dialogs. Pure logic moves to host procedures.

## Survey (2027-01-01, main `304d46189d`)

- The host is spawned attached and stopped on before-quit
  ([host-service-coordinator.ts L263-266](https://github.com/viko-nexus/organon/blob/304d46189d/app/apps/desktop/src/main/lib/host-service-coordinator.ts#L263-L266)),
  so a scheduler in the host runs only while the desktop runs, the same as today. The gain is one
  place for the logic and a CLI that works with `organon start` alone.
- The host mints its JWT from local-api, so local-api cannot move into the host without a loop.
- The host serves none of the candidates today. Every new host procedure also needs its entry in
  the TS router types the renderer uses (`@organon/host-service/trpc`).
- Automations: about 2.1K lines in `main/lib/automations`, four tables in `local.db`
  (`automations`, `automation_triggers`, `automation_runs`, `automation_prompt_versions`), reached
  over local-api at 4890 by the renderer and the CLI. Electron only for `powerMonitor` wake and the
  resource guard's hold.
- viewer-github: 270 lines, no Electron, reached over IPC; the host already resolves the user's
  GitHub login (`git_env::github_token`). Its rule "the token stays on this machine" holds when
  only this machine's host serves it and relayed callers are refused.
- `system.detect*` (263 lines) and `attachments.writeIntoWorktree` (145 lines): no Electron;
  `kind:"path"` items are paths on this machine, so relayed callers must be refused.
- Gaps found: the renderer calls `automation.runPayload`, which nothing serves; `organon automations
  create` for a local target calls `host.list`, which local-api does not serve. Both are fixed in
  this phase.
- Deferred: settings (34 renderer files, Electron login items), resource-metrics (Electron app
  metrics), local-api.

## Steps

- [ ] 29-1 viewer-github in the host: Rust handlers with `github_token`, relayed callers refused,
  TS router types; the renderer's pull-request client and attachment image use the local host;
  main's router deleted.
- [ ] 29-2 `system.detect*` and `attachments.writeIntoWorktree` in the host, local callers only,
  with the UNC check kept.
- [ ] 29-3 Automation tables in `host.db`: a host migration, then an import from `local.db`:
  backup `local.db.pre-29.bak` first, `INSERT OR IGNORE` by id in one transaction, a marker row,
  idempotent. After a verified import the rows are deleted from `local.db` (D-134); the tables
  stay empty so an older build still opens the database.
- [ ] 29-4 The host serves `automation.*`, including `runPayload`; local-api forwards
  `automation.*` to the host, so the renderer and the CLI do not change. `host.list` served for
  the CLI's create path.
- [ ] 29-5 Scheduler and dispatcher in the host; main's scheduler removed in the same PR. Main
  forwards `powerMonitor` wake and the resource guard's hold to a host procedure; run changes
  reach the nudge socket.
- [ ] E2E in the dev app (QA): an upgrade over a `local.db` with automations keeps every row,
  run and prompt version, the backup exists and a second start imports nothing; create, edit,
  pause and run from the UI and from `organon automations`; a scheduled run fires once and
  survives a desktop restart and a sleep/wake; a run due while the desktop was closed shows as
  missed; the runs page updates live; PR viewer detail, threads, diff, comment and the "no GitHub
  login" state; onboarding detects git, gh and brew; a Finder file dropped into a local workspace
  is written.
- [ ] Install: one build and install at the end. Rollback: install-708 plus
  `local.db.pre-29.bak` (the old build sees no automations without it).

## Risks

- Two schedulers if main and the host both tick: 29-5 removes main's in the same PR.
- Data: the import runs before any delete, in one transaction, with a backup.
- Rollback to install-708 needs the backup restored to see automations again.

## Follow-ups

- Settings, resource-metrics and local-api stay in main (survey above).
- Drop the empty automation tables from `local.db` in a later phase.
