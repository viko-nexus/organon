# Plugins

Organon ships one plugin of its own, `organon`, in `plugins/organon/`: a `plugin.json` manifest,
`skills/*/SKILL.md` and `commands/`. It teaches agents to use Organon and its `organon` CLI. The
plugin ships no code.

## How it reaches an agent

1. The desktop build copies `plugins/organon` into the app as `main/templates/plugin`
   ([vite/helpers.ts L58-L65](https://github.com/viko-nexus/organon/blob/9b16019a11b78dd9a6316f02f6b8d92b9afc78af/app/apps/desktop/vite/helpers.ts#L58-L65)).
   `getBundledPluginDir` in `@organon/agent-setup` finds that copy, or the repository folder in
   development.
2. `createManagedSkills` runs at boot from agent setup
   ([agent-setup.ts L250-L254](https://github.com/viko-nexus/organon/blob/9b16019a11b78dd9a6316f02f6b8d92b9afc78af/app/packages/agent-setup/src/agent-setup.ts#L250-L254))
   and again after a skill change in the desktop
   ([plugin-installs.ts L311-L317](https://github.com/viko-nexus/organon/blob/9b16019a11b78dd9a6316f02f6b8d92b9afc78af/app/apps/desktop/src/main/lib/plugin-installs.ts#L311-L317)).
   It writes the skills to `~/.agents/skills` (what Codex, Cursor, OpenCode, Gemini CLI, Vibe and
   Kimi read) and mirrors them into `~/.claude/skills/organon` as one Claude Code plugin
   ([managed-skills.ts](https://github.com/viko-nexus/organon/blob/9b16019a11b78dd9a6316f02f6b8d92b9afc78af/app/packages/agent-setup/src/managed-skills.ts)).
3. Provisioning is declarative: it writes the desired set and removes managed skills that are no
   longer in it. A folder at the target without Organon's managed marker belongs to the user and is
   skipped.

## Changing a skill

Edit or add `plugins/organon/skills/<name>/SKILL.md`. Every skill in the folder ships unless the
user disabled it; no code change is needed. Only the skills named in `COMMAND_SKILLS`
in `managed-skills.ts` also show as slash commands in the in-app chat.

To try a changed skill in Claude Code before a build, run `bun run dev:skills` (see
`docs/agent-tooling.md`).
