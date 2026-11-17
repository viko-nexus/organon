# Phase 1 baseline: what the desktop app calls

One smoke session of the unchanged upstream desktop app, run on 2026-11-18 against upstream's local
Docker stack, to learn which cloud calls the core features really make. The result sizes step 4 of
[phase-1-rename-and-disconnect.md](../plan/phase-1-rename-and-disconnect.md).

## Setup

- Branch `feat/phase-1-rename`, upstream base `0f39bae`, Bun 1.4.3.
- `.paradev/setup.local.sh` with `SUPERSET_WORKSPACE_NAME=organon-dev`: Postgres, neon-proxy and Redis
  in Docker, API on `localhost:3001`, renderer on `localhost:3005`, app home
  `app/paradev-dev-data/` (never `~/.paradev`).
- `NEXT_PUBLIC_POSTHOG_HOST` set to `http://127.0.0.1:9` so analytics could not leave the laptop.
- Desktop started with `bun run dev:desktop` and driven over CDP (port 9333) with real mouse and
  keyboard input.

## Journey

All four steps worked:

1. Sign in with the local dev account (**Sign in as Local Admin (dev)**).
2. Add a project: **Add project → Clone from URL** with a local throwaway repository.
3. Create a workspace from the composer with a Claude prompt. The app created a git worktree and
   started Claude Code in a terminal, which added a function to `math.js`.
4. Open **Changes** and view the diff of `math.js`.

## Cloud calls seen

Counted from the API server log, cross-checked with the renderer's requests recorded over CDP.

**tRPC procedures (18 of the 248 in the router):**

| Group | Procedures | Plan for step 4 |
|---|---|---|
| User and organization | `user.myOrganization`, `user.myOrganizations`, `organization.list`, `organization.getByIdFromJwt`, `organization.listMembers`, `userSettings.get` | Answer from the local user and organization in SQLite. |
| Host | `host.roster`, `host.listMembers`, `host.relayEndpoint` | Answer with this one machine; no relay (phase 3). |
| Cloud-only features | `page.listPaginated`, `cloudWorkspace.repositories`, `leaderboard.me`, `billing.activePlan`, `automation.list`, `automation.latestRuns`, `plugins.list` | Return empty results and hide the UI entry points. Automations come back locally in phase 2. |
| Tracking | `analytics.captureEvent`, `v2Workspace.trackCreated` | Drop. |

**Other API routes:** `/api/auth/sign-in/email`, `/api/auth/get-session`, `/api/auth/token`,
`/api/auth/jwks`, `/api/auth/organization/get-full-organization` (sign-in and session), and
`/api/desktop/version` (update and notice check, to drop).

Project and workspace creation, the worktree, the terminal and the diff made no cloud call: they run
in the host service against local SQLite.

Limits: one session only. Screens not opened (Settings, Tasks, Pull requests, Automations, Pages)
will add calls when they are opened.

## Network outside the laptop

| From | To | What it is |
|---|---|---|
| Renderer | `127.0.0.1:9`, 210 requests | PostHog, blocked by the setup above. Analytics are on by default. |
| `turbo` | `64.239.109.65:443` | Turborepo's anonymous telemetry to Vercel (`telemetry.vercel.com` resolves there; `turbo.jsonc` has no remote cache). Turned on in this user's turbo settings, not by the repo. Set `TURBO_TELEMETRY_DISABLED=1` for Organon runs. |
| Host service (Electron) | `2607:6bc0::10:443` | Anthropic (whois `ANTHROPIC-V6`): the agent naming the workspace from the prompt. Expected. |

No connection went to a Paradev or Superset host from the renderer, the host service or the API
while the watcher ran. **Correction (2026-11-18):** the watcher started after `predev`, and
`predev` downloaded the pdev binary from `github.com/paradevai/pdev` releases, their GitHub release
feed. Step 3 removed that download; see the phase 1 plan.
The API's own seed step tried Resend (email) with a fake key and failed; it goes away with the stub.

## Side effects checked

- `~/.claude/settings.json`: identical to the copy taken before the run.
- `~/.paradev`: not used. The dev setup scripts now allocate ports in `~/.organon` (commit `4182d35`).
- `~/.claude.json`: Claude Code's own folder-trust answer for the throwaway worktree was saved there.

## Findings for later steps

1. **`ELECTRON_RUN_AS_NODE` breaks `bun run dev`** when started from a VS Code terminal or extension
   (Electron starts as plain Node and `electron.app` is undefined). Start with
   `env -u ELECTRON_RUN_AS_NODE`.
2. **Upstream's local stack needed two fixes** before migrations ran:
   - drizzle-kit found no `pg` or `postgres` driver and fell back to Neon's websocket driver, which
     cannot reach the local Postgres. A `pg` package linked into `node_modules` for the run fixed it.
   - Migration `0122` renames named NOT NULL constraints, which exist only from Postgres 18; the
     compose file used `postgres:17`. Moved to `postgres:18`.
3. **The clone dialog's default location is `~/.paradev/projects`**, inside the official app's home.
   Add to the step 2 rename list.
4. **Claude Code starts with `--dangerously-skip-permissions`** by default
   ([builtin-terminal-agents.ts L65](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/shared/src/builtin-terminal-agents.ts#L65)).
   Decide whether Organon keeps that default.
5. **The dev home inside the repo exposes our `CLAUDE.md`.** Worktrees under `app/paradev-dev-data/`
   sit inside this repository, so Claude Code offers to import `organon/AGENTS.md` and
   `app/AGENTS.md`. Put the dev home outside the repository for later runs.
