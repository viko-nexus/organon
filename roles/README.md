# Role agents

The five Claude Code roles of decision D-20 (Developer, Product, Business Analyst, Tester, Deployer)
are **agents** since 2026-12-16 ([D-98](../docs/product/decisions.md#d-98--2026-12-12--the-phase-4-roles-become-agents-in-phase-20),
[phase 20 step 6a](../docs/plan/phase-20-rust-agent-runtime.md#how)). Edit their Instructions and
Rules in Organon under Settings › Agents, and chat with one from a chat's title menu.

Design and trial log: [docs/plan/phase-04-role-agents.md](../docs/plan/phase-04-role-agents.md).

- Organon read each role's files once, when it turned the roles into agents. It no longer writes,
  updates or resets them, and an edit to the files does not reach the agent.
- The files stay where they were, so a role can still be started by hand in a terminal:

  ```sh
  claude --agent deployer --settings ~/.claude/roles/deployer.settings.json
  ```

  Started that way, the Deployer's "ask first" rules miss a command that the `rtk` hook rewrites
  ([finding of 2026-12-16](../docs/plan/phase-04-role-agents.md#finding-2026-12-16-ask-rules-hold-in-every-mode-unless-a-hook-rewrites-the-command)).
  For a merge or a deploy, use the Deployer in a chat.
