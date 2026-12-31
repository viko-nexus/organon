# Phase 30 · The `organon` CLI in Rust

**Status: planned (D-132). Survey again at the start; the step list below is a draft.**

Survey 2027-01-01 (main `b1eec183f1`): `app/packages/cli` is about 19K lines, a Bun-compiled
binary. Three transports: host tRPC (manifest endpoint and token), the loopback "cloud" API answered
by Electron main's local-api, and local work (git, files, self-update, terminal attach over WS,
CDP proxy, direct `local.db` writes for settings). No Rust CLI exists yet.

Draft steps: freeze `organon schema` and `--json` outputs as golden fixtures; Rust skeleton with
a byte-identical `schema`; manifest, host target, relay and auth, `start`/`stop`/`status`; the
host-only commands; the local-api commands (after phase 29 moved them); local work (attach, CDP
proxy, worktrees, update, ssh hosts, login); plugins; switch the bundles and retire `@organon/cli`.
Owner decision needed: drop or hide cloud commands that no local service answers.

Risks: agents and skills parse `organon schema` and `--json`; TTY raw mode; self-update of a
running binary; CLI strings use Lingui.
