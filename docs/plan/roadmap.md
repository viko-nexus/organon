# Roadmap

Organon is for our own use. Each phase must leave a working app. A later phase starts only after the
owner has used the earlier one and still wants the next.

## Phase 0 · Repository (done 2026-11-17)

- [x] Private repo [viko-nexus/organon](https://github.com/viko-nexus/organon), GitHub Actions
      disabled before the first push.
- [x] Upstream `main` copied with full history (head `0f39bae`), code moved into `app/`.
- [x] `AGENTS.md`, `CLAUDE.md`, docs with the plan, decisions, naming and research.

## Phase 1 · Rename and disconnect (done 2026-11-18)

Organon builds with its own name and identity, runs beside the official upstream app, and makes no
request to any upstream server. Core works: add a local project, create a workspace,
run Claude Code in it, review the diff.

Task list: [phase-1-rename-and-disconnect.md](phase-1-rename-and-disconnect.md).

## Project folders (done 2026-11-18)

Group projects in the sidebar by the folder that holds their repository, so `~/Projects/doa-sas/*`
shows under `doa-sas` (decision D-16). Folders collapse, a project can be moved by hand, and the
grouping is kept in local SQLite.

Opening a folder that holds repositories, such as `~/Projects/doa-sas`, offers to import each one
as a project instead of running `git init` on the folder (decision D-17, done 2026-11-18).

## Phase 2 · Local automations

Scheduled agent runs without their cloud. Task list:
[phase-2-local-automations.md](phase-2-local-automations.md). **Done 2026-11-18** on
`feat/local-automations`, [#4](https://github.com/viko-nexus/organon/pull/4) (decision D-18): schedule triggers only, run by the app's
main process; event triggers stay out.

- Schedules stored in local SQLite, parsed with the existing rrule code
  ([packages/shared/src/rrule.ts](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/shared/src/rrule.ts)).
- A scheduler in the app (main process or host service) creates a workspace and starts the agent
  when a run is due. Runs and their results are kept in SQLite.
- The laptop must be on. A run missed while it slept is shown, not silently dropped.
- GitHub or Slack triggers need a public address; at first they are skipped or replaced by polling
  with `gh`.

## Phase 3 · Remote access

Use the laptop's Organon from another computer without their relay (decision D-19). Task list:
[phase-3-remote-access.md](phase-3-remote-access.md).

- macOS Screen Sharing over a private network: Cloudflare Mesh by default, Tailscale as the other
  choice, picked in Organon's settings. Nothing is opened to the Internet.
- Organon's settings show whether this Mac is reachable and can keep it awake while plugged in.
- Later, only if Screen Sharing is not enough: a desktop Organon on another machine connects to the
  laptop's host service directly, through Cloudflare Tunnel locked with Cloudflare Access.
- Phone: not through Organon (the official iPhone app is tied to their servers). Use Claude Code
  Remote Control instead.

## Phase 4 · Role agents

Agents with their own role, tools and skills: developer, tester, deployer, analyst, product.

1. Without code changes first: role files started as `claude --agent <role>` with per-role
   permission rules, registered as custom agents in Settings → Agents (decision D-20). All five
   roles are tried on real work for a week; the Deployer stops for the owner's yes and runs a
   security check before merge. Task list: [phase-4-role-agents.md](phase-4-role-agents.md).
2. Then, only if step 1 proves useful:
   - Handoff pipeline: developer finishes, tester starts on the same branch, then deployer; state
     stored in SQLite so it survives restarts.
   - Roles as a first-class choice when creating a workspace, with a role label in the sidebar.
   - Approval gate: the deployer stops and waits for the owner's yes before any merge or deploy.
   - A board showing who works on what and what is stuck.

## Not planned

- Migrating Organon to Rust in place (D-06). A separate Rust + TypeScript rebuild beside it is
  allowed (D-55); its analysis is [research/rust-rebuild-analysis.md](../research/rust-rebuild-analysis.md).
- Our own iPhone app.
- Cloud workspaces, pages, channels, billing, leaderboard.
- Selling or publishing Organon. If that ever changes, rename first (decision D-05).
