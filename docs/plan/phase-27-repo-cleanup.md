# Phase 27 · Repo cleanup: remove dead code and stale docs

**Status: approved 2026-12-31, in progress.**

## Request

On 2026-12-31, after phase 13 retired host-service, the owner asked to check what was still
unverified, including `app/docs`, which "seems no longer valid", and to remove dead code; build and
install if needed: "coba cek dulu yg belum di cek termasuk app/docs itu sptnya ga berlaku lagi.
lalu buang kode mati. kl perlu build dan install".

The two top folders stay: `app/` (TypeScript, Bun and Turborepo) and `app-rs/` (Rust, Cargo). A
rename would touch CI, the desktop's Vite helpers, the installer and the docs for a cosmetic gain.

## Survey (2026-12-31, main `0807b48923`)

Read-only; `git grep`, `git log` and an import-reachability script. No build, `tsc` or `knip`.

- `app/docs` (57 files): 5 are linked from `app/AGENTS.md`. Upstream-only docs (billing, cloud
  sandboxes, cloud V2 design, Linux, host updates, the deleted mastra chat, Pages, screenshots,
  verification notes) are dead. `agent-tooling.md` and `environment-variables.md` are valid but
  still name host-service.
- Other upstream leftovers: `app/plans` (117 files), `apps/desktop/plans` (64), `apps/desktop/docs`
  (23), `apps/desktop/RELEASE.md`, `app/design`, `app/TODO.md`, `app/signatures` (upstream CLA),
  `app/scripts/release*` (upstream's release toolchain; its workflows are gone), `scripts/billing`,
  the root `release*`, `check:versions` and `db:*` scripts, and the cloud skills and commands in
  `.agents/`.
- host-service: 66 stray `undefined/worktrees/*/README.md` files, 265 test files plus `test/` and
  `scripts/` (about 55 tests point at the moved `drizzle` folder), 40 source files no import
  reaches, and exports nobody uses (`./db`, `./git`, `./tunnel`, `./host-worker`,
  `./terminal-env`, `./attachments`, `./router` for the removed mobile app). `host-client` has no
  importer.
- Desktop UI hidden since 2026-11-22 (`CLOUD_ACCOUNT_SECTIONS`) but still in the tree: the billing,
  members, teams, organization, API keys, mobile, integrations, connections and agent-accounts
  settings, the paywall, the leaderboard, create-organization, Organon Anywhere, the payment card
  and desktop notices.
- 25 third-party plugins under `app/plugins`: the local API answers `plugins.list` with `[]`.
  `plugins/organon` stays (the desktop build copies it).
- The cloud packages (`trpc`, `db`, `auth`, `email`, `agent-harness`, `cloud-client`, about 1,160
  files) are still imported, mostly for types; the renderer names 91 cloud procedures and the local
  API answers 19. No path reaches an upstream host. Replacing them is a larger change.
- Kept: `LICENSE.md` (hard rule 3), `THIRD_PARTY_NOTICES.md`, `README.md`, `tooling/`, `patches/`,
  `plugins/organon`, the automations (local, D-18), `pty-daemon` (the Rust host starts it), and the
  live skills (cdp-verification, decide, redesign, organon-settings, ticket-format).

## Steps (fixed 2026-12-31, D-129)

- [x] 27-1 · Docs and upstream leftovers. Delete the dead `app/docs` files, the plans, design,
  TODO, signatures, release and billing scripts and their `package.json` scripts, and the cloud
  skills and commands. Fix the links in `app/AGENTS.md` and `apps/desktop/AGENTS.md`, and the
  host-service text in the kept docs. Checks: no dead link (`git grep`), lint.
  Done 2026-12-31 ([#698](https://github.com/viko-nexus/organon/pull/698)): 294 files deleted, CI green.
- [x] 27-2 · host-service becomes a types package. Delete the stray files, its tests, `test/`,
  `scripts/`, the unreachable source files and unused exports, the `build:types` machinery, and
  `host-client`. Checks: `tsc` in host-service, desktop, cli and workspace-client (one at a time),
  the desktop compile. Done 2026-12-31 ([#697](https://github.com/viko-nexus/organon/pull/697)): −79K lines, all `tsc` clean, 4
  focused test files 32 pass; QA2 S-1 fixed (`build-dist` finds `node-pty` in pty-daemon). The
  desktop compile runs in the install build.
- [x] 27-3 · Hidden cloud-only desktop UI. Delete the hidden settings sections and the paywall,
  leaderboard, Organon Anywhere, payment card and desktop notices. Checks: desktop `tsc`, the
  focused tests that remain, `check:i18n`. Done 2026-12-31 ([#699](https://github.com/viko-nexus/organon/pull/699)): desktop `tsc`
  exit 0, 6 focused test files 42 pass, `check:i18n` 0 missing. Organon Anywhere was restored
  after QA2 S-1 (it looked visible); the E2E then showed it never renders (see follow-ups).
- [x] 27-4 · Third-party plugins. Delete them and regenerate the plugin manifests. Checks:
  `check:plugins`, the managed-skills tests. Done 2026-12-31 ([#700](https://github.com/viko-nexus/organon/pull/700)): 25 plugins
  deleted, `check:plugins` OK, 881 tests pass. No plugin is installed on this Mac and the MCP
  ledger is empty, so the boot-time MCP sync changes no agent config.
- [x] E2E on the dev app, one run: Settings and its sections, the sidebar, a chat, a terminal,
  automations list, the organon plugin still provisioned, `organon` CLI basics. Run 2026-12-31 on
  main 814d852b2a: 8 of 9 checks pass (boot, Settings, terminal, fake-agent chat, automations,
  Plugins page and organon skills provisioned, CLI, release notes and updates pill). Check 3
  fails: the Organon Anywhere button never renders, because `NavigationRail` mounts only behind a
  feature flag that is always false; this predates the phase (follow-up). Evidence is local in
  `~/.organon/evidence/phase27-e2e/` (not pushed: screenshots of a dev window).
- [x] Install: one build and install at the end. Rollback: install-688. Done 2026-12-31 23:35:
  install-700 (merge `57d5f79f0a`) installed and verified: signature, bundle hash, local API, chats
  and profile migration PASS; no host-service process; `/next/stats` 117 Rust calls, 0 fallback.
  Rollback copy: `install-700/Organon-prev.app`.

## Not in this phase (next phase follow-ups)

- Replace the cloud packages (`trpc`, `db`, `auth`, `email`, `agent-harness`, `cloud-client`):
  type the desktop's cloud clients against a router the local API exports, after a survey of the
  CLI's cloud commands. High risk; its own phase.
- Rename the Electron main `host-service-*` files, which now start the Rust host.
- Unverified in the survey: whether the v1 `terminal-host` daemon and settings/hosts are
  reachable, whether `agent-session-handoff` still ships, and a sweep of Rust `pub` items with no
  caller.
- `PLUGIN_CATALOG` and `ORGANON_HOSTED_PLUGINS` in `packages/shared/src/plugins/index.ts` still list
  third-party MCP servers (linear, github, figma, playwright and others). Kept in 27-4 because
  removing an entry makes the MCP reconciler reap a server a user installed; remove them with the
  cloud packages, after checking installed plugins.
- Organon Anywhere is unreachable: `NavigationRail` mounts only when `useOrganonShell()` is true,
  and the flag is always false, so the button, its panel and the Behavior toggle do nothing.
  Remove them, or render the `footer` variant in `DashboardSidebar`.
- The organization menu still shows a "PRO" plan badge (`OrganizationDropdown.tsx`, `useCurrentPlan`).
- The chat turn-failure "agent settings" button opens Account; Agents or Providers would help.
- Leftover desktop-notice code with no desktop consumer: `packages/shared` `desktop-notices`
  and `packages/db` `seed-desktop-notices.ts`.
- The no-organization screen ("could not load your local organization") is not translated.
- `@hookform/resolvers` is no longer imported by desktop; drop it with a lockfile update.
- The Anywhere settings-search text still names Mobile and Cloud.
- 94 "superset" mentions remain in `app/` and `app-rs/` code: keep the ones that guard against
  the official app (hard rule 6), remove branding (hard rule 2).
- The default marketplace repo expects `.agent-marketplace.json` at the repo root; it is in `app/`.
- 4 i18n hardcoded-string ratchet tests fail on main (usage, v2-workspace, components, chat-ui).
- The R6 follow-up to port `provisionAgentIntegrations`: its TypeScript reference was deleted in
  27-2; it is at commit 47bd85f171 (`packages/host-service/src/runtime/agent-provisioning.ts`).
- `organon automations create` fails with "No procedure found on path host.list" (phase 13
  follow-up).
