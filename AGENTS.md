# AGENTS.md — Organon

Organon is our own multi-agent coding workspace: a desktop app that runs several coding agents
(Claude Code first) side by side, each in its own git worktree, on this laptop. It began as a hard
fork of an MIT-licensed open-source project, whose copyright notice stays in `app/LICENSE.md`. It is
for our own use only and is never sold or distributed. The source repository is public since
2026-12-24 (D-113).

This file is the working procedure for every coding agent and for people. `CLAUDE.md` imports it.

**Current status (2026-12-31).** The installed Organon app runs the Rust front door in place.
[Phase 20](docs/plan/phase-20-rust-agent-runtime.md): every chat runs in the Rust host. Node's chat
runtime (`chat-runtime`, host-service `chat-v3`) was deleted in step 7-r7 and installed as
install-674 (D-128): Rust opens the chats Node made when their pane opens them and never hands a
chat back to Node. Pi and Gemini CLI run only in a terminal (D-107). [Phase 22](docs/plan/phase-22-overlay-pages-layout.md) is done: sidebar pages open
as a layer (D-115). [Phase 23](docs/plan/phase-23-shared-chat-module.md) is done: one shared chat
module with the VS Code look on every screen, installed as install-603. Step 7-r8 (install-680) removed
the Node hand-off code and the chat flags; `rust-chat-on` is no longer read. Phase 13 is done
(install-688, D-130): host-service is retired and the Rust host runs alone; `organon start` runs it
too. Phase 27 is done (install-700): upstream docs, host-service's runtime code, hidden cloud UI and
third-party plugins removed. Phase 28 is done (install-708, D-133): the pty daemon runs in Rust.
Phase 29 is done (install-716, D-134): viewer-github, system detection, attachments and automations
run in the host, with automation data in `host.db`. Phase 30 is done (install-732, D-135, D-136):
the bundled `organon` CLI is the Rust binary from `app-rs/crates/cli`; the TS CLI packages are gone.
Phase 32 is done (install-742, D-137): follow-ups of phases 28 to 30. Phase 33 is done
(install-754, D-138, D-139): v1 command terminals run in the Rust host, node-pty is gone, and resume
moves a chat's journal instead of copying it. Now: phase 34 (bug follow-ups) and the open live checks on the roadmap. Then
phase 31 (Codex through `codex app-server`) after the Codex quota returns on 2027-01-21. Phases are done as one package (D-129).

[Phase 19](docs/plan/phase-19-openbot-agents-and-fallback.md) shipped the Providers page and the
Agents page and chat panel. The five [terminal roles](roles/README.md) became agents, with
Instructions and Rules that hold in chats, in phase 20 step 6a. For open work, use the
[roadmap](docs/plan/phase-00-roadmap.md) and the [decision log](docs/product/decisions.md).

---

## Layout

| Path | What |
|---|---|
| `app/` | Application source: a Bun + Turborepo monorepo (Electron desktop, host service, CLI, packages). |
| `app/AGENTS.md`, `app/CLAUDE.md` | Code conventions for inside `app/`, inherited from upstream. |
| `app-rs/` | The in-place Rust host behind the front door: a Cargo workspace with the host in `crates/host` (D-78, D-95). |
| `docs/` | Plans, decisions, research, technical notes. Index: [docs/README.md](docs/README.md). The rebuild's docs are in `docs/app-rs/`. |

## Hard rules

1. **No Paradev servers.** Organon never calls a Paradev or Superset service: `*.paradev.com`,
   `*.superset.sh`, `superset-stream.fly.dev`, their PostHog or Sentry projects, or their GitHub
   release feed. Do not sign in to their cloud from a dev build. MIT covers their code; their
   services are covered by their own terms and are not ours to use.
2. **No Paradev or Superset branding** in anything a user sees or the OS sees: product name, logo,
   icons, window title, app id, URL protocol, home directory, and, since the hard fork (D-14), package
   names (`@organon/*`), identifiers, environment variables and comments as well.
3. **Keep the MIT notice.** `app/LICENSE.md` keeps its copyright line. Add ours next to it, never
   replace it.
4. **No secrets in git, nothing to upstream.** The repository is public (D-113): never commit a
   key, token, password, `.env` file, or personal data, and scan new history before pushing. Never
   push to the `upstream` remote and never open issues or PRs on paradevai/paradev from this work.
5. **Only Organon's own CI.** Upstream's workflows were removed in the hard fork. The owner
   authorized GitHub Actions on 2026-12-13 for the root [CLI bundle workflow](.github/workflows/cli-bundle.yml).
   If hosted runner quota blocks it, run the same check manually. Signing and installation stay local.
6. **Must run beside official Paradev.** The official app is installed on this laptop
   (`/Applications/Superset.app`, data in `~/.paradev`, its Claude Code hooks in
   `~/.claude/settings.json`). An Organon build must not share its app id, URL protocol, home
   directory or host-service port. Never read, copy or delete `~/.paradev`.
