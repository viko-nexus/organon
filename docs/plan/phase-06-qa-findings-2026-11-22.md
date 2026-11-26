# QA findings, 2026-11-22

Asked by the owner after the cleanup of unused packages and docs: "jalankan dev dan testing
masing2 fitur lalu catat temuan utk rencana perbaikan". The fix round below covers F-1 to F-5,
F-7, F-8 and a new finding, F-9. Severity: **high** breaks a feature, **medium** wrong or misleading, **low**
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
| F-7 | Workspaces | low (dev data) | The dev workspace "Add divide function to math.js" points to a folder that no longer exists (it was in a cleaned temp folder); the page shows "Unable to load git status". | Dev host-service log: `fatal: not a git repository`. | Check that a missing folder shows a clear "folder missing" state with a way to remove or relink the workspace; clean the dev data. |
| F-8 | Logs folder | low | `~/Library/Logs/Superset (organon-dev)` is a leftover from dev builds before the rename (last written 18 Nov 00:41). No current code writes it. | `ls -la ~/Library/Logs`; no "Superset" in `apps/desktop/src/main`. | The owner may delete it by hand; `~/Library/Logs/Superset` belongs to the official app and stays. |
| F-9 | Settings › Account | medium | Changing the profile picture fails with "Failed to update avatar"; changing the name fails too. Reported by the owner during the fix round ("perbaiki juga change foto profile failed"). | The page calls `user.uploadAvatar` and `user.updateProfile`, which the local API did not serve. | Serve both from the local API and keep them in the identity file. |

## Not covered in this pass

- Sending chat prompts to agents (it spends quota) and running automations.
- Mail with a real account (the dev app has none) and Messages signed in.
- Remote access from a second device.

## Fix round, 2026-11-22

Branch `fix/qa-round-2026-11-22`. One commit and one test per finding, then one independent review
round. Decision: [D-53](../product/decisions.md).

