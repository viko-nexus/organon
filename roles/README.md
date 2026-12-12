# Role agents

Five Claude Code roles started from Organon as custom agents (decision D-20): Developer, Product,
Business Analyst (`analyst`), Tester, Deployer. Design, rules and trial log:
[docs/plan/phase-04-role-agents.md](../docs/plan/phase-04-role-agents.md).

Since 2026-11-19 (decision D-21) Organon ships the roles itself; this folder no longer holds them.
The [Agents page and chat panel](https://github.com/viko-nexus/organon/pull/273) do not replace
these terminal roles yet. [D-98](../docs/product/decisions.md#d-98--2026-12-12--the-phase-4-roles-become-agents-in-phase-20)
moves their Instructions and Rules, including the Deployer approval gate, in
[phase 20 step 6a](../docs/plan/phase-20-rust-agent-runtime.md#how). Until then keep the role files,
permissions and launch behavior as they are.

| What | Where |
|---|---|
| Defaults: persona, skills, memory scope, permission rules | [role-defaults.ts](https://github.com/viko-nexus/organon/blob/7d345962b/app/packages/host-service/src/terminal-agents/claude-roles/role-defaults.ts#L24) |
| Installed agent file, run with `claude --agent <role>` | `~/.claude/agents/<role>.md` |
| Installed permission rules, loaded with `--settings` | `~/.claude/roles/<role>.settings.json` |

- Organon writes a role's files when they are missing, each time it starts. It never replaces a file
  you changed.
- Edit a role in Organon: Settings › Agent commands › Claude › the role. The page has Persona,
  Skills, Memory, Save, and **Reset to default**, which puts back the agent file and its permission
  rules.
- A project can still override a role with its own `.claude/agents/<role>.md`.
