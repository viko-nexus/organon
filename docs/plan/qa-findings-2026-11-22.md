# QA findings, 2026-11-22

Asked by the owner after the cleanup of unused packages and docs: "jalankan dev dan testing
masing2 fitur lalu catat temuan utk rencana perbaikan". Nothing here is fixed yet; this is the
list to plan from. Severity: **high** breaks a feature, **medium** wrong or misleading, **low**
cosmetic or dev-only.

## How it was tested

- Branch `chore/cleanup-unused` (cleanup commit `d26aafad9`), dev app over CDP.
- A crawler clicked every sidebar page (Workspaces, Automations, Pull requests, Messages, Mail,
  Servers) and every Settings section (27), checking console errors, error boundaries and empty
  pages. Result: no error boundary, no empty page; one console error (F-3).
- By hand: Servers (readings, detail, containers, web servers), command palette, opening a
  workspace, Messages link tabs and Usage were checked earlier the same day.
- Whole monorepo `turbo typecheck`: 29/29 tasks pass. `packages/shared` tests: 1666 pass, 1 fail
  (F-1).

## Findings

| # | Area | Severity | Finding | Evidence | Proposed fix |
|---|---|---|---|---|---|
| F-1 | Automations | medium | The recurrence test "walks a BYHOUR list that wraps past midnight in time order" fails. It already failed before the cleanup (no change to `rrule.ts` against `main`) and fails in UTC and WITA alike. | `bun test src/rrule.test.ts` in `packages/shared`: 52 pass, 1 fail (`rrule.test.ts:400`). | Find why an hour list past midnight comes out of order in `rrule.ts`, fix it, keep the test. |
| F-2 | Local database | low (dev only) | The dev app's local DB migration fails: `ALTER TABLE settings ADD remote_access_provider` → `duplicate column name`. The installed app's log has no such error. | Dev main log; `~/Library/Logs/Organon/main.log` has 0 matches. | Repair the dev database (or reseed `organon-dev-data`); check whether the migration can run twice on any real profile before changing it. |
| F-3 | Settings › Integrations | medium | The page calls the removed cloud API and logs `No procedure found on path "integration.github.listInstallations"`. | Crawler console error. | Hide the cloud integrations page, or show only integrations that work locally. |
| F-4 | Settings | medium | Cloud-only sections remain and mean nothing in a local app: **Billing** ("Pro plan · For teams that need more power · contact us"), **Teams** ("No teams yet"), **Organization**, **API Keys**, **Mobile**. | Screenshots of each page. | Decide per section: hide or remove (log it as a decision), keeping anything Organon really uses. |
| F-5 | Servers | medium | A crash-looping container makes the server flip between Warning and Healthy at every reading, so alerts would say "failing" and "healthy again" every 5 minutes. Seen on chronicle: `elastic-logstash-1` showed "Up 2 seconds (health: starting)" and "Up 10 seconds (health: starting)" and, between them, Restarting. | Strip showed `chronicle, Warning`, the detail a moment later `Healthy`. | Count a container that restarted within the last few minutes as still failing (Docker's `RestartCount` via `docker inspect`, or "Up < 1 minute" after Restarting), and mute flapping alerts (5 changes in 5 minutes → quiet for 15 minutes, as planned from Pulse). |
| F-6 | chronicle server (ops) | medium | `elastic-logstash-1` keeps restarting. | Same readings as F-5. | Check its logs on the server (`docker logs elastic-logstash-1`); outside Organon's code. |
| F-7 | Workspaces | low (dev data) | The dev workspace "Add divide function to math.js" points to a folder that no longer exists (it was in a cleaned temp folder); the page shows "Unable to load git status". | Dev host-service log: `fatal: not a git repository`. | Check that a missing folder shows a clear "folder missing" state with a way to remove or relink the workspace; clean the dev data. |
| F-8 | Logs folder | low | `~/Library/Logs/Superset (organon-dev)` is a leftover from dev builds before the rename (last written 18 Nov 00:41). No current code writes it. | `ls -la ~/Library/Logs`; no "Superset" in `apps/desktop/src/main`. | The owner may delete it by hand; `~/Library/Logs/Superset` belongs to the official app and stays. |

## Not covered in this pass

- Sending chat prompts to agents (it spends quota) and running automations.
- Mail with a real account (the dev app has none) and Messages signed in.
- Remote access from a second device.
