# Phase 29 · Electron main logic in the Rust host

**Status: done 2027-01-01, installed and verified as install-716 (D-134).**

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

- [x] 29-1 viewer-github in the host: Rust handlers with `github_token`, relayed callers refused,
  TS router types; the renderer's pull-request client and attachment image use the local host;
  main's router deleted.
  Done 2027-01-01 ([#712](https://github.com/viko-nexus/organon/pull/712)). Accepted deviation: the host serves a thin
  `viewerGithub.fetch` proxy to `https://api.github.com` plus `status` and `getAttachmentUrl`; the
  renderer keeps the shared Octokit code with the host's fetch, and the token stays in the host.
- [x] 29-2 `system.detect*` and `attachments.writeIntoWorktree` in the host, local callers only,
  with the UNC check kept.
  Done 2027-01-01 ([#713](https://github.com/viko-nexus/organon/pull/713)); a symlinked `.organon` is refused.
- [x] 29-3 Automation tables in `host.db`: a host migration, then an import from `local.db`:
  backup `local.db.pre-29.bak` first, `INSERT OR IGNORE` by id in one transaction, a marker row,
  idempotent. After a verified import the rows are deleted from `local.db` (D-134); the tables
  stay empty so an older build still opens the database.
  Done 2027-01-01 ([#711](https://github.com/viko-nexus/organon/pull/711)): `local.db` is held in one `BEGIN IMMEDIATE` through backup,
  copy, verify and delete, with `foreign_keys=OFF` so the delete does not cascade.
- [x] 29-4 The host serves `automation.*`, including `runPayload`; local-api forwards
  `automation.*` to the host, so the renderer and the CLI do not change. `host.list` served for
  the CLI's create path.
  Done 2027-01-01 ([#714](https://github.com/viko-nexus/organon/pull/714)). A failed import is recorded and `automation.list` answers
  PRECONDITION_FAILED until a later start succeeds.
- [x] 29-5 Scheduler and dispatcher in the host; main's scheduler removed in the same PR. Main
  forwards `powerMonitor` wake and the resource guard's hold to a host procedure; run changes
  reach the nudge socket.
  Done 2027-01-01 ([#715](https://github.com/viko-nexus/organon/pull/715)). CI now runs the automation, import and host_info tests
  and clippy on host changes (78 tests passed on Linux CI).
- [x] E2E in the dev app (QA): an upgrade over a `local.db` with automations keeps every row,
  run and prompt version, the backup exists and a second start imports nothing; create, edit,
  pause and run from the UI and from `organon automations`; a scheduled run fires once and
  survives a desktop restart and a sleep/wake; a run due while the desktop was closed shows as
  missed; the runs page updates live; PR viewer detail, threads, diff, comment and the "no GitHub
  login" state; onboarding detects git, gh and brew; a Finder file dropped into a local workspace
  is written.
  Done 2027-01-01 on main `800505735d`, evidence `~/.organon/evidence/phase-29-e2e/summary.md`:
  cases 1 to 5, 7 and 8 PASS; the PR viewer's routing through the host, its "no GitHub login" state
  and the FORBIDDEN answer to relayed callers PASS. Real PR detail, threads, diff and comment are
  UNVERIFIED (no real token in tests). Sleep/wake was simulated with `automationScheduler.setHeld`
  and `automationScheduler.wake`; the Finder drop was a CDP drag with real file paths.
- [x] Install: one build and install at the end. Rollback: install-708 plus
  `local.db.pre-29.bak` (the old build sees no automations without it).
  Done 2027-01-01 23:20: install-716 (merge `78dd2b486e`, [#716](https://github.com/viko-nexus/organon/pull/716)) installed and verified:
  signature, bundle hash, local API, chats and profile migration PASS, no host-service process,
  pty daemon from the Rust host; `/next/stats` 140 Rust calls, 0 fallback. The owner's automations
  moved to `host.db` (4 automations, 1 trigger, 56 runs, 5 prompt versions; `local.db` tables
  empty; the backup holds the same rows, set to 0600 by hand, see F1). Installed UI not exercised.
  Rollback: `~/.organon/install-716/Organon-prev.app` (install-708) plus `local.db.pre-29.bak`.

## Risks

- Two schedulers if main and the host both tick: 29-5 removes main's in the same PR.
- Data: the import runs before any delete, in one transaction, with a backup.
- Rollback to install-708 needs the backup restored to see automations again.

## Follow-ups

- F1 (from E2E): `local.db.pre-29.bak` is created 0644 while `local.db` is 0600
  ([automations_import.rs L156-171](https://github.com/viko-nexus/organon/blob/800505735d/app-rs/crates/host/src/automations_import.rs#L156-L171)); `host.db` is 0644 too (older).
- F2 (from E2E, older than phase 29): with no GitHub login the PR viewer shows
  `No procedure found on path "integration.github.getPullRequestDetail"`, because `githubFor` falls
  back to the cloud client ([pullRequestClient.ts L162-175](https://github.com/viko-nexus/organon/blob/800505735d/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/pull-requests/utils/pullRequestClient/pullRequestClient.ts#L162-L175)).
- Show the failed-import message on the automations page.
- host_info's existing reqwest client does not use `no_proxy()`.
- `packages/trpc/src/env.ts` defaults `REALTIME_URL` to a Superset host (hard rule 1); check whether
  it reaches the desktop bundle and remove it.
- Base64 attachments are capped at 64 MiB by the front door; the detect timeout can leave a
  grandchild process running.
- The resource guard delays scheduled runs while memory pressure is `warn`, which is common on the
  owner's Mac.
- Settings, resource-metrics and local-api stay in main (survey above).
- Drop the empty automation tables from `local.db` in a later phase.
