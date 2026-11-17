<div align="center">

<img src="apps/desktop/src/resources/build/icons/icon.png" alt="Organon app icon" width="96" height="96" />

### Organon

Run Claude Code, Codex, or another CLI agent with terminals, code review, and browser previews in one workspace.

[**Download for macOS**](https://github.com/viko-nexus/organon/releases/latest) &nbsp;&bull;&nbsp; [Documentation](https://github.com/viko-nexus/organon/tree/main/docs) &nbsp;&bull;&nbsp; [Changelog](https://github.com/viko-nexus/organon/releases) &nbsp;&bull;&nbsp; [Discord](https://github.com/viko-nexus/organon)

<p align="center">
  <img width="800" alt="Claude and OpenCode working in parallel Organon workspaces with live diffs" src="apps/marketing/public/images/readme-hero.gif" />
</p>

</div>

## What is Organon?

Organon is an open-source desktop app for running CLI coding agents in parallel, released under the [MIT License](LICENSE.md). Each task gets its own Git worktree, branch, and terminals, so Claude Code, Codex, OpenCode, Gemini CLI, Cursor Agent, or any other CLI agent can work on several tasks in one repository at the same time.

Organon is for developers who already use a coding agent in the terminal and want to run more than one task at once, without juggling terminal tabs and branches by hand.

A single agent CLI runs one session in one terminal, and an editor is built around one checkout. Organon adds the workspace around the agents:

- **One worktree per task**: agents work in separate copies of the repository, on separate branches
- **Review in the app**: a Changes pane to review, commit, push, and open pull requests, and a pull request pane with checks, review threads, and merge
- **In-app browser**: preview each workspace's dev server, with ports detected per workspace
- **Agent status**: the sidebar shows which agent is working, done, or waiting on you
- **Beyond one machine**: remote hosts, an iPhone and iPad app, and automations that start agents on a schedule or from an event (Pro plan)

Organon is not a coding agent itself. You bring your own agent subscriptions and API keys, and Organon does not proxy model calls.

**Platforms**: macOS (Apple Silicon and Intel). Linux as an experimental x64 AppImage. Windows is not yet available.

**Formerly Organon**: Organon was previously named Organon, and the CLI command is still `organon`. It is unrelated to Apache Organon, the business intelligence tool.

**Organon vs. alternatives**: [Cursor](https://github.com/viko-nexus/organon/compare/cursor-alternative) · [Codex app](https://github.com/viko-nexus/organon/compare/codex-app-alternative) · [Conductor](https://github.com/viko-nexus/organon/compare/conductor-alternative)

### Documentation for agents

The docs are available as [a Markdown index](https://github.com/viko-nexus/organon/tree/main/docs/llms.txt) linking to individual pages, or [one full-text file](https://github.com/viko-nexus/organon/tree/main/docs/llms-full.txt).

## Install

Download the desktop app:

- **macOS**: [Apple Silicon (.dmg)](https://github.com/viko-nexus/organon/releases/latest/download/Organon-arm64.dmg) · [Intel (.dmg)](https://github.com/viko-nexus/organon/releases/latest/download/Organon-x64.dmg)
- **Linux**: [x64 AppImage](https://github.com/viko-nexus/organon/releases/latest/download/Organon-x86_64.AppImage) (experimental; macOS is the primary target)
- **Windows**: not yet available
- [All builds](https://github.com/viko-nexus/organon/releases/latest)

All you need installed is [Git](https://git-scm.com/). [gh](https://cli.github.com/) is optional and enables the PR workflows; Organon offers to install it for you.

## Start with one task

1. [Install Organon](#install) and add a repository from your computer or clone one.
2. Create a workspace, choose your CLI agent, and describe a small change you want to make.
3. Inspect its patch in **Changes**, run the relevant tests, and preview your app in the browser pane before committing.

For a walkthrough of workspace creation and review, see [Your First Parallel Session](https://github.com/viko-nexus/organon/tree/main/docs/first-workspace).

## Review and revise

- **Change your app's UI.** Use **Design** in the browser pane to select an element and send your requested change to an agent with element context. [Walkthrough](https://github.com/viko-nexus/organon/blog/change-ui-with-your-coding-agent) · [Design Mode docs](https://github.com/viko-nexus/organon/tree/main/docs/browser#design-mode)
- **Ask an agent to fix a PR.** Open **Pull requests → Code**, select diff lines, and send feedback to a running or new agent session. Posting to GitHub is optional. [Walkthrough](https://github.com/viko-nexus/organon/blog/send-pr-feedback-to-your-agent) · [PR docs](https://github.com/viko-nexus/organon/tree/main/docs/pull-requests#comment-straight-to-an-agent)
- **Review a report with your team.** Ask an agent to publish a Page. Teammates pin comments, and a watching agent can revise it at the same link. Keep its host and session running for feedback delivery. [Walkthrough](https://github.com/viko-nexus/organon/blog/review-agent-work-with-pages) · [Pages docs](https://github.com/viko-nexus/organon/tree/main/docs/pages)

<details>
<summary>See the diff viewer and browser previews</summary>

### Built-in Diff Viewer

Inspect, comment on, and edit agent changes without leaving the app, then commit and push when it's ready.

[Docs →](https://github.com/viko-nexus/organon/tree/main/docs/diff-viewer)

<a href="https://github.com/viko-nexus/organon/tree/main/docs/diff-viewer"><img src="apps/marketing/public/images/readme/diff-viewer.png" alt="Reviewing an agent's changes in the diff viewer" width="100%" /></a>

### In-App Browser & Ports

Preview running dev servers in a browser pane. Ports are detected per workspace, so every worktree gets its own preview.

[Docs →](https://github.com/viko-nexus/organon/tree/main/docs/browser)

<a href="https://github.com/viko-nexus/organon/tree/main/docs/browser"><img src="apps/marketing/public/images/readme/browser-ports.png" alt="In-app browser previewing a dev server with detected ports" width="100%" /></a>

</details>

## Run independent tasks

Give each task a Git worktree with its own branch and terminals. Worktrees separate working files; they do not sandbox processes or prevent merge conflicts.

[Workspace docs](https://github.com/viko-nexus/organon/tree/main/docs/workspaces) · [Terminal docs](https://github.com/viko-nexus/organon/tree/main/docs/terminal-integration) · [Agent status](https://github.com/viko-nexus/organon/tree/main/docs/agent-integration)

<details>
<summary>See workspaces, monitoring, terminals, and the command palette</summary>

### Parallel Workspaces

Review each result before merging, or try two approaches to the same problem and keep the one you prefer.

[Docs →](https://github.com/viko-nexus/organon/tree/main/docs/workspaces)

<a href="https://github.com/viko-nexus/organon/tree/main/docs/workspaces"><img src="apps/marketing/public/images/readme/agents-working.gif" alt="Claude streaming a billing migration while other agents run in parallel workspaces" width="100%" /></a>

### Agent Monitoring

Track every agent from the sidebar, with working indicators, completion chimes, and dock badges when one needs your attention.

[Docs →](https://github.com/viko-nexus/organon/tree/main/docs/agent-integration)

<a href="https://github.com/viko-nexus/organon/tree/main/docs/agent-integration"><img src="apps/marketing/public/images/readme/agent-monitoring.gif" alt="An agent finishing its task and the sidebar status flipping from working to done" width="100%" /></a>

### Built-in Terminal

Tabs, infinite splits, presets, and persistent sessions that survive restarts. Press ⌘I for a rich prompt editor with multiline editing and @-file mentions.

[Docs →](https://github.com/viko-nexus/organon/tree/main/docs/terminal-integration)

<a href="https://github.com/viko-nexus/organon/tree/main/docs/terminal-integration"><img src="apps/marketing/public/images/readme/terminal.gif" alt="Typing a follow-up with an @-file mention in the rich prompt editor next to a split terminal" width="100%" /></a>

### Command Palette

Jump to any workspace, action, or setting from one search box.

[Docs →](https://github.com/viko-nexus/organon/tree/main/docs/keyboard-shortcuts)

<a href="https://github.com/viko-nexus/organon/tree/main/docs/keyboard-shortcuts"><img src="apps/marketing/public/images/readme/command-palette.gif" alt="Typing in the command palette and filtering workspace actions live" width="100%" /></a>

</details>

## Work across devices and on a schedule

Connect another machine to reach its workspaces remotely, or schedule an agent to work on a recurring task. The CLI, SDK, and MCP server also let agents and scripts manage workspaces.

Mobile supports **iPhone and iPad** and requires **Organon Pro** and **iOS 26 or iPadOS 26 or later**. Use cloud workspaces without keeping your own computer connected. To reach workspaces on your own computer, enable **Remote Access** and keep that host awake and online.

[Remote access](https://github.com/viko-nexus/organon/tree/main/docs/remote-access) · [Automations](https://github.com/viko-nexus/organon/tree/main/docs/automations) · [iPhone and iPad](https://github.com/viko-nexus/organon/mobile) · [CLI](https://github.com/viko-nexus/organon/tree/main/docs/cli/getting-started)

<details>
<summary>See mobile, automations, remote access, and the CLI</summary>

### Organon for iPhone and iPad

Control Claude Code, Codex, and other terminal agents in cloud workspaces or on your connected computer. Pick up the same workspaces and terminal sessions, send follow-up prompts, review diffs, and merge PRs from your iPhone or iPad.

[**Download on the App Store**](https://apps.apple.com/us/app/id6788926383) &nbsp;&bull;&nbsp; [Learn more →](https://github.com/viko-nexus/organon/mobile)

<a href="https://github.com/viko-nexus/organon/mobile"><img src="apps/marketing/public/images/readme/mobile-desktop.png" alt="Organon desktop with an iPhone terminal session overlaid on the right" width="100%" /></a>

### Automations

Run agent sessions on a schedule or when something happens: review a PR when you're asked, triage a new Sentry issue, pick up a bug report from Slack, draft the weekly changelog.

[Docs →](https://github.com/viko-nexus/organon/tree/main/docs/automations)

<a href="https://github.com/viko-nexus/organon/tree/main/docs/automations"><img src="apps/marketing/public/images/readme/automations.png" alt="Agent automations on a schedule or an event" width="100%" /></a>

### Remote Access

Connect another machine and reach its workspaces from anywhere: the desktop app, the CLI, or your phone. Wake offline hosts with a custom command.

[Docs →](https://github.com/viko-nexus/organon/tree/main/docs/remote-access)

<a href="https://github.com/viko-nexus/organon/tree/main/docs/remote-access"><img src="apps/docs/public/images/remote-workspaces-hosts-members.png" alt="Hosts and members in organization settings" width="100%" /></a>

### Organon CLI

Script it from any shell: create workspaces, launch agents, read their terminals, and manage automations with a single binary. If an agent can run a command, it can drive Organon.

[Docs →](https://github.com/viko-nexus/organon/tree/main/docs/cli/getting-started)

<a href="https://github.com/viko-nexus/organon/tree/main/docs/cli/getting-started"><img src="apps/marketing/public/images/readme/cli-demo.gif" alt="Creating a workspace and launching an agent from the Organon CLI" width="100%" /></a>

</details>

## Customize your workflow

- **[Built-in skills](https://github.com/viko-nexus/organon/tree/main/docs/skills)**: agents come pre-loaded with `organon:*` skills (orchestrate parallel agents, schedule automations, file feedback, diagnose issues), provisioned automatically at launch
- **[Workspace setup scripts](https://github.com/viko-nexus/organon/tree/main/docs/setup-teardown-scripts)**: automate env setup, dependency installs, and dev servers per workspace
- **[Terminal presets](https://github.com/viko-nexus/organon/tree/main/docs/terminal-presets)**: save agent and shell layouts and open them with one keystroke
- **[Slack & Linear](https://github.com/viko-nexus/organon/tree/main/docs/use-with-linear)**: spin up workspaces from Slack messages or Linear issues
- **[Open in your IDE](https://github.com/viko-nexus/organon/tree/main/docs/use-with-ide)**: one-click handoff to Cursor, VS Code, or any editor
- **[Custom themes](https://github.com/viko-nexus/organon/tree/main/docs/custom-themes)**: build, edit, and import theme files
- **[Keyboard shortcuts](https://github.com/viko-nexus/organon/tree/main/docs/keyboard-shortcuts)**: every action is remappable via **Settings → Keyboard Shortcuts** (⌘/)
- **[Bring your own providers](https://github.com/viko-nexus/organon/tree/main/docs/providers)**: connect OpenRouter, Bedrock, Vertex, or Vercel AI Gateway
- **And many more**: we ship daily, so this list is perpetually behind. The [changelog](https://github.com/viko-nexus/organon/changelog) is the real feature list.

## Supported Agents

Keep your existing agent subscriptions.

Use Claude Code, Codex, OpenCode, Cursor Agent, or another CLI coding agent.

<details>
<summary>Browse supported agents</summary>

| Agent | Status |
|:------|:-------|
| <img height="16" align="top" alt="Amp Code" src="packages/ui/src/assets/icons/preset-icons/amp.svg" /> &nbsp;[Amp Code](https://ampcode.com/) | Fully supported |
| <img height="16" align="top" alt="Antigravity" src="packages/ui/src/assets/icons/preset-icons/antigravity.svg" /> &nbsp;[Antigravity CLI](https://antigravity.google/) | Fully supported |
| <img height="16" align="top" alt="Claude Code" src="packages/ui/src/assets/icons/preset-icons/claude.svg" /> &nbsp;[Claude Code](https://github.com/anthropics/claude-code) | Fully supported |
| <picture><source media="(prefers-color-scheme: dark)" srcset="packages/ui/src/assets/icons/preset-icons/codex-white.svg" /><img height="16" align="top" alt="OpenAI Codex CLI" src="packages/ui/src/assets/icons/preset-icons/codex.svg" /></picture> &nbsp;[OpenAI Codex CLI](https://github.com/openai/codex) | Fully supported |
| <img height="16" align="top" alt="Cursor Agent" src="packages/ui/src/assets/icons/preset-icons/cursor.svg" /> &nbsp;[Cursor Agent](https://docs.cursor.com/agent) | Fully supported |
| <picture><source media="(prefers-color-scheme: dark)" srcset="packages/ui/src/assets/icons/preset-icons/droid-white.svg" /><img height="16" align="top" alt="Droid" src="packages/ui/src/assets/icons/preset-icons/droid.svg" /></picture> &nbsp;[Droid](https://www.factory.ai/) | Fully supported |
| <picture><source media="(prefers-color-scheme: dark)" srcset="packages/ui/src/assets/icons/preset-icons/fx-white.svg" /><img height="16" align="top" alt="fx" src="packages/ui/src/assets/icons/preset-icons/fx.svg" /></picture> &nbsp;[fx](https://fx.sh/) | Fully supported |
| <img height="16" align="top" alt="Gemini CLI" src="packages/ui/src/assets/icons/preset-icons/gemini.svg" /> &nbsp;[Gemini CLI](https://github.com/google-gemini/gemini-cli) | Fully supported |
| <picture><source media="(prefers-color-scheme: dark)" srcset="packages/ui/src/assets/icons/preset-icons/copilot-white.svg" /><img height="16" align="top" alt="GitHub Copilot" src="packages/ui/src/assets/icons/preset-icons/copilot.svg" /></picture> &nbsp;[GitHub Copilot](https://github.com/features/copilot) | Fully supported |
| <picture><source media="(prefers-color-scheme: dark)" srcset="packages/ui/src/assets/icons/preset-icons/grok-white.svg" /><img height="16" align="top" alt="Grok" src="packages/ui/src/assets/icons/preset-icons/grok.svg" /></picture> &nbsp;[Grok](https://x.ai/) | Fully supported |
| <picture><source media="(prefers-color-scheme: dark)" srcset="packages/ui/src/assets/icons/preset-icons/hermes-white.svg" /><img height="16" align="top" alt="Hermes" src="packages/ui/src/assets/icons/preset-icons/hermes.svg" /></picture> &nbsp;[Hermes](https://github.com/NousResearch/hermes-agent) | Fully supported |
| <picture><source media="(prefers-color-scheme: dark)" srcset="packages/ui/src/assets/icons/preset-icons/muse-white.svg" /><img height="16" align="top" alt="Muse Code" src="packages/ui/src/assets/icons/preset-icons/muse.svg" /></picture> &nbsp;[Muse Code](https://developer.meta.com/ai/products/muse-code/) | Fully supported |
| <picture><source media="(prefers-color-scheme: dark)" srcset="packages/ui/src/assets/icons/preset-icons/devin-white.svg" /><img height="16" align="top" alt="Devin" src="packages/ui/src/assets/icons/preset-icons/devin.svg" /></picture> &nbsp;[Devin](https://devin.ai/cli) | Fully supported |
| <picture><source media="(prefers-color-scheme: dark)" srcset="packages/ui/src/assets/icons/preset-icons/kimi-white.svg" /><img height="16" align="top" alt="Kimi Code" src="packages/ui/src/assets/icons/preset-icons/kimi.svg" /></picture> &nbsp;[Kimi Code](https://www.kimi.com/) | Fully supported |
| <img height="16" align="top" alt="Kiro" src="packages/ui/src/assets/icons/preset-icons/kiro.svg" /> &nbsp;[Kiro](https://kiro.dev/cli/) | Fully supported |
| <picture><source media="(prefers-color-scheme: dark)" srcset="packages/ui/src/assets/icons/preset-icons/mastracode-white.svg" /><img height="16" align="top" alt="Mastra Code" src="packages/ui/src/assets/icons/preset-icons/mastracode.svg" /></picture> &nbsp;[Mastra Code](https://mastra.ai/) | Fully supported |
| <img height="16" align="top" alt="Mistral Vibe" src="packages/ui/src/assets/icons/preset-icons/vibe.svg" /> &nbsp;[Mistral Vibe](https://mistral.ai/) | Fully supported |
| <picture><source media="(prefers-color-scheme: dark)" srcset="packages/ui/src/assets/icons/preset-icons/pi-white.svg" /><img height="16" align="top" alt="Oh My Pi" src="packages/ui/src/assets/icons/preset-icons/pi.svg" /></picture> &nbsp;[Oh My Pi](https://github.com/can1357/oh-my-pi) | Fully supported |
| <picture><source media="(prefers-color-scheme: dark)" srcset="packages/ui/src/assets/icons/preset-icons/opencode-white.svg" /><img height="16" align="top" alt="OpenCode" src="packages/ui/src/assets/icons/preset-icons/opencode.svg" /></picture> &nbsp;[OpenCode](https://github.com/opencode-ai/opencode) | Fully supported |
| <picture><source media="(prefers-color-scheme: dark)" srcset="packages/ui/src/assets/icons/preset-icons/pi-white.svg" /><img height="16" align="top" alt="Pi" src="packages/ui/src/assets/icons/preset-icons/pi.svg" /></picture> &nbsp;[Pi](https://github.com/badlogic/pi-mono/tree/main/packages/coding-agent) | Fully supported |
| <picture><source media="(prefers-color-scheme: dark)" srcset="packages/ui/src/assets/icons/preset-icons/polygraph-white.svg" /><img height="16" align="top" alt="Polygraph" src="packages/ui/src/assets/icons/preset-icons/polygraph.svg" /></picture> &nbsp;[Polygraph](https://trypolygraph.com/) | Fully supported |
| Any other CLI agent | Works without configuration |


</details>

Agents get more than a terminal:

- **Model picker**: choose a model and reasoning effort when you launch an agent
- **Per-agent settings**: tune launch commands, prompt templates, and model overrides in Settings → Agents
- **Custom agents**: add any terminal agent with its own icon and it works like a built-in
- **Built-in chat**: talk to models in a chat pane, with inline tool approvals and plan review

## More Than a Desktop App

Every surface talks to the same workspaces, so you can start a task in the app and check on it from anywhere.

| Surface | What you get |
|:--------|:-------------|
| [**Desktop App**](https://github.com/viko-nexus/organon/releases/latest) | The full IDE: terminals, diff viewer, in-app browser, automations |
| [**CLI**](https://github.com/viko-nexus/organon/tree/main/docs/cli/getting-started) | A single `organon` binary to manage workspaces, agents, terminals, and hosts from any shell |
| [**TypeScript SDK**](https://github.com/viko-nexus/organon/tree/main/docs/sdk/getting-started) | Drive Organon programmatically with [`@organon_sh/sdk`](https://github.com/viko-nexus/organon/sdk) from Node, Bun, or Deno |
| [**MCP Server**](https://github.com/viko-nexus/organon/tree/main/docs/mcp) | Let Claude Code, Codex, Cursor, and other agents create and manage workspaces themselves |

The CLI comes bundled with the desktop app, or install it standalone:

```bash
curl -fsSL https://github.com/viko-nexus/organon/cli/install.sh | sh
# or
bun run --cwd packages/cli build  # Organon is not published
```

## Development

Want to hack on Organon or contribute a PR? Clone the repository, add it to the
installed Organon app, and create a workspace for your change:

```bash
git clone https://github.com/viko-nexus/organon.git
```

Then run the development setup from that workspace terminal:

```bash
./.organon/setup.local.sh
bun run dev
```

Run `setup.local.sh` once in every new worktree. It configures workspace-specific
app identity and ports so the development desktop app can run alongside the
installed Organon app and other development worktrees.

No Neon account or third-party credentials are needed. `setup.local.sh` brings
up a local Postgres + neon-proxy + Redis stack via Docker and seeds a dev account.
Sign in with the **"Sign in as dev"** button (or `admin@local.test` / `organondev`).

Prereqs for building from source (to use Organon, [install the app](#install) instead): [Bun](https://bun.sh/) v1.4.3+ (pinned in `.bun-version`), `docker`, `jq`, and [`gh`](https://cli.github.com/) (`brew install jq gh`).

See [**DEVELOPMENT.md**](./DEVELOPMENT.md) for the full guide: what the setup script does, manual setup against real services, common commands, troubleshooting, and how to build the desktop app. Contribution process lives in [**CONTRIBUTING.md**](./CONTRIBUTING.md).

## Configuration

Configure workspace setup, teardown, and run scripts in `.organon/config.json`. See [full documentation](https://github.com/viko-nexus/organon/tree/main/docs/setup-teardown-scripts).

```json
{
  "setup": ["./.organon/setup.sh"],
  "teardown": ["./.organon/teardown.sh"],
  "run": ["./.organon/run.sh"]
}
```

## Tech Stack

<details>
<summary>Browse the implementation stack</summary>

<p>
  <a href="https://www.electronjs.org/"><img src="https://img.shields.io/badge/Electron-191970?logo=Electron&logoColor=white" alt="Electron" /></a>
  <a href="https://reactjs.org/"><img src="https://img.shields.io/badge/React-%2320232a.svg?logo=react&logoColor=%2361DAFB" alt="React" /></a>
  <a href="https://tailwindcss.com/"><img src="https://img.shields.io/badge/Tailwindcss-%2338B2AC.svg?logo=tailwind-css&logoColor=white" alt="TailwindCSS" /></a>
  <a href="https://bun.sh/"><img src="https://img.shields.io/badge/Bun-000000?logo=bun&logoColor=white" alt="Bun" /></a>
  <a href="https://turbo.build/"><img src="https://img.shields.io/badge/Turborepo-EF4444?logo=turborepo&logoColor=white" alt="Turborepo" /></a>
  <a href="https://vitejs.dev/"><img src="https://img.shields.io/badge/Vite-%23646CFF.svg?logo=vite&logoColor=white" alt="Vite" /></a>
  <a href="https://biomejs.dev/"><img src="https://img.shields.io/badge/Biome-339AF0?logo=biome&logoColor=white" alt="Biome" /></a>
  <a href="https://orm.drizzle.team/"><img src="https://img.shields.io/badge/Drizzle%20ORM-FFE873?logo=drizzle&logoColor=black" alt="Drizzle ORM" /></a>
  <a href="https://neon.tech/"><img src="https://img.shields.io/badge/Neon-00E9CA?logo=neon&logoColor=white" alt="Neon" /></a>
  <a href="https://trpc.io/"><img src="https://img.shields.io/badge/tRPC-2596BE?logo=trpc&logoColor=white" alt="tRPC" /></a>
</p>

</details>

## Private by Default

- **Explicit Connections**: you choose which agents, providers, and integrations to connect.

## Contributing

We welcome contributions! See [CONTRIBUTING.md](CONTRIBUTING.md) for how to get set up and open a PR. Bugs and feature requests go in [issues](https://github.com/viko-nexus/organon/issues).

<a href="https://github.com/viko-nexus/organon/graphs/contributors">
  <img src="" />
</a>

[![GitHub stars](https://img.shields.io/github/stars/viko-nexus/organon?style=flat&logo=github)](https://github.com/viko-nexus/organon/stargazers)
[![GitHub release](https://img.shields.io/github/v/release/viko-nexus/organon?style=flat&logo=github)](https://github.com/viko-nexus/organon/releases)
[![License](https://img.shields.io/badge/license-MIT-blue?style=flat)](LICENSE.md)
[![Twitter]()](https://github.com/viko-nexus/organon)
[![Discord](https://img.shields.io/badge/Discord-555?logo=discord)](https://github.com/viko-nexus/organon)

<details>
<summary>🌐 Read this in other languages</summary>
<br />

[English](README.md) | [日本語](readme/README.ja.md) | [简体中文](readme/README.zh-CN.md) | [繁體中文](readme/README.zh-TW.md) | [한국어](readme/README.ko.md) | [Français](readme/README.fr.md) | [Español](readme/README.es.md) | [Deutsch](readme/README.de.md) | [Português](readme/README.pt-BR.md) | [Italiano](readme/README.it.md) | [Русский](readme/README.ru.md) | [Türkçe](readme/README.tr.md) | [Polski](readme/README.pl.md) | [Nederlands](readme/README.nl.md) | [Bahasa Indonesia](readme/README.id.md) | [Čeština](readme/README.cs.md) | [Tiếng Việt](readme/README.vi.md)

</details>

## Community

Join the Organon community to get help, share feedback, and connect with other users:

- **[Discord](https://github.com/viko-nexus/organon)**: chat with the team and community
- **[Twitter](https://github.com/viko-nexus/organon)**: follow for updates and announcements
- **[GitHub Issues](https://github.com/viko-nexus/organon/issues)**: report bugs and request features
- **[GitHub Discussions](https://github.com/viko-nexus/organon/discussions)**: ask questions and share ideas

### Team

[![Avi Twitter](https://img.shields.io/badge/Avi-@avimakesrobots-555?logo=x)](https://x.com/avimakesrobots)
[![Kiet Twitter](https://img.shields.io/badge/Kiet-@flyakiet-555?logo=x)](https://x.com/flyakiet)
[![Satya Twitter](https://img.shields.io/badge/Satya-@saddle__paddle-555?logo=x)](https://x.com/saddle_paddle)

## License & what's free forever

**The desktop app is free forever.** Running agents in parallel on your own machine will never require payment. Anything we charge for will be an optional service on top.

The whole app is in this repo under the [MIT License](LICENSE.md): use it, fork it, modify it, self-host it, and redistribute it.
