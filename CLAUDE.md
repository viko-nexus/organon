# CLAUDE.md — Organon

The working procedure for this project lives in `AGENTS.md`, shared with every other coding agent.
It is imported here in full and is binding.

@AGENTS.md

## Notes for Claude Code

- Reply in Indonesian, keep code, identifiers, file names and docs in English, and back every claim
  with command output or a source link.
- Finish a phase as one package (D-129): survey the code first, fix the step list, put new findings
  in the next phase's follow-up list, and build and install once at the end. After each E2E run,
  tick the phase file and roadmap with the result and evidence.
- Code inside `app/` also comes with upstream's `app/CLAUDE.md`. Where it conflicts with
  `AGENTS.md`, `AGENTS.md` wins.
- Do not use the Playwright MCP unless the user asks for testing or a browser-only error shows up.
- Host and chat logic goes to the Rust host in `app-rs/` (hard rule 7, D-95): the agent runtime
  moves there in [phase 20](docs/plan/phase-20-rust-agent-runtime.md). For changes that cross the
  front door, keep the existing `/chat-v3` contract and test both Rust routing and Node fallback.
  Build Rust with `~/.rustup/toolchains/stable-aarch64-apple-darwin/bin`
  on `PATH` (cargo is not on the default `PATH`), one build at a time.
- The official upstream app on this laptop (hard rule 6 in `AGENTS.md`) installs its own hooks into `~/.claude/settings.json`
  (`notify.sh`, `artifact-guard.sh`). Leave them alone unless the owner asks.
