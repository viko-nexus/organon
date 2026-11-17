# AGENTS.md — Organon

Organon is our own multi-agent coding workspace: a desktop app that runs several coding agents
(Claude Code first) side by side, each in its own git worktree, on this laptop. It starts as a
private copy of [Paradev](https://github.com/paradevai/paradev) (MIT, formerly Superset). It is for
our own use only and is never sold or distributed.

This file is the working procedure for every coding agent and for people. `CLAUDE.md` imports it.

**Status (2026-11-17): phase 0 done.** Private repo
[viko-nexus/organon](https://github.com/viko-nexus/organon) created from upstream `main` with full
history; the upstream code now lives in `app/`.

**Current phase: 1, rename the product and cut every connection to Paradev servers.** The task list
is [docs/plan/phase-1-rename-and-disconnect.md](docs/plan/phase-1-rename-and-disconnect.md). The
roadmap is [docs/plan/roadmap.md](docs/plan/roadmap.md), decisions are logged in
[docs/product/decisions.md](docs/product/decisions.md), and the research behind them is
[docs/research/paradev-analysis.md](docs/research/paradev-analysis.md).

---

## Layout

| Path | What |
|---|---|
| `app/` | Application source: the upstream Paradev monorepo (Electron desktop, host service, CLI, packages). Bun + Turborepo. |
| `app/AGENTS.md`, `app/CLAUDE.md` | Upstream's own rules for code inside `app/`. |
| `app/.github/` | Upstream CI and release workflows. **Inert** (see rule 5). |
| `docs/` | Plans, decisions, research, technical notes. Index: [docs/README.md](docs/README.md). |

## Hard rules

1. **No Paradev servers.** Organon never calls a Paradev or Superset service: `*.paradev.com`,
   `*.superset.sh`, `superset-stream.fly.dev`, their PostHog or Sentry projects, or their GitHub
   release feed. Do not sign in to their cloud from a dev build. MIT covers their code; their
   services are covered by their own terms and are not ours to use.
2. **No Paradev or Superset branding** in anything a user sees or the OS sees: product name, logo,
   icons, window title, app id, URL protocol, home directory. Internal package names (`@superset/*`)
   stay for now (decision D-10).
3. **Keep the MIT notice.** `app/LICENSE.md` keeps its copyright line. Add ours next to it, never
   replace it.
4. **Private stays private.** Never push to the `upstream` remote, never open issues or PRs on
   paradevai/paradev from this work, never make the repo public.
5. **GitHub Actions are disabled on the repo.** Upstream workflows sit in `app/.github/workflows/`,
   where GitHub does not run them. Do not move them to the root. Our own CI, when we want it, goes in
   a root `.github/workflows/`, and Actions are re-enabled only after the owner says yes.
6. **Must run beside official Paradev.** The official app is installed on this laptop
   (`/Applications/Superset.app`, data in `~/.paradev`, its Claude Code hooks in
   `~/.claude/settings.json`). An Organon build must not share its app id, URL protocol, home
   directory or host-service port. Never read, copy or delete `~/.paradev`.
7. **TypeScript, no Rust rewrite** (decision D-06).

## Working in `app/`

- Follow upstream's code conventions from `app/AGENTS.md` (Bun, Biome, file layout, tests). Ignore
  its parts about their infrastructure, deploys, releases, CLA and PRs to their repo.
- Where `app/AGENTS.md` or `app/CLAUDE.md` conflicts with this file, this file wins.
- Run commands from `app/`. Run a specific test file or test name, not the whole suite.
- Keep our changes at the edges (local auth, local server stub, scheduler, rename config) so upstream
  syncs stay small. How to sync: [docs/tech/upstream-sync.md](docs/tech/upstream-sync.md).

## Git and pull requests

- `main` is our version. Work on short branches: `feat/<name>`, `fix/<name>`,
  `sync/upstream-<YYYY-MM-DD>`. Branch names, commits and code comments in English.
- Commit messages follow Conventional Commits (`feat:`, `fix:`, `docs:`, `chore:`).
- Every PR gets an assignee (the authenticated GitHub user) and at least one label from the repo's
  labels when it is opened.
- Remotes: `origin` = viko-nexus/organon, `upstream` = paradevai/paradev (fetch only).

## Docs

- When a task in a phase file is done, tick it and add the date and the commit or PR link.
- Every decision goes into [docs/product/decisions.md](docs/product/decisions.md) with its date,
  reason and evidence link.
- Docs, file names and code are in English. Replies to the owner in chat are in Indonesian.
- Code references link to a file and line on GitHub at a fixed commit, never a bare file name.
