# Phase 2 · Local automations

**Status:** done 2026-11-18 (decision D-18), branch `feat/local-automations`, [#4](https://github.com/viko-nexus/organon/pull/4). Paths are relative to
`app/`. Links go to the same file upstream at `0f39bae`.

## Goal

1. The Automations screen is back in the sidebar. An automation (name, prompt, agent, project or
   pinned workspace, schedule) is created, edited, paused, archived and deleted on this laptop, and
   stored in local SQLite.
2. When a run is due, Organon creates a workspace (or uses the pinned one) and starts the agent
   with the prompt, the same way the cloud dispatcher did.
3. Every run is recorded with its result. A run missed while the laptop slept or Organon was closed
   is shown as missed. It is not run later in a burst.
4. No request goes to a Paradev or Superset host (hard rule 1).

Not in this phase: event triggers (GitHub, Slack, Linear, Sentry, webhook, Gmail, Notion, Teams,
Calendar), because they need a public address or their cloud integrations; cloud hosts,
environments and machine sizes; the `organon automations` CLI commands; other machines.

## Design

**Where it runs: the Electron main process.**

- The host service cannot outlive the app: the coordinator SIGTERMs it on `before-quit`
  ([host-service-coordinator.ts](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/src/main/lib/host-service-coordinator.ts)).
  A scheduler there would live no longer than one in main.
- The renderer already calls `automation.*` on the local API, which runs in main
  (`apps/desktop/src/main/lib/local-api/procedures.ts`), and `@organon/local-db` is opened in main.
- So schedules run while Organon is running. Closing the last window keeps the app running on
  macOS (`window-all-closed` returns early on darwin in `apps/desktop/src/main/index.ts`); quitting
  stops them.

**Storage:** new `@organon/local-db` tables, modelled on the cloud schema
([packages/db/src/schema/schema.ts](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/db/src/schema/schema.ts)):
`automations`, `automation_triggers` (schedule only, with `next_run_at`), `automation_runs` (unique on
automation and `scheduled_for`) and `automation_prompt_versions`.

**API:** the local API answers the procedures the renderer calls, with the shapes it reads:
`list`, `get`, `getPrompt`, `create`, `update`, `setPrompt`, `setGroup`, `setEnabled`, `archive`,
`unarchive`, `delete`, `deleteArchived`, `runNow`, `listRuns`, `listOrgRuns`, `latestRuns`,
`orgRunStats`, `validateRrule` and `versions.list/getContent/restore`. Event-only procedures
(`runPayload`, `rotateWebhookSecret`, `setTriggerSecret`, `reportCloudLaunch`) stay `NOT_FOUND`.

**Scheduler:**

- Checks every 30 seconds, and at once after the Mac wakes or unlocks (`powerMonitor`).
- A trigger is due when its automation is enabled, not archived, and `next_run_at <= now`.
  `scheduled_for` is `next_run_at` rounded down to the minute, as in the cloud evaluator.
- Up to 10 minutes late: the run starts. Later than that: one run is recorded as missed
  (`skipped_offline`), and `next_run_at` moves to the next occurrence after now.
- Next occurrences come from `nextOccurrenceAfter` in
  [packages/shared/src/rrule.ts](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/shared/src/rrule.ts),
  which handles time zones and DST.

**Dispatch** (port of
[packages/trpc/src/router/automation/dispatch.ts](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/trpc/src/router/automation/dispatch.ts),
calling the local host service directly instead of through the relay):

1. An empty prompt fails with `no_instructions`. No running host service fails with `host_offline`.
2. Pinned workspace: start the agent in it (`agents.run`, or `sessions.create` for chat). If the
   workspace is gone, clear the pin and create a new one.
3. With a project: `workspaces.create` with branch `<name-slug>-<timestamp>`, tags (default
   `automation`) and `agents: [{agent, prompt, surface}]`. Without a project:
   `workspaces.createSession`.
4. The run moves from `dispatching` to `dispatched` (with workspace and session ids) or to
   `dispatch_failed` with an error code.

**UI:** show Automations in the sidebar again. Keep the schedule trigger only; hide the other
trigger providers, the cloud host, environment and machine-size pickers, the relay notice and the
webhook section.

## Steps

- [x] 1. Local-db schema and migration for the four tables. Done 2026-11-18 in `29748ccc2`
      (migration `0062_add_automations`, tests in `apps/desktop/src/main/lib/automations/`).
- [x] 2. Automation store in main: create, update, list, archive, delete, next-run calculation,
      prompt versions. Unit tests. Done 2026-11-18 in `f791bfa2b`
      (`apps/desktop/src/main/lib/automations/automation-store.ts`, 9 tests).
- [x] 3. Local API `automation.*` procedures on the store. Tests in the style of
      `local-api/server.test.ts`. Done 2026-11-18 in `6012806a8`
      (`apps/desktop/src/main/lib/automations/automation-procedures.ts`, 6 tests over HTTP;
      checked against the dev app's real `local.db`). `runNow` moves to step 4.
- [x] 4. Scheduler and dispatcher, with a fake clock and a fake host-service client in tests
      (due, late, missed, duplicate, host offline, pinned workspace gone). Done 2026-11-18 in
      `c4e519dc8`: `scheduler.ts`, `dispatcher.ts`, `host-caller.ts` and `automation.runNow`, 16 new
      tests. The host-service protocol was checked read-only against the dev host service
      (`sessions.capabilities`, and `agents.run` errors for a bad and a missing workspace).
- [x] 5. UI: sidebar entry back, cloud-only parts hidden, translations for new strings. Done
      2026-11-18 in `f41797f59`: Automations is in the sidebar again; the relay notice and dialog,
      cloud pickers, "Create with AI", the CLI hint and the docs link are removed (14 strings left
      every catalog, no new ones). The trigger menu already offered only "Scheduled", because event
      triggers sit behind a feature flag that is always off. `runNow` errors carry
      `automationErrorCode`, and `integration.connectionStatus` answers with no connections.
      Checked in the dev app over CDP (sidebar, empty state, editor, trigger menu, "Run now" on an
      empty automation).
- [x] 6. End-to-end check in the dev app over CDP: create an automation, "Run now", a due schedule,
      a missed run. Each must show a workspace with the agent started and a run row. Done
      2026-11-18 on project `smoke-repo` with Claude Code:
      - "Run now": run `dispatched`, workspace on branch `e2e-check-2026-11-18-01-55-08` in the
        sidebar's `automation` folder, Claude got the trigger block and the prompt and answered.
      - Due schedule (daily at 09:59 GMT+8): fired at 01:59:51 UTC for `scheduled_for` 01:59:00,
        new workspace, agent answered, next run moved to the next day.
      - Missed run (due 10:03, Organon stopped, restarted at 10:14): one `skipped_offline` row with
        `host_offline` and no workspace; next run moved to the next day; the sidebar showed one
        failure.
      - Found and fixed in `5b3c6d8ac`: the run history did not refresh after a scheduled run,
        because the renderer waits for realtime nudges. The local API now serves the nudge socket;
        after the fix a "Run now" appeared in the open run history without a reload.
      - Cleanup: the three workspaces were deleted from the sidebar with their branches, and the
        automation archived and deleted; the automation tables are empty again.
- [x] 7. Decision entry, roadmap tick, build and install. Done 2026-11-18: D-18 in `3bf01150d`;
      built from `feat/system-usage` (this branch plus the sidebar usage meters) and installed to
      `/Applications/Organon.app`; the installed app answers `automation.list` and accepts the
      nudge socket (HTTP 101).
