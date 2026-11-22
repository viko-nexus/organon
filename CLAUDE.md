# CLAUDE.md — Organon

The working procedure for this project lives in `AGENTS.md`, shared with every other coding agent.
It is imported here in full and is binding.

@AGENTS.md

## Notes for Claude Code

- Reply in Indonesian, keep code, identifiers, file names and docs in English, and back every claim
  with command output or a source link.
- Code inside `app/` also comes with upstream's `app/CLAUDE.md`. Where it conflicts with
  `AGENTS.md`, `AGENTS.md` wins.
- Do not use the Playwright MCP unless the user asks for testing or a browser-only error shows up.
- The official upstream app on this laptop (hard rule 6 in `AGENTS.md`) installs its own hooks into `~/.claude/settings.json`
  (`notify.sh`, `artifact-guard.sh`). Leave them alone unless the owner asks.
