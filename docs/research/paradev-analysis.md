# Paradev analysis (2026-11-17)

What we learned about Paradev before copying it. Code links point at upstream commit `0f39bae`
unless noted; in this repo the same files are under `app/`.

## What Paradev is

A desktop app (formerly "Superset") that runs many coding agents at once (Claude Code, Codex, Gemini
CLI and others). Each task gets its own git worktree and branch, so several agents work in parallel
without stepping on each other. It bundles terminals, diff review, PR handling and a browser pane.
It is not an AI: the agents use our own subscriptions.

- Monorepo: 13 apps (desktop, mobile, api, relay, realtime, agent-worker, …) and 33 packages,
  TypeScript, Bun, Electron.
- Very active: about 5,392 PRs merged since the repo was created on 2025-10-21, roughly 13 a day.
  Repo size about 1 GB; 3,905 branches, 365 tags, 5,693 commits on `main` at `0f39bae`.
- Many open stability issues, for example remote hosts going offline every 15–30 minutes
  ([#9558](https://github.com/paradevai/paradev/issues/9558)) and Claude agents stuck in "starting"
  ([#9724](https://github.com/paradevai/paradev/issues/9724)).

## Account and telemetry

- The official app (2.0.9) is installed on this laptop with a sign-in token at
  `~/.paradev/auth-token.enc`, so our account exists in their database. Which email and provider
  was used is unknown (the token is encrypted and was not opened).
- After sign-in the app sends user id, email and name to PostHog
  ([PostHogUserIdentifier.tsx L18–20 @8c06e97](https://github.com/paradevai/paradev/blob/8c06e97b5d61017bf061434a111c3bc0033377f4/apps/desktop/src/renderer/components/PostHogUserIdentifier/PostHogUserIdentifier.tsx#L18-L20)),
  and crash reports go to Sentry.
- Account deletion is by email to their support ([docs](https://docs.paradev.com/llms-full.txt)).

## Where the Pro features run

Both features we want are driven by their cloud, not by the laptop:

- **Automations:** schedules are stored and evaluated on their API using Upstash QStash
  ([apps/api/src/app/api/automations/evaluate/route.ts L17–28](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/api/src/app/api/automations/evaluate/route.ts#L17-L28)),
  then dispatched to the laptop through the relay. If the laptop is offline the run fails
  ([docs](https://docs.paradev.com/troubleshooting#automation-run-failed-while-the-device-was-offline)).
  The Pro check is on the server
  ([packages/trpc/src/router/automation/automation.ts L113–124](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/trpc/src/router/automation/automation.ts#L113-L124)).
- **Remote access:** goes through their relay, a Cloudflare Worker with a Durable Object
  ([apps/relay/wrangler.jsonc](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/relay/wrangler.jsonc)),
  which verifies the sign-in token against their API
  ([apps/relay/src/index.ts L110](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/relay/src/index.ts#L110)).
- The official iPhone app signs in to their servers, so phone access is not available to a
  disconnected build.

## What is already local

- Core data lives in SQLite on the laptop: projects, workspaces, worktrees, terminal sessions,
  tasks, users, organizations, agent configs
  ([packages/local-db](https://github.com/paradevai/paradev/tree/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/local-db)).
  On this laptop the file is `~/.paradev/local.db`.
- The host service on the laptop (port 4879) protects itself with its own pre-shared key, not with
  their servers ([packages/host-service/src/serve.ts L122](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/host-service/src/serve.ts#L122)).
- A recurrence-rule parser already exists for schedules
  ([packages/shared/src/rrule.ts](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/shared/src/rrule.ts)).

## What ties the desktop to their cloud

- **Sign-in:** without a session the app redirects to `/sign-in`
  ([apps/desktop/src/renderer/routes/_authenticated/layout.tsx L77–103](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/src/renderer/routes/_authenticated/layout.tsx#L77-L103)).
- **Host service** requires an organization id, an auth token and the API URL
  ([packages/host-service/src/env.ts L11–26](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/host-service/src/env.ts#L11-L26)).
- **Cloud calls:** the desktop renderer calls 248 distinct cloud tRPC procedures from 242 of its
  5,195 files. Most serve features we do not need (cloud workspaces, pages, channels, billing,
  leaderboard).
- **Default service URLs** are hard-coded in
  [apps/desktop/src/main/env.main.ts L21–32](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/src/main/env.main.ts#L21-L32):
  API, web app, streams, relay, realtime, PostHog, Sentry.
- **Auto-update** pulls releases from their GitHub
  ([apps/desktop/src/main/lib/auto-updater.ts L83–84](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/apps/desktop/src/main/lib/auto-updater.ts#L83-L84)).

## Terms

MIT covers the code. Their services are covered by [paradev.com/terms](https://paradev.com/terms):
fees must be paid, unauthorised access is forbidden, and accounts can be terminated. A modified
client that unlocks Pro against their servers would breach those terms. That is why Organon uses no
Paradev server at all (decision D-07). For reference, Pro costs $16 per user per month billed
yearly or $20 monthly ([pricing](https://paradev.com/pricing)).

## Multi-agent roles

Possible today without code changes, not yet tested together:

- Paradev custom agents in Settings → Agents (label, icon, command, prompt arguments)
  ([docs](https://docs.paradev.com/agent-integration#agent-settings)).
- Claude Code role files in `.claude/agents/<role>.md` with their own tools, model, skills and
  permissions, started with `claude --agent <role>`
  ([docs](https://code.claude.com/docs/en/sub-agents)).
- The `superset:orchestrate` skill can fan work out to several agents, but its completion markers
  are "not durable Paradev events": the state is lost if the coordinator stops.
- Claude Code agent teams exist but are experimental and off by default
  ([docs](https://code.claude.com/docs/en/agent-teams)).

## Alternatives that need no fork

- Phone or browser control of a laptop session: Claude Code Remote Control
  ([docs](https://code.claude.com/docs/en/remote-control)).
- Scheduled runs: macOS launchd calling `claude -p "…"`.

## Security notes

- Worktrees are not sandboxes. Every agent runs as the same user on the same laptop and can read
  other projects' files and `.env` files.
- Remote access to the main laptop exposes files, terminals and agents. Any remote path must sit
  behind Cloudflare Access, not only the host service's own key.
- The official app adds hooks to `~/.claude/settings.json` (`notify.sh`, `artifact-guard.sh`).
