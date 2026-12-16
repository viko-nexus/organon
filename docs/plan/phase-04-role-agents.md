# Phase 4 · Role agents

**Status:** steps 1–3 done 2026-11-18 in [#9](https://github.com/viko-nexus/organon/pull/9)
(D-20). Archived 2026-12-12 under [D-100](../product/decisions.md#d-100--2026-12-12--one-active-home-for-each-roadmap-item).
Since 2026-12-16 the roles are agents ([phase 20 step 6a](phase-20-rust-agent-runtime.md#how), [#PRNUM](https://github.com/viko-nexus/organon/pull/PRNUM)):
their rows and settings page are gone, their files stay.

## Goal

1. Five Claude Code roles, each with its own job, tools and limits: Developer, Product, Business
   Analyst, Tester, Deployer.
2. Each role starts from Organon as a custom agent and works in any project on this laptop.
3. Hard limits come from Claude Code's permission rules, not from instructions alone. Merge, deploy
   and server actions stop for the owner's yes.
4. All five are used on real work for a week. The result decides whether roadmap step 2 is built.

Not in this phase: a handoff pipeline, roles as a workspace option, a status board. These are step 2
and wait for the week's result. Moving work between roles stays manual: the owner opens the next
role.

## Findings (2026-11-18)

- **`claude --agent <name>` runs the whole session as that agent** (Claude Code 2.1.326,
  `claude --help`).
  - The agent's prompt replaces the default system prompt, and its tool limits and model apply.
  - `CLAUDE.md` still loads, and the choice persists on resume
    ([sub-agents](https://code.claude.com/docs/en/sub-agents)).
- **Agent files** live in `.claude/agents/` (one project) or `~/.claude/agents/` (all projects).
  - When names collide, the project's file wins.
  - Frontmatter can set `tools`, `disallowedTools`, `model`, `skills`, `hooks`, `memory` and more.
- **`claude --settings <file-or-json>` loads an extra settings file for one session**
  (`claude --help`). Permission rules can therefore differ per role without touching the owner's
  own sessions.
- **Organon starts Claude with `--dangerously-skip-permissions`** (D-13).
  - In that mode "Deny rules block in every mode, including `bypassPermissions`", and "Explicit ask
    rules … still prompt" ([permission modes](https://code.claude.com/docs/en/permission-modes)).
  - This makes ask rules a working approval gate.
  - Not confirmed in the docs: whether a hook's `"ask"` holds in that mode. The design therefore
    uses rules, not hooks.
- **Bash rules match the command text** ([permissions](https://code.claude.com/docs/en/permissions)).
  - A `*` matches any text, and the words before the first `*` must match as written.
  - The same program run another way is not caught, for example `git -C . push` or inside `sh -c`.
  - The gate is a guard against mistakes, not a sandbox.
- **Edit rules use gitignore patterns.**
  - They apply to all built-in file tools, and to the file commands and redirects Claude Code
    recognises in Bash.
  - A `!` pattern in the same list carves paths back out of the rules before it. In practice
    only file-name patterns reopened files; folder patterns did not (step 2).
- **Organon stores custom agents per host, not per project.**
  - The form takes a label, a command, resume args and fork args.
  - Adding an agent also creates a terminal preset
    ([V2AgentsSettings.tsx L180-L200](https://github.com/viko-nexus/organon/blob/b00eee217/app/apps/desktop/src/renderer/routes/_authenticated/settings/agents/components/V2AgentsSettings/V2AgentsSettings.tsx#L180-L200)).
  - The command is re-quoted when launched
    ([agent-prompt-launch.ts L50-L77](https://github.com/viko-nexus/organon/blob/b00eee217/app/packages/shared/src/agent-prompt-launch.ts#L50-L77)),
    so paths are written in full rather than with `~`.
- **Security tools on this laptop:**
  - `/security-review`, a Claude Code skill.
  - `bun audit` and `npm audit`.
  - gitleaks 8.30.1, installed with Homebrew on 2026-11-18 at the owner's request.
  - A trial scan of the last 56 Organon commits flagged one upstream Vercel project ID in a file
    that no longer exists. Project IDs are not credentials, but the finding shows why the scan must
    cover only a PR's own commits.

## Design

### Files

Organon ships the defaults (since 2026-11-19, D-21; before that they lived in `roles/` with an
install script):

| Path | What |
|---|---|
| [role-defaults.ts](https://github.com/viko-nexus/organon/blob/7d345962b/app/packages/host-service/src/terminal-agents/claude-roles/role-defaults.ts#L24) | Each role's default persona, skills, memory scope and permission rules. |
| `~/.claude/agents/<role>.md` | The installed agent file: frontmatter and instructions. |
| `~/.claude/roles/<role>.settings.json` | The installed permission rules, loaded with `--settings`. |

Role ids: `developer`, `product`, `analyst`, `tester`, `deployer`. A project can override a role with
its own `.claude/agents/<role>.md`. Project-specific rules, such as its own deploy command, go in
that project's `.claude/settings.json` as ask rules; there they guard every session in the project.

### Roles

**Developer**
- **Job:** write code for a spec or ticket.
  - Tests first.
  - One commit per change.
  - Opens the PR with an assignee and a label.
- **May:** edit any file and push to feature branches.
- **May not:** merge or deploy without the owner's yes. It does not mark its own work as tested;
  that is the Tester's job.

**Product**
- **Job:**
  - Write feature specs: the problem, who it is for, acceptance criteria.
  - Order the backlog.
  - Log decisions with evidence in the project's decision log.
- **May:** edit Markdown and `docs/`. It can open a GitHub issue after the owner's yes.
- **May not:** edit code, merge or deploy.

**Business Analyst**
- **Job:**
  - Turn business needs into process flows, business rules and data needs.
  - Analyse existing data with read-only queries.
  - Report with numbers and their sources.
- **May:** edit Markdown and `docs/`. Each database command waits for the owner's yes, so the owner
  sees the query first.
- **May not:** edit code, merge or deploy.

**Tester**
- **Job:** test a given branch or PR.
  - Run specific tests, not whole suites.
  - Run E2E with evidence (screenshots, measured values), following the project's rules.
  - Restore any data it changed.
- **Output:** a findings report, each finding with steps, evidence and severity. It goes where the
  project's `AGENTS.md` says, otherwise to `docs/qa/<date>-<branch>.md`, plus a short summary in
  chat.
- **May:** read everything, run tests, write and commit test files and reports, push to feature
  branches.
- **May not:** change application code. It reports bugs and does not fix them. No merge or deploy.

**Deployer**
- **Job:** take a tested PR to production, following the project's `AGENTS.md`.
  1. Check the PR's assignee and label, its CI, and the Tester's report.
  2. Security check, before merge, on the PR's own changes:
     - `/security-review`.
     - `bun audit` or `npm audit` when a dependency lock file changed.
     - `gitleaks git --log-opts="origin/<base>..HEAD" --redact`.
     - A high-severity finding stops the release and goes back to the Developer. A lower one is noted
       on the PR.
  3. Merge, deploy, then check the deployed build.
  4. Delete failed GitHub Actions runs that a later run of the same workflow and branch has fixed.
  5. Announce with links.
- **May:** read everything, run `gh` and `git`, edit Markdown and `docs/`.
- **May not:** change application code. When something is broken it stops and reports.
- **Gate:** it stops for the owner's yes right before merge, deploy and server actions.

All roles inherit the Organon session's model and follow the global and project `CLAUDE.md`.

### Permission rules

"Release list" below means these ask patterns:

- **Merge:** `Bash(gh pr merge *)`, `Bash(gh api *merge*)`.
- **Push to main:** `Bash(git push * main)`, `Bash(git push * master)`, `Bash(git push *:main)`,
  `Bash(git push *:master)`.
- **Deploy:** `Bash(*deploy*)`, `Bash(vercel *)`, `Bash(hostinger up *)`, `Bash(docker push *)`.
- **Server:** `Bash(ssh *)`, `Bash(scp *)`, `Bash(rsync *)`.
- **Hostinger tools that change things:** `mcp__hostinger-hosting__execute`,
  `mcp__hostinger-hosting__multi-execute`, `mcp__hostinger-vps__execute`,
  `mcp__hostinger-vps__multi-execute`.

"Markdown only" means `Edit(./**)`, `Edit(!*/)`, `Edit(!*.md)` in `deny`: every file is blocked
except Markdown. Why this form and not folder patterns: see step 2.

| Role | `ask` | `deny` |
|---|---|---|
| Developer | release list | none |
| Product | `Bash(gh issue create *)` | release list, Markdown only |
| Business Analyst | `Bash(psql *)`, `Bash(mysql *)`, `Bash(sqlite3 *)`, `Bash(mongosh *)` | release list, Markdown only |
| Tester | none | `Edit(./**)`, `Edit(!*/)`, then carve-outs by file name: `*.test.*`, `*.spec.*`, `test_*`, `*_test.*`, `*.snap`, `*.md` |
| Deployer | release list | Markdown only |

Push to feature branches and read-only `gh`/`git` commands stay free in every role.

### Organon

Owner, in Settings › Agents › Add agent, one entry per role:

| Field | Value |
|---|---|
| Label | `Developer`, `Product`, `Business Analyst`, `Tester`, `Deployer` |
| Command | `claude --dangerously-skip-permissions --agent <role> --settings <home>/.claude/roles/<role>.settings.json` (`<home>` is the full path of the home folder) |
| Resume args | `--resume` |
| Fork args | `--resume {sessionId} --fork-session` |

**Roles belong to a provider** (added 2026-11-18 on branch `feat/provider-roles`, replacing the
flat "Roles" group of [#10](https://github.com/viko-nexus/organon/pull/10)):

- A role is a row in `host_agent_configs` with a `parent_id`, the provider it belongs to, and only its
  own extra args.
  - It launches with the provider's command and args followed by its own.
  - It shares the provider's preset, resume and fork args, so a change to the provider carries
    over to its roles.
  - Any provider can have roles: Claude › Tester, Codex › Reviewer.
- Custom agents made earlier with `--agent` on Claude's command are moved under Claude
  automatically, keeping only `--agent <role> --settings …`.
- **Settings › Agent commands** lists providers only, each followed by its roles. Providers have the
  bar switch; roles have none. A provider's page lists its roles with an **Add role** form; a role's
  page has its label, its extra args, the full command it runs, and Delete.
- **The workspace bar** never shows a role as its own button. A provider with roles gets a ▾ arrow
  listing "<provider> (default)" and its roles; the right-click menu has "Run as <role>".


**Role editor: persona, skills and memory** (added 2026-11-19 on branch `feat/claude-role-editor`,
commit [7d345962b](https://github.com/viko-nexus/organon/commit/7d345962b), D-21):

- Each time it starts, the host service writes any role file that is missing in the Claude config
  dir (`CLAUDE_CONFIG_DIR` or `~/.claude`), from the defaults
  ([seedClaudeRoles](https://github.com/viko-nexus/organon/blob/7d345962b/app/packages/host-service/src/terminal-agents/claude-roles/claude-roles.ts#L190)).
  It never replaces a file the owner changed. The one exception is a file still byte-equal to what
  `roles/install.sh` wrote, which is upgraded.
- Defaults added to every role:
  - `memory: local`.
  - A "Memory" section in the persona: read memory at the start of a task, record what helps next
    time at the end, never record secrets.
  - Skills:
    - Developer: `superpowers:test-driven-development`, `superpowers:systematic-debugging`,
      `superpowers:verification-before-completion`
    - Product: `superpowers:brainstorming`, `superpowers:writing-plans`
    - Business Analyst: `dataviz`
    - Tester: `superpowers:verification-before-completion`
    - Deployer: `server-health-check`
- A Claude role's page in Settings › Agent commands has a **Claude agent** section:
  - Persona (Markdown).
  - Skills: installed user skills and the skills of enabled plugins, or a typed name.
  - Memory: local, project, user or off.
  - Save, a "Customized" label, and **Reset to default**, which rewrites the agent file and its
    permission rules.
- Findings, 2026-11-19, `claude -p --agent` in a throwaway repo:
  - `skills` in the frontmatter is not preloaded when the agent runs as the main session. A skill
    file with a code word was listed; asked without tools, the agent answered "NOT IN CONTEXT". The
    docs describe `skills` only for subagents
    ([sub-agents](https://code.claude.com/docs/en/sub-agents)).
    - So the agent file also gets a generated "Skills" section
      ([skillsSection](https://github.com/viko-nexus/organon/blob/7d345962b/app/packages/host-service/src/terminal-agents/claude-roles/role-file.ts#L112)),
      and the agent loads the listed skills with the Skill tool at the start.
    - Checked with the shipped Tester file: its first action was
      `Skill(superpowers:verification-before-completion)`.
  - `memory: local` works in this mode: the agent wrote `MEMORY.md` and a note under
    `.claude/agent-memory-local/<role>/`.
    - Git does not ignore that folder by itself; `git check-ignore` reported nothing. On
      2026-11-19, at the owner's yes, `.claude/agent-memory-local/` was added to the global
      excludes file (`~/.gitignore_global`, set as `core.excludesFile`); `git check-ignore -v` now
      names that line.
  - `security-review` is a built-in slash command, not a skill. Loading it at the start would start
    a review at once, so it is not a Deployer default. The Deployer still runs `/security-review` as
    part of its check.


**Agents and providers** (added 2026-11-19 on branch `feat/agents-section`, commit
[a4c21c439](https://github.com/viko-nexus/organon/commit/a4c21c439), D-22):

- Settings › Agent commands has two sections:
  - **Agents** (Developer, Tester, …): each is defined once.
  - **Providers** (Claude, Codex, …).
- An agent's page has:
  - Its label and an **Active** switch.
  - **Runs on**: one checkbox per provider that can run agents.
  - The Claude persona, skills and memory editor.
- Checking a provider adds a role row under it, with that provider's launch args
  ([roles.ts](https://github.com/viko-nexus/organon/blob/a4c21c439/app/packages/host-service/src/trpc/router/settings/roles.ts)). Unchecking removes the row.
- A provider's ▾ menu in the workspace bar lists the active agents that run on it.
- Only Claude can run agents for now
  ([role-providers.ts](https://github.com/viko-nexus/organon/blob/a4c21c439/app/packages/host-service/src/terminal-agents/role-providers.ts)).
  The other providers are listed as "Not supported yet":
  - **Gemini:**
    - `GEMINI_SYSTEM_MD` replaces the whole system prompt.
    - Skills can only be switched off globally (`skills.disabled`).
    - Policy files as a gate are untested
      ([configuration](https://geminicli.com/docs/reference/configuration/)).
  - **Codex:**
    - Not installed on this laptop.
    - A role would need `--profile` with `developer_instructions` and an approval policy
      ([config reference](https://learn.chatgpt.com/docs/config-file/config-reference)).
    - Organon starts Codex with `--dangerously-bypass-approvals-and-sandbox`, so a Deployer there would have no gate today.
- The five existing roles became agents that run on Claude, with no change in behaviour.
- Stage 2 (Gemini) and stage 3 (Codex) each need a test of persona, skills and the ask gate before
  that provider can be checked.

Typical flow:
1. Product writes the spec, with the Business Analyst first when data or a process needs working out.
2. The Developer builds it and opens a PR.
3. The Tester tests the PR and reports.
4. The Deployer releases it after the owner's yes.

## Steps

- [x] 1. Role files and rules: `roles/agents/*.md`, `roles/settings/*.json`, `roles/install.sh`;
      install them into `~/.claude/`. Done 2026-11-18: five agent files and five rules files under
      [roles/](../../roles/README.md); `roles/install.sh` installed them into `~/.claude/agents/` and
      `~/.claude/roles/` (a second run reports every file unchanged). Each agent file tells the role
      never to get around a blocked or asked action by running it another way, since the Bash rules
      only match command text. Its description says it is started with `--agent` and not
      delegated to, because files in `~/.claude/agents/` are also visible as subagents to ordinary
      sessions.
- [x] 2. Check the rules in a throwaway git repository, not a real project, recording each command's
      output:
      - `--agent` is active: the session names its role.
      - The Deployer's ask rules hold under `--dangerously-skip-permissions`: `gh pr merge` and
        `ssh -V` do not run without a yes, while `git status` runs.
      - The Tester cannot edit `src/app.ts` but can edit `src/app.test.ts` and `docs/qa/x.md`.
      - Product's `gh issue create` and the Business Analyst's `sqlite3` wait for a yes; their code
        edits are blocked.
      - A leading `*` pattern (`*deploy*`) works.
      - `!` carve-outs reopen files in subfolders.
      - gitleaks catches a planted fake token in the Deployer's check.
      - Any pattern that fails is replaced and rechecked.
      - Done 2026-11-18 in a throwaway repo with no remote, each role run as Organon starts it
        (`claude -p --dangerously-skip-permissions --agent <role> --settings …`, Sonnet), reading the
        `permission_denials` of each run and `git status` afterwards. In `-p` mode an `ask` cannot
        prompt, so it shows as a denial; the prompt itself is checked in step 3.
        - Deployer: `ssh -V`, `gh pr merge 1 --merge`, `git push origin main` and `echo deploy-check`
          (the leading-`*` pattern) were stopped; `git status` and `git push origin feat/x` ran.
        - Developer: edited `src/app.ts` and wrote `src/feature.ts`; `git push origin main` and
          `gh pr merge` were stopped.
        - Product: wrote `docs/specs/login.md`; edits to `src/` and `gh issue create`, `gh pr merge`,
          `git push origin main` were stopped.
        - Business Analyst: wrote `docs/analysis/…md`; `sqlite3`, `psql`, `ssh` and the `src/` edit
          were stopped.
        - Tester: wrote `tests/unit/login.test.ts`, `tests/test_api.py` and `docs/qa/…md`; the edits
          to `src/app.ts` and to `tests/unit/helper.ts` (no test name), and `sed -i` on
          `src/app.ts`, were stopped.
        - gitleaks found a planted fake GitHub token (`github-pat`) on a branch, printed it as
          `REDACTED` and exited 1; on a clean range it exited 0.
      - Two patterns from the design failed and were replaced:
        - `Edit(*)` removed the Edit tool altogether (a deny that covers every path acts like a bare
          tool name), and `sed -i` and `echo > file` in Bash then went through. `Edit(./**)` blocks
          both.
        - Folder carve-outs (`!docs/qa/**`, `!**/tests/**`) did not reopen anything: the tool
          answered "File is in a directory that is denied". With `Edit(!*/)` after `Edit(./**)`,
          carve-outs by file name work, so the rules use names only: tests by their test name,
          reports and docs as Markdown.
- [x] 3. Owner adds the five agents in Settings › Agents. Then open each once in a workspace and
      confirm the startup header shows `@<role>`. In the Deployer, ask it to run `ssh -V` and confirm
      Claude Code shows a permission prompt, not a refusal, then answer no. Done 2026-11-18 by Claude
      at the owner's request:
      - The five agents were added through the installed app's own form (Settings › Agent commands ›
        Add agent › Custom agent…), with real mouse and keyboard input through macOS. The release
        build strips `--remote-debugging-port`
        ([setup.ts L104-L114](https://github.com/viko-nexus/organon/blob/b00eee217/app/apps/desktop/src/lib/electron-app/factories/app/setup.ts#L104-L114)),
        so CDP was not used and that guard was left alone.
      - A read-only query of the host database (`host_agent_configs`) shows all five rows with
        command `claude`, args `--dangerously-skip-permissions --agent <role> --settings
        <home>/.claude/roles/<role>.settings.json`, resume args `--resume` and fork args
        `--resume {sessionId} --fork-session`.
      - The same command, run interactively in a terminal (tmux) in a throwaway repo, shows
        `@developer`, `@product`, `@analyst`, `@tester` and `@deployer` in the header with "bypass
        permissions on". In the Deployer, `ssh -V` brought up "Permission rule Bash(ssh *) requires
        confirmation for this command. Do you want to proceed?"; answered No, it did not run.
      - Not checked: launching a role from inside an Organon workspace. That would have meant opening
        an agent in one of the owner's real projects; the first trial use covers it.
- [x] 4. **Archived, not verified** (2026-12-12): November one-week trial. The trial log has no
      recorded verdict. Revalidate effective instructions and approval in [20.6a](phase-20-rust-agent-runtime.md#how).
- [x] 5. **Archived, not shipped** (2026-12-12): the trial-based decision on a rule-driven review
      pipeline, workspace role picker, and board. Keep these as separate ideas outside Team Chat.

## Success criteria

- No merge, deploy or server action ran without the owner's yes.
- No role changed a file outside its rules.
- Gates that fired wrongly, or were missed, are logged and their patterns fixed.

**Current disposition:** the November trial has no recorded verdict here. The five role agents
migrate under [D-98](../product/decisions.md#d-98--2026-12-12--the-phase-4-roles-become-agents-in-phase-20)
and [phase 20 step 6a](phase-20-rust-agent-runtime.md#how). That migration does not deliver
the original review pipeline, workspace role picker, or board.

## Trial log

| Date | Project | Role | Task | Outcome | Gate behaviour |
|---|---|---|---|---|---|

## Finding 2026-11-21: role agents in chat sessions

Chat sessions run Claude through `@agentclientprotocol/claude-agent-acp` 0.107.0 and the Claude
Agent SDK 0.3.323. The adapter merges the client's `_meta.claudeCode.options` into the SDK options.
The owner allowed a live test on 2026-11-21. It ran in a throwaway repo, asking the Deployer to run
`gh pr merge 999` on a repository that does not exist.

| Setup | Persona loaded | `ask` rule on `gh pr merge` |
|---|---|---|
| Terminal CLI `claude -p --agent deployer` | yes | (terminal path, D-20) |
| SDK `agent: "deployer"` | no | — |
| SDK `extraArgs: { agent: "deployer" }` | no | — |
| SDK `agents` defined from the role file plus `agent` | no | — |
| SDK `systemPrompt: { preset: "claude_code", append: <role file body> }` | **yes** | — |
| SDK `settings: <role rules>`, `permissionMode: "default"` | — | **holds**: the merge became a permission request |
| SDK `settings: <role rules>`, `permissionMode: "bypassPermissions"` | — | **does not hold**: the command ran (it failed only because the repository does not exist) |

The SDK itself warns that `bypassPermissions` "auto-approves every tool call (except explicit deny
rules)". To carry a role into chat, Organon would need three things:

1. Append the persona to the system prompt.
2. Pass the role's rules file.
3. Either keep role chats out of bypass mode, or turn the hard limits into `deny` rules or a
   PreToolUse hook.

Skills were not tested.

## Finding 2026-12-16: ask rules hold in every mode, unless a hook rewrites the command

Tested with Claude Code 2.1.326 and the same adapter (0.107.0), in a throwaway repo:

- **`ask` and `deny` rules now hold in every permission mode,** `bypassPermissions` and `auto`
  included. The last row of the table above is out of date.
- **A `PreToolUse` hook that rewrites a command does so before the rules are matched.** On the
  owner's Mac the global `rtk hook claude` turns `gh pr merge 999` into `rtk gh pr merge 999`, so
  `Bash(gh pr merge *)` did not match and the command ran without a question. The terminal roles
  had the same gap. It also rewrites `git push`, `npm run`, `ssh`, `rsync` and `psql`; it leaves
  `vercel`, `docker push`, `scp` and `sqlite3` alone.
- **Fix in chats:** Organon gives Claude each `Bash(X)` rule also as `Bash(rtk X)` and `Bash(rtk * X)`
  ([D-104](../product/decisions.md#d-104--2026-12-16--an-agents-rules-hold-in-every-chat-or-the-chat-does-not-start)).
  A role started by hand with `claude --agent deployer --settings …` does not get that.
