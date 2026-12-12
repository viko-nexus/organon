# Phase 1 · Rename and disconnect

**Status:** done 2026-11-18 (branch `feat/phase-1-rename`, [#1](https://github.com/viko-nexus/organon/pull/1)). **Upstream base:** `0f39bae`. Paths below are relative to `app/`; links go
to the same file upstream.

## Goal

1. Organon builds from `app/` under its own name and identity, and runs **at the same time as** the
   official upstream app on this laptop without sharing data, keychain entries, URL protocol or ports.
2. Organon makes **no request** to any upstream host.
3. The core still works with no account: add a local project, create a workspace (worktree), run
   Claude Code in its terminal, review the diff.

Not in this phase: automations (phase 2), remote access (phase 3), role agents (phase 4), and every
cloud-only feature (cloud workspaces, pages, channels, billing, leaderboard, mobile, integrations
that sign in through their servers).

## Step 1 · Baseline

- [x] Read `DEVELOPMENT.md` and `scripts/postinstall.sh` before installing (`package.json` runs it
      as `postinstall`). Done 2026-11-18; findings below.
- [x] `bun install` with the Bun version in `.bun-version`, start the desktop app in dev mode, and
      note what breaks with no upstream sign-in. Done 2026-11-18: with no API the app stops at
      `/sign-in`; the baseline ran against upstream's local Docker stack instead. Report:
      [research/phase-1-baseline.md](https://github.com/viko-nexus/organon/blob/6b27e444f8f5f43eeecf60add011abaa5ce25646/docs/research/phase-1-baseline.md).

Findings of 2026-11-18, before any install:

- **Bun:** `.bun-version` asks for 1.4.3; this laptop has 1.3.14.
- **Install scripts contact no upstream host.** `scripts/postinstall.sh` runs `sherif` (workspace
  lint), compiles the Lingui catalogs, downloads the Electron binary (`install-electron`) and rebuilds
  native modules (`electron-builder install-app-deps`). Two packages add their own:
  `apps/docs` runs `fumadocs-mdx`, `packages/macos-process-metrics` runs `node-gyp rebuild`.
- **`predev` touches the official app's folder.** `apps/desktop/scripts/clean-launch-services.ts`
  scans `~/.paradev/worktrees` and unregisters Launch Services entries under it. That breaks hard
  rule 6. Fixed 2026-11-18 in `da04a2a`: it now scans `~/.organon/worktrees`.
- **A dev run without a home override uses `~/.paradev`.** With no `SUPERSET_WORKSPACE_NAME` and no
  `SUPERSET_HOME_DIR`, the app home is `~/.paradev`, the official app's data, and
  `moveLegacyAppHome()` moves a real `~/.superset` folder into it
  ([legacy-home-move.ts](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/agent-setup/src/legacy-home-move.ts)).
  A custom `SUPERSET_HOME_DIR` (any path other than those two) skips the move. Every dev run until
  step 2 is done: `SUPERSET_HOME_DIR=~/.organon-dev SUPERSET_WORKSPACE_NAME=organon-dev`.
- **Claude Code hooks are shared, not duplicated.** The hook command written to
  `~/.claude/settings.json` calls `$SUPERSET_HOME_DIR/hooks/notify.sh`, so one set of entries
  serves whichever app started the terminal, and both apps recognise it as their own
  ([agent-wrappers-common.ts L20](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/agent-setup/src/agent-wrappers-common.ts#L20)).
  Keep the variable name in step 2 so Organon does not add a second set.
- **Upstream already runs on a local stack in dev.** `DEVELOPMENT.md` and `.paradev/setup.local.sh`
  start Postgres, neon-proxy and Redis in Docker, copy `.env.local.example` to `.env` and seed a dev
  account (`admin@local.test`). In that file the API, web, relay and realtime URLs are `localhost`,
  but `NEXT_PUBLIC_POSTHOG_HOST` is still `https://us.i.posthog.com`; blank it for the baseline run.
  Decide in step 4 whether this local API replaces the in-process stub: it needs Docker and a
  Postgres database, which D-07 rules out today.
- [x] Log every cloud tRPC procedure the app calls during a short smoke run (open app, add project,
      create workspace, run Claude, view diff). This list decides the size of step 4. Done
      2026-11-18: 18 of 248 procedures plus the auth routes, listed in
      [research/phase-1-baseline.md](https://github.com/viko-nexus/organon/blob/6b27e444f8f5f43eeecf60add011abaa5ce25646/docs/research/phase-1-baseline.md).

## Step 2 · Rename (identity)

Rename everything (decision D-14, hard fork): what users and the OS see, and also package names,
identifiers, environment variables, comments, file and folder names. Hostnames stay until step 3.
Values are in [naming.md](../product/naming.md).

| Item | Upstream value | Where |
|---|---|---|
| Product name | `Superset`. It names the app bundle, userData folder, logs and keychain entry, so leaving it unchanged would share them with the official app. | [apps/desktop/package.json L3](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/package.json#L3), [electron-builder.ts L19–22](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/electron-builder.ts#L19-L22) |
| Display name | `Superset` | [env.main.ts L32](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/src/main/env.main.ts#L32) |
| App id | `com.superset.desktop`, `com.superset.desktop.canary` | [electron-builder.ts L50](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/electron-builder.ts#L50), [electron-builder.canary.ts L28](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/electron-builder.canary.ts#L28) |
| URL protocol | `superset` (dev: `superset-<workspace>`) | [packages/shared/src/constants.ts L23–25](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/shared/src/constants.ts#L23-L25), [apps/desktop/src/shared/constants.ts L11–13](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/src/shared/constants.ts#L11-L13) |
| Home directory | `~/.paradev` (dev: `~/.paradev-<workspace>`) | [apps/desktop/src/main/lib/app-environment.ts L8–24](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/src/main/lib/app-environment.ts#L8-L24) |
| Per-project config folder | `.paradev` (legacy `.superset`) inside each project | [packages/shared/src/project-config/constants.ts L1–3](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/shared/src/project-config/constants.ts#L1-L3) |
| Host-service port | `4879` | [packages/host-service/src/env.ts L25](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/host-service/src/env.ts#L25) |
| CLI command | `superset` | find the CLI entry during this step |
| Icons, logo, window title, About, menus, help and docs links | upstream and Superset | find during this step |

- [x] Change every row above. Done 2026-11-18 in `ef5fca5`: `Organon`, `com.vikonexus.organon`,
      `organon://`, `~/.organon`, port 4889, CLI `organon`; package scope `@organon/*` and every
      identifier as well (D-14).
- [x] Decide per-project config: keep reading `.paradev` (shared with the official app) or move to
      `.organon`. Decided 2026-11-18: `.organon` only, no fallback (D-11 in
      [decisions.md](../product/decisions.md)). This repo's own `app/.paradev/` (upstream's dev setup
      scripts) stays as it is.
- [x] Move the clone dialog's default location from `~/.paradev/projects` to `~/.organon/projects`
      (found in the baseline run). Checked 2026-11-18 in the dev app.
- [x] Replace icons and logo with the lyre in [docs/brand/](../brand/README.md) (source SVGs and
      `organon.icns`, decision D-12).
- [x] Check how the app installs its Claude Code hooks into `~/.claude/settings.json`. Organon must
      not overwrite or duplicate the official app's entries. Done 2026-11-18: Organon writes its own
      entries guarded by `$ORGANON_HOME_DIR`; the official app's entries stayed byte-identical (D-14).
- [x] Keep `LICENSE.md` and its copyright line; add our notice next to it. Done 2026-11-18.

Checked 2026-11-18 with the dev app over CDP: sign-in page and home show the lyre and "Organon",
window title `Organon`, dev bundle `com.vikonexus.organon.organon-dev` with scheme
`organon-organon-dev`, no open file under `~/.paradev`. Typecheck 34 of 34 workspaces, biome check
clean, sherif clean, i18n 0 missing in 18 locales. Notes for later runs:

- Recreate `app/.env` after the rename (`.organon/setup.local.sh`); an old one still holds
  `SUPERSET_*` names.
- `wrangler dev` (the relay worker) connects to Cloudflare. Set `WRANGLER_SEND_METRICS=false` with
  `TURBO_TELEMETRY_DISABLED=1`; the relay goes in step 3.

## Step 3 · Cut connections

Default service URLs live in
[apps/desktop/src/main/env.main.ts L21–32](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/src/main/env.main.ts#L21-L32).

| Connection | Upstream default | Plan |
|---|---|---|
| API (tRPC, sign-in) | `https://api.paradev.com` | Local stub (step 4). |
| Web app | `https://app.paradev.com` | Remove links. |
| Marketing and docs | `https://<root domain>`, `docs.paradev.com` | Remove, or point to our docs. |
| Streams | `https://streams.<root domain>`, `https://superset-stream.fly.dev` | Off. Check whether terminals need it locally. |
| Relay | `https://relay.superset.sh` | Off. Phase 3 replaces it with Cloudflare Tunnel. |
| Realtime | `https://realtime.superset.sh` | Off. |
| PostHog | `https://us.i.posthog.com` | Remove the code paths, not only the key. |
| Sentry | `SENTRY_DSN_DESKTOP`, `SENTRY_DSN_HOST_SERVICE` | Remove `apps/desktop/src/main/lib/sentry.ts`, `apps/desktop/src/renderer/lib/sentry.ts` and their callers. |
| Auto-update | GitHub releases of paradevai/paradev ([auto-updater.ts L83–84](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/src/main/lib/auto-updater.ts#L83-L84), [L564](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/src/main/lib/auto-updater.ts#L564)) | Off. Also drop `publish` in [electron-builder.ts L61–64](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/electron-builder.ts#L61-L64). |

Hostnames found in `apps/desktop/src`, `packages/host-service/src` and `packages/shared/src` on
2026-11-17 (counts include tests and comments): `app.superset.sh` 52, `superset.sh` 33,
`paradev.com` 31, `docs.paradev.com` 26, `api.superset.sh` 25, `api.paradev.com` 12,
`app.paradev.com` 10, `relay.superset.sh` 5, `docs.superset.sh` 5, `m.paradev.com` 4.

- [x] Every row above handled. Done 2026-11-18 in `70107df`: API, web, streams, relay and realtime
      default to `http://127.0.0.1:4890` (the step 4 server); links go to the repository; Sentry
      and PostHog code and packages removed (all feature flags off); auto-update off and `publish`
      dropped; `apps/relay` removed.
- [x] Every hostname above removed from runtime code (tests and fixtures may keep `example.com`).
      Done 2026-11-18 for the desktop app, host service, CLI and shared code. Server-only code that
      `apps/api` runs (`packages/auth`, `trpc`, `db`, `email`, `sandbox`) keeps its hosts until
      step 4 removes the API; 39 test files still name the old hosts as fixtures.

Also found and fixed in step 3:

- **`predev` downloaded pdev from `github.com/paradevai/pdev` releases** (`bundle:pdev`), which is
  their GitHub release feed (hard rule 1). It ran during the baseline run of step 1, before the
  connection watcher started, so the baseline report missed it. Removed.
- **The GitHub star prompt ran `gh api -X PUT user/starred/<repo>`.** After the rename it named a
  repository we do not own. It no longer calls GitHub.
- **The rename pointed third-party handles at accounts we do not own** (X, LinkedIn, YouTube, YC,
  a Homebrew tap, an npm scope, the plugin marketplace repo). All now point at this repository.

Checked 2026-11-18 with the dev app over CDP, a watcher on every process of the dev run started
before `predev`: sign in, add project, workspace with Claude, diff, all working. The only
connection outside the laptop went to Anthropic (`2607:6bc0::10`, whois `Anthropic, PBC`), from
the host service naming the workspace. The dev build output has no upstream host.

## Step 4 · Local account and local server stub

- [x] **Local account:** one local user and one local organization in the local SQLite database
      (the `users` and `organizations` tables already exist in `packages/local-db`). The app opens
      straight into the workspace view; the redirect to `/sign-in` in
      [_authenticated/layout.tsx L77–103](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/src/renderer/routes/_authenticated/layout.tsx#L77-L103)
      no longer fires.
- [x] **Host service:** give it the local organization id, a local token and the local API address
      instead of theirs ([packages/host-service/src/env.ts L11–26](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/host-service/src/env.ts#L11-L26)).
- [x] **Local stub:** point the cloud tRPC client at an in-process router that implements only the
      procedures found in step 1. Every other procedure returns a clear "not available in Organon"
      error, and its UI entry point is hidden. This keeps most of the 242 calling files unchanged.
      The host service is a separate process that calls the API over HTTP (`SUPERSET_API_URL`), so
      the stub listens on a `localhost` port, inside the desktop main process, backed by the local
      SQLite database. No Docker, Postgres, Neon proxy or Redis: those only serve upstream's
      `apps/api`, which Organon does not run (D-07).
- Historical setup note: keep the stopped `organon-organon-dev` Docker stack while writing the stub, to compare its
      answers with the real API. Remove it with `.paradev/teardown.local.sh` once step 4 is done.

Done 2026-11-18 (D-15): the local account lives in `<app home>/local-identity.json` rather than
`packages/local-db`, because the renderer and the host service read the user and organization
from the API, not from that database. The answers were shaped on the reference API's real
responses, recorded before it was removed. Checked with the dev app over CDP, with no API and no
Docker running: the app opens signed in as the local user, and add project, workspace with
Claude, and diff all work; the only connection off the laptop was to Anthropic.

## Step 5 · Done when

- [x] Typecheck, lint and the specific tests of the touched packages pass. 2026-11-18: typecheck
      32 of 32 workspaces, biome, sherif, plugin and i18n checks clean; local-api tests 7 of 7.
- [x] The built app contains none of the hostnames from step 3 (grep the build output; licence text
      may mention them). 2026-11-18: `electron-vite build` output, 5,376 files, no upstream or
      Superset host, PostHog analytics or Sentry. The one `posthog.com` string is PostHog's own MCP
      server in the plugin catalog (`mcp.posthog.com/mcp`), a third-party integration.
- [x] A session of add project, create workspace, run Claude, view diff works while connections are
      watched (for example `lsof -i -nP` on the Organon processes), and no connection goes to a
      upstream host. 2026-11-18: dev build driven over CDP, and the packaged
      `Organon.app` used by the owner (project `chronicle-labs`). The production build drops the
      remote-debugging switch (`setup.ts`), so the owner clicked through it. No connection went to
      an address of an upstream host. The packaged app's Chromium network service did
      reach Google, Notion, Meta, Microsoft, GitHub, Cloudflare, Amazon and Fastly addresses,
      which matches the owner's use of the in-app browser; the main process and host service
      reached only Anthropic. Checked by IP and whois, not by hostname.
- [x] Organon and the official upstream app run at the same time without clashing. 2026-11-18: both ran
      together; ids `com.vikonexus.organon` and `com.superset.desktop`, schemes `organon` and
      `superset`, homes `~/.organon` and `~/.paradev` (Organon held no file under `~/.paradev`),
      separate ports; the official app's Claude Code hooks stayed byte-identical.
- [x] This file is ticked with dates and PR links; decisions are logged. No PR yet: the branch is
      pushed when the owner asks.

## Unknown until step 1

- How many of the 248 cloud procedures the kept features really call. The size of step 4, and so the
  effort of this phase, depends on it. **Answered 2026-11-18: 18**, plus the auth routes
  ([baseline](https://github.com/viko-nexus/organon/blob/6b27e444f8f5f43eeecf60add011abaa5ce25646/docs/research/phase-1-baseline.md)).
- Whether terminals or diffs need the streams or realtime services in local mode. **Answered
  2026-11-18: not for this journey**; the renderer made no request to the streams, relay or
  realtime servers. Whether the host service opened a socket to the local relay was not recorded.
