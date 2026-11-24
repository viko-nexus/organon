# Organon

Organon is our own multi-agent coding workspace: a desktop app that runs several coding agents
(Claude Code first) side by side, each in its own git worktree, entirely on this laptop. It is for
our own use and is not sold or distributed.

The name comes from Aristotle's *Organon*, "the instrument": the collected works on logic
([SEP: Aristotle's Logic](https://plato.stanford.edu/entries/aristotle-logic/)). See
[docs/product/naming.md](docs/product/naming.md).

## What it does

- **Workspaces and agents:** projects, git worktrees, terminals and chat sessions with Claude Code,
  Codex, Antigravity and other agent CLIs, side by side.
- **Automations:** local scheduled runs of agents.
- **Usage:** each agent's subscription quota, with rings in the sidebar.
- **Mail and Messages:** IMAP/SMTP mail and WhatsApp, Telegram and Google Chat, beside the work.
  Links from them open in Organon as tabs.
- **Servers:** agentless health of our VPSes over our own SSH: CPU, RAM, disk, Docker containers,
  web servers, alerts, a terminal and an AI chat beside each server.
- **Remote access:** reach this Mac from a second device.

## Layout

| Path | What |
|---|---|
| `app/` | Application source: a Bun + Turborepo monorepo (Electron desktop, host service, CLI, packages). |
| `docs/` | Plans, decisions and technical notes. Start at [docs/README.md](docs/README.md). |
| `AGENTS.md` | Working procedure for every coding agent and for people. |
| `CLAUDE.md` | Claude Code entry point; imports `AGENTS.md`. |

## Status

Phases 1 to 3 are done and phase 4 (role agents) is in trial; see
[docs/plan/phase-00-roadmap.md](docs/plan/phase-00-roadmap.md). Decisions, with their reasons and evidence, are logged
in [docs/product/decisions.md](docs/product/decisions.md).

## License

Organon began as a hard fork of an MIT-licensed open-source project. The code in `app/` keeps that
license; the original copyright notice is in [app/LICENSE.md](app/LICENSE.md), next to ours.
