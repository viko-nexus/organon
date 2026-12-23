# Organon

Organon is our own multi-agent coding workspace: a desktop app that runs several coding agents
(Claude Code first) side by side, each in its own git worktree, entirely on this laptop. It is a
personal project: the source is public to read and learn from, but it is not sold, and no builds
are published.

The name comes from Aristotle's *Organon*, "the instrument": the collected works on logic
([SEP: Aristotle's Logic](https://plato.stanford.edu/entries/aristotle-logic/)). See
[docs/product/naming.md](docs/product/naming.md).

## Demo

![Organon demo: five agents, each in its own git worktree](docs/media/organon-demo.gif)

48-second video: [docs/media/organon-demo.mp4](docs/media/organon-demo.mp4). Its source, made
with [HyperFrames](https://hyperframes.heygen.com), is in [docs/media/demo-video/](docs/media/demo-video/).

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
| `app-rs/` | The Rust host behind the front door, replacing the Node host service step by step. |
| `docs/` | Plans, decisions and technical notes. Start at [docs/README.md](docs/README.md). |
| `AGENTS.md` | Working procedure for every coding agent and for people. |
| `CLAUDE.md` | Claude Code entry point; imports `AGENTS.md`. |

## Status

The installed app runs the Rust host in place behind the front door, and the agent runtime is
moving from Node to Rust ([phase 20](docs/plan/phase-20-rust-agent-runtime.md)). Every phase and
its status is in [docs/plan/phase-00-roadmap.md](docs/plan/phase-00-roadmap.md). Decisions, with
their reasons and evidence, are logged in [docs/product/decisions.md](docs/product/decisions.md).

## Run it

Requirements: macOS, [Bun](https://bun.sh) (version in `app/.bun-version`), and a Rust
toolchain for `app-rs/`. No database, Docker or account is needed.

```sh
cd app
bun install
./.organon/setup.local.sh   # once per checkout: writes .env, picks ports
bun run dev:desktop
```

Details, ports and the dev data folder: [docs/tech/dev-run.md](docs/tech/dev-run.md). Signed
builds: [docs/tech/build.md](docs/tech/build.md).

## Secrets

The repository holds no keys, tokens or passwords. Provider keys, mail passwords and sign-ins are
stored at run time in the macOS Keychain or in the local data folder, never in git. `.env` files
are ignored; only `app/.env.example` is tracked. Values that look like keys in tests are fake
fixtures.

## License

Organon began as a hard fork of an MIT-licensed open-source project. The code in `app/` keeps that
license; the original copyright notice is in [app/LICENSE.md](app/LICENSE.md), next to ours.