7. **Organon moves to a Rust host in place; no separate rebuild app** (D-78, which replaces the
   separate-app part of D-55 and D-57). The Rust host in `app-rs/` answers host-service's calls
   behind the front door (D-58, D-60), wave by wave, until host-service retires
   ([phase 13](docs/plan/phase-13-rust-host-cleanup.md)). The UI stays React + Vite TypeScript and
   the shell stays Electron. The agent runtime (`chat-runtime` and host-service's `chat-v3`) moves
   to the Rust host as well (D-95, [phase 20](docs/plan/phase-20-rust-agent-runtime.md)); only the
   agents' own ACP translators that ship as npm packages (Claude, Codex) stay Node processes,
   started and driven by the Rust host. New host and chat logic is written in `app-rs`. Rules 1
   to 6 apply to the Rust code as well. Analysis: [docs/app-rs/](docs/app-rs/README.md).

## Working in `app/`

- Follow upstream's code conventions from `app/AGENTS.md` (Bun, Biome, file layout, tests). Ignore
  its parts about their infrastructure, deploys, releases, CLA and PRs to their repo.
- Where `app/AGENTS.md` or `app/CLAUDE.md` conflicts with this file, this file wins.
- Run commands from `app/`. Run a specific test file or test name, not the whole suite.
- Run one typecheck at a time, in the package that changed. `apps/desktop`'s `tsc` peaks near
  5 GB; three in parallel hung the owner's 16 GB Mac on 2026-11-22.
  The same goes for `cargo test` and release builds: check swap and disk first, with no test app
  running ([build runbook](docs/tech/build.md#clean-checkout)).
- Organon is a hard fork (D-14): upstream changes are no longer merged. Upstream fixes worth having
  are read on the `upstream` remote and ported by hand.

## Task delivery checklist

This checklist applies to all coding agents. For review-only or discussion-only requests, stop at
findings or recommendations; do not change files or publish anything unless asked.

**One phase, one package (D-129).** A new phase starts with a code survey, and its step list is
written from that survey and then fixed. A finding made during the phase goes to the follow-up list
of the next phase, unless it blocks the phase or risks data; it does not become a new step. The
phase is built and installed once, at its end. A risky switch (a flag that touches chats or data)
may be installed on its own, but only when the step list named it from the start.

1. **Read first.** Check Git status. Read the [roadmap](docs/plan/phase-00-roadmap.md), the relevant
   phase in [plans](docs/plan/), the applicable [product decisions](docs/product/decisions.md), and
   the relevant guides from the [docs index](docs/README.md). Use the active destination phase for
   moved work. Preserve unrelated local changes and work on a short branch.
2. **Implement and verify.** Keep the change scoped. Run focused tests and checks for changed
   behavior, then review the diff. Use one independent review round when required by the phase or
   QA procedure. Record failures and anything not verified; fixture results are not installed-app
   evidence.
3. **Update docs.** Update the active phase and roadmap as needed. Tick completed tasks with the
   date and evidence link. After every E2E run, tick what it proved and record the result and
   evidence in the phase file and roadmap before the next step (D-129). Label moved, superseded, and archived items; leave unverified acceptance
   open. Record new decisions in the [decision log](docs/product/decisions.md).
4. **Review and merge.** Commit only the intended changes, push to `origin`, and open a PR to `main`
   with an assignee and label. Check review findings, CI and both PR fields, then merge. The owner
   gave standing authorization to merge, build and install (D-103); keep any role-specific approval
   gates.
5. **Clean up.** Free disk space: merged branches and worktrees, old installer bundles (keep the
   newest rollback and all logs), build caches and stale logs. Prove each item is safe first. Never
   delete chat or memory data, unpushed work, or LM Studio and its models.
6. **Build, install, and verify.** Build and verify a signed candidate from the merged revision using
   the [build runbook](docs/tech/build.md). Install only with the owner present, all chats idle, and
   a rollback bundle available. If a gate is not met, leave the installed app alone and say so.
   Verify the installed signature, bundle hashes, local API, and host; exercise the affected UI or
   CLI when required and record the result. Skip build and install for documentation-only changes.

## Git and pull requests

- `main` is our version. Work on short branches: `feat/<name>`, `fix/<name>`. Branch names, commits and code comments in English.
- Commit messages follow Conventional Commits (`feat:`, `fix:`, `docs:`, `chore:`).
- Every PR gets an assignee (the authenticated GitHub user) and at least one label from the repo's
  labels when it is opened.
- Remotes: `origin` = viko-nexus/organon, `upstream` = paradevai/paradev (fetch only, for reading
  upstream fixes).

## Docs

- When a task in a phase file is done, tick it and add the date and the commit or PR link.
- Every plan in `docs/plan/` is a phase file named `phase-NN-<name>.md` (two digits), numbered in
  development order. A new plan takes the next number, and [phase-00-roadmap.md](docs/plan/phase-00-roadmap.md)
  lists every phase with its status.
- Every decision goes into [docs/product/decisions.md](docs/product/decisions.md) with its date,
  reason and evidence link.
- Docs, file names and code are in English. Replies to the owner in chat are in Indonesian.
- Code references link to a file and line on GitHub at a fixed commit, never a bare file name.
