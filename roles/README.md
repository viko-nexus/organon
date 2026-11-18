# Role agents

Five Claude Code roles started from Organon as custom agents (decision D-20): Developer, Product,
Business Analyst (`analyst`), Tester, Deployer. Design, rules and trial log:
[docs/plan/phase-4-role-agents.md](../docs/plan/phase-4-role-agents.md).

| Path | What |
|---|---|
| `agents/<role>.md` | The role's agent file, run with `claude --agent <role>`. |
| `settings/<role>.settings.json` | The role's permission rules, loaded with `--settings`. |
| `install.sh` | Copies both into `~/.claude/agents/` and `~/.claude/roles/`. |

Edit the files here, then run `roles/install.sh`. A project can override a role with its own
`.claude/agents/<role>.md`.