| # | Status | Change | Test |
|---|---|---|---|
| F-1 | fixed | The test was wrong, not the recurrence: Intl wrote "Oct 29, 2026 at 8:00 PM" where the test expected "Oct 29, 2026, 8:00 PM", and the seconds come from DTSTART. It now compares instants. [c05b1fd](https://github.com/viko-nexus/organon/commit/c05b1fd87c82daaa6766eb086035123ea8cf4d99), [a49bd0a](https://github.com/viko-nexus/organon/commit/a49bd0ab84bb03ed65a72bbeb025956668b579d1) | `rrule.test.ts`: 53 pass |
| F-2 | fixed (dev data) | Migration 0064 was regenerated on 18 Nov, so the dev database recorded an older timestamp and ran it again. The row's `created_at` now matches the journal (1795003641761). The installed database already had the right value; no code change. Backup of the dev database kept in the session scratchpad. | Dev start: `[local-db] Migrations complete`, no duplicate column error |
| F-3, F-4 | fixed | Mobile, Organization, Teams, Integrations, Billing and API Keys are no longer offered in Settings, search or the command palette; a visit to their routes goes to Account before the page loads. [3bec335](https://github.com/viko-nexus/organon/commit/3bec33510aee1cf7239a896f505d6e08b4f1bc67) | `settings-search.test.ts`, `settingsSections.test.ts` |
| F-5 | fixed | `docker ps` also reads RunningFor. A running container that started less than two minutes ago, at least two minutes after it was created and after the server booted, counts as failing; one predicate replaces five copies. A container counts as recovered after two readings in a row without a failure. A paused container is not counted. [5e9aaf9](https://github.com/viko-nexus/organon/commit/5e9aaf973bf4ee657a537d0c439e29b5c3d0e6ef), [43875a7](https://github.com/viko-nexus/organon/commit/43875a7828f85a49d3374708b587150f8ac5f324) | `servers.test.ts`, `alerts.test.ts`, `serverHealth.test.ts`; chronicle read: `elastic-logstash-1  Up Less than a second (health: starting)  13 months ago` |
| F-7 | fixed | `workspace.get` reports `repositoryMissing` when a worktree's `.git` file points to a git dir that is gone; the page shows "Repository missing" with Delete and Refresh. [6639037](https://github.com/viko-nexus/organon/commit/66390377a9a8dc4efdcbdd5c46d52087fd1b8e6c), [8e4f7b5](https://github.com/viko-nexus/organon/commit/8e4f7b5d678dfec42e5e15166c0eb490b5ae17fd) | `path-state.test.ts`, `isWorktreeMissing.test.ts`; dev app showed the screen for "Add divide function to math.js" |
| F-8 | fixed | `~/Library/Logs/Superset (organon-dev)` moved to the Trash. `~/Library/Logs/Superset` (official app) untouched. | `ls ~/Library/Logs` |
| F-9 | fixed | The local API serves `user.updateProfile` and `user.uploadAvatar`. The picture is scaled to 256 pixels with NativeImage and kept as a data URL; the session, member list and organization show the current name and picture. [d90f0fc](https://github.com/viko-nexus/organon/commit/d90f0fc75f83f1a7c39cf08780792589eb5e8e69) | `profile.test.ts`, `shrink-avatar.test.ts`, `server.test.ts` |
| F-11 | fixed (follow-up, 2026-11-22) | Found after the round: a manual `docker restart` could raise one "restarting" alert, and a container crashing every 3 to 5 minutes could read as recovered between readings. The reading now also reads Docker's `RestartCount` and start time. Only the restart policy raises the count; a manual start or restart, a daemon restart or a reboot sets it to 0. A recent start with a count of 0 is not failing; the monitor counts a container as failing when its count went up since the last reading or it started again at two readings in a row (restarts from outside Docker, such as autoheal). Review fixes: a reading without a count does not count toward recovery, an exited container is not called restarting, and the inspect runs only after a good `docker ps`, on its names. [51630b5](https://github.com/viko-nexus/organon/commit/51630b57d127d1afe4a9b6829ceecce8a2f7833d) | `servers.test.ts` (including the script's exit code with nothing to inspect or a failing inspect), `alerts.test.ts`; real read-only run of the script: chronicle 55/55 containers with count and start time, only `elastic-logstash-1` failing; doa-sas 28/28, none failing |
| F-10 | fixed (follow-up, 2026-11-22) | Links outside Settings that led to the hidden pages are gone where Organon shows them: "Manage members" in the organization menu. Also removed, though Organon never shows them: the Mobile and Cloud tiles of "Use Organon anywhere" (rail layout only, which is off) and the "Use Organon on mobile" step of the getting-started card (the card is not mounted). The link in "Add plugin source" (organization plugin sources, a cloud feature shown in dev builds) is gone, and so are a "Get the best out of Pro" Help item that opened the unmounted card and the organization switcher when there is only one organization. The remaining links sit in cloud-only flows; `hidden-links.test.ts` lists each with why a local Organon never shows it and fails on any new link or stale entry. [7f59fa4](https://github.com/viko-nexus/organon/commit/7f59fa439c8ae7ac60d4d2cf39ffd3a6d39fb084) | `hidden-links.test.ts`, getting-started fixture; dev app: organization menu shows Switch organization, New window, Help, Log out |
| F-12 | fixed (follow-up, 2026-11-22) | The image picker (profile picture, agent icon, logo) is titled "Select an image", also as the macOS panel message, in every locale. [226c9e5](https://github.com/viko-nexus/organon/commit/226c9e53154d592038679e579d4727293c6a5c2b), [866e011](https://github.com/viko-nexus/organon/commit/866e011714d30bb3f8f784b4178ce0957f36059c) | `image-picker-options.test.ts`; dev app: Account › Change avatar opened a panel whose text reads "Select an image" (macOS accessibility), then cancelled |
| F-13 | fixed (follow-up, 2026-11-22) | Found while fixing F-10: the organization switcher offered "Create organization", whose page calls the cloud API. Removed; the guard redirect for a session without an organization stays. [7474a5f](https://github.com/viko-nexus/organon/commit/7474a5f684e19651bd50f71528296e84579bec1a) | `hidden-links.test.ts`; dev app: the switcher lists only "Organon" |
| F-14 | fixed (follow-up, 2026-11-26) | "Invite member" in the Tasks assignee menus, the new task dialog and the project lead picker opened a dialog that called `organization.inviteMember`, which the local API answers with 404 "Not available in Organon". All ten files that offer the item ask `useInviteMember`, which now returns nothing, so none shows it. The dialog and its store are removed, with their seven messages in every locale. The share popovers of pages and cloud workspaces still hold an invite; the local API serves neither. [b060420](https://github.com/viko-nexus/organon/commit/b060420bd714091a519f62058bd943af1b597b3b) | `hidden-links.test.ts`: `useInviteMember` returns nothing, and only the share popovers call the invite API; scoped typecheck from the renderer entry passed |

### Review

One independent review round. Conceded and fixed: a paused container counted as restarted; the
"put the repository back" advice did not work after a fresh clone; Korean and Vietnamese used a
less common word for repository; a comment repeated the test data. Kept: the two-minute rule
stays without a guard for "every container restarted at once", because that guard would also hide
two containers failing together (for example Logstash and Kibana when Elasticsearch is down).

### End-to-end in the dev app

- **Passed:** F-2 (the dev app started with `Migrations complete` and no duplicate column error)
  and F-7 (the broken dev workspace opened on the "Repository missing" screen with its path,
  Delete and Refresh).
- **Passed after the Mac recovered (16:20 WITA):**
  - F-3/F-4: Settings opened from its sidebar button lists 20 sections, none of Mobile,
    Organization, Teams, Integrations, Billing or API Keys. Searching "subscription" gives
    "No results". Router navigation to `/settings/integrations` (as the Linear prompt and project
    picker do) and the "Settings › Integrations" link in "Add repository" both end on Account,
    with no `No procedure found` error in the console. Editing the URL hash by hand shows Account
    but leaves the old hash in the address; nobody can type a URL in the app, so this stays.
  - F-5: chronicle read eight times, 20 s apart, while `elastic-logstash-1` went "Up 5 seconds",
    "Up 9 seconds", "Up 4 seconds", "Up Less than a second", "Up 8 seconds"… (health: starting).
    The server stayed Warning with "1 failing" at every reading.
  - F-9: the name field saved "Eko QA" with the "Name updated!" toast, and `local-identity.json`
    held it. A 1024×1024 PNG sent through the app's own API client came back as a 256×256 PNG
    (44 KB data URL) and showed as the avatar after a reload. The native file dialog was not
    driven; the picture went in through the same mutation the dialog's result feeds.
  - F-7 cleanup: "Delete workspace" on the broken dev workspace removed its folder and archived the
    record; it left the sidebar.
- **Data put back:** Servers turned off again in dev settings; `local-identity.json` restored from
  its backup (SHA-256 prefix `ca9dec7a3026e6cd` before and after).
- **Not driven:** the macOS file dialog for the picture (CDP cannot reach native dialogs).

### Open after this round

None. F-14, left open here, was fixed on 2026-11-26 (row above).
