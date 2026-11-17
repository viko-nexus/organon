# Organon

Organon is our own multi-agent coding workspace: a desktop app that runs several coding agents
(Claude Code first) side by side, each in its own git worktree, entirely on this laptop.

It starts as a private copy of [Paradev](https://github.com/paradevai/paradev) (MIT, formerly
Superset), with every connection to Paradev's servers removed. It is for our own use and is not sold
or distributed.

The name comes from Aristotle's *Organon*, "the instrument": the collected works on logic
([SEP: Aristotle's Logic](https://plato.stanford.edu/entries/aristotle-logic/)). See
[docs/product/naming.md](docs/product/naming.md).

## Layout

| Path | What |
|---|---|
| `app/` | Application source: the upstream Paradev monorepo. |
| `docs/` | Plans, decisions, research, technical notes. Start at [docs/README.md](docs/README.md). |
| `AGENTS.md` | Working procedure for every coding agent and for people. |
| `CLAUDE.md` | Claude Code entry point; imports `AGENTS.md`. |

## Status

- **Phase 0, done 2026-11-17:** private repo created from upstream `main` with full history, code
  moved into `app/`, GitHub Actions disabled.
- **Phase 1, next:** rename the product and cut every connection to Paradev servers.
  [Task list](docs/plan/phase-1-rename-and-disconnect.md).

Full roadmap: [docs/plan/roadmap.md](docs/plan/roadmap.md).

## License

The code in `app/` is MIT-licensed by its upstream authors; the notice is kept in
[app/LICENSE.md](app/LICENSE.md).
