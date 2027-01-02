# Decisions

Newest last. Each entry: date, decision, reason, evidence.

## D-01 · 2026-11-17 · Fork Paradev for our own use

Organon starts from Paradev's code and is used only by us. It is never sold or distributed.

- Reason: we want automations and remote access that run from this laptop, plus role-based agents,
  without paying for or depending on Paradev's cloud.
- Evidence: the code is MIT-licensed, which allows changes and private use as long as the copyright
  notice stays ([LICENSE.md](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/LICENSE.md)).

## D-02 · 2026-11-17 · Private copy, not a GitHub fork

The repo was created empty and private, and upstream history was pushed into it.

- Reason: a fork of a public repo is always public and its visibility cannot be changed. A fork also
  shows up in the upstream's fork list.
- Evidence: [GitHub Docs: visibility of forks](https://docs.github.com/en/pull-requests/collaborating-with-pull-requests/working-with-forks/about-permissions-and-visibility-of-forks)
  ("Public repository forks are public… You cannot change the visibility of a fork by itself"),
  [GitHub Docs: duplicating a repository](https://docs.github.com/en/repositories/creating-and-managing-repositories/duplicating-a-repository).

## D-03 · 2026-11-17 · Copy `main` with full history only

We copied upstream `main` with all 5,693 commits (head `0f39bae`). We did not copy upstream's 3,905
branches or 365 tags.

- Reason: those are upstream's work branches and release tags, not ours. They stay readable at any
  time through the `upstream` remote.
- Decided by the owner on 2026-11-17.

## D-04 · 2026-11-17 · Repo lives in the `viko-nexus` org

[viko-nexus/organon](https://github.com/viko-nexus/organon), private.

- Reason: viko-nexus already holds our own AI tools (viko-agent, pikr, shipflo, viko-meet,
  viko-assistant). A separate org only makes sense if Organon is ever sold as its own brand.
- Note: viko-agent (multi-project AI developer agent on Hermes + WhatsApp) overlaps with Organon's
  goal. Whether it stays or is archived is decided later, not now.

## D-05 · 2026-11-17 · Product name: Organon

Details and the names we rejected: [naming.md](naming.md).

- Risk: "Organon" is also a global health care company ([organon.com](https://www.organon.com/)),
  and two GitHub orgs named "Organon AI" exist. Acceptable for private use. Pick a new name before
  any public release.

## D-06 · 2026-11-17 · Stay in TypeScript, no Rust rewrite

Relaxed by D-55 (2026-11-22): Organon itself stays TypeScript, and a separate Rust + TypeScript
rebuild may be built beside it.

- The codebase is about 33.6 MB of TypeScript
  ([languages API](https://api.github.com/repos/paradevai/paradev/languages)).
- The shell is not what is heavy. Measured with `ps` on this laptop on 2026-11-17: the Paradev app
  used about 450 MB of RAM and the Claude process about 1,169 MB. A rewrite saves less than 450 MB,
  and a Rust shell still needs a web engine for the UI and the browser pane.
- Chrome extension support relies on an Electron-only library
  ([apps/desktop/package.json L58](https://github.com/paradevai/paradev/blob/8c06e97b5d61017bf061434a111c3bc0033377f4/apps/desktop/package.json#L58)).
- A rewrite cuts us off from upstream fixes for good.

## D-07 · 2026-11-17 · No Paradev servers, no server database

Organon talks to no Paradev or Superset service. Its only data store is the local SQLite database
the app already creates on install.

- Reason: using their services without paying breaches their terms
  ([paradev.com/terms](https://paradev.com/terms): fees, unauthorised access, termination). MIT
  covers their code, not their services. Their analytics also identify the user by id, email and
  name ([PostHogUserIdentifier.tsx L18–20](https://github.com/paradevai/paradev/blob/8c06e97b5d61017bf061434a111c3bc0033377f4/apps/desktop/src/renderer/components/PostHogUserIdentifier/PostHogUserIdentifier.tsx#L18-L20)).
- Evidence that it is feasible: core data (projects, workspaces, worktrees, terminal sessions,
  tasks) is already in local SQLite
  ([packages/local-db](https://github.com/paradevai/paradev/tree/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/local-db)).
  The cost is in sign-in and in the cloud calls the desktop makes; see
  [research/paradev-analysis.md, removed 2026-11-22](https://github.com/viko-nexus/organon/blob/6b27e444f8f5f43eeecf60add011abaa5ce25646/docs/research/paradev-analysis.md).

## D-08 · 2026-11-17 · GitHub Actions disabled on the repo

- Reason: upstream ships 23 workflows, including production deploys, desktop releases and
  dependency bots that need their secrets. Running them here would fail or spend our minutes.
- State: Actions disabled through the API before the first push. Upstream workflows now sit in
  `app/.github/`, where GitHub does not run them. Our own CI, when needed, goes in a root
  `.github/workflows/` and Actions are switched on again only with the owner's approval.

## D-09 · 2026-11-17 · Upstream code under `app/`

The repo root holds our own docs and agent instructions, the same layout as our other projects.
Upstream changes are merged into `app/` with a subtree merge: [tech/upstream-sync.md](../tech/upstream-sync.md).
Upstream push is disabled locally (`git remote set-url --push upstream DISABLED`).

## D-10 · 2026-11-17 · Rename what users and the OS see, keep internal names

**Superseded on 2026-11-18 by D-14.**

Phase 1 renames the product name, icons, app id, URL protocol, home directory, CLI name and any
visible text. Internal package names (`@superset/*`), import paths and internal identifiers stay.

- Reason: renaming thousands of imports would make every upstream sync conflict.
- Revisit if we stop syncing with upstream.

## D-11 · 2026-11-18 · Per-project config folder: `.organon`

Organon reads and writes its per-project config only in `<project>/.organon/` (`config.toml`,
`config.local.toml`, setup and teardown scripts). It does not fall back to `.paradev` or
`.superset`.

- Reason: the official app keeps its per-project config in `.paradev` in the same repositories
  ([packages/shared/src/project-config/constants.ts L1–3](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/shared/src/project-config/constants.ts#L1-L3)),
  and upstream's resolver picks whichever folder has files
  ([dir.ts L28–34](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/shared/src/project-config/dir.ts#L28-L34)).
  Sharing the folder would let either app change the other's setup (hard rule 6).
- Cost: a project that already has `.paradev` needs a one-time copy to `.organon` before its setup
  scripts run in Organon.
- Chosen by the owner on 2026-11-18.

## D-12 · 2026-11-18 · Logo: a lyre

The mark is a lyre: *organon* means "instrument", and the lyre is the classic Greek one. One colour,
no gradient, so it works as app icon, favicon and stamp. Files and rules:
[brand/README.md](../brand/README.md).

- Chosen by the owner on 2026-11-18 from five drafts: isometric cube, isometric layers, lyre,
  meander, Ionic column.
- Known limit: at 16 px the strings merge; the shape still reads.

## D-13 · 2026-11-18 · Keep upstream's agent launch commands for now

Claude Code starts with `--dangerously-skip-permissions`, as upstream ships it
([builtin-terminal-agents.ts L65](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/shared/src/builtin-terminal-agents.ts#L65)),
so agents work without asking for each tool call.

- Reason: the owner chose to follow upstream for now; changing it is a separate decision.
- Risk: an agent can run any command in its worktree without a prompt. The worktree isolates files,
  not the machine.
- Revisit when role agents arrive (phase 4), where the deployer must stop for the owner's yes.
- Revisited 2026-11-18 (D-20): kept. Role agents get their approval gate from per-role `ask` rules,
  which still prompt in this mode.

## D-14 · 2026-11-18 · Hard fork: rename everything, stop merging upstream

Organon no longer merges upstream Paradev. Everything is renamed, not only what users see: package
scope `@superset/*` becomes `@organon/*`, `SUPERSET_*` environment variables become `ORGANON_*`,
and identifiers, comments, file and folder names drop Paradev and Superset. Supersedes D-10 and the
merge procedure of D-09.

- Reason: the owner wants a clean codebase. A full rename and upstream merges cannot live together:
  `app/` had 3,170 files naming Paradev or Superset, and upstream made 726 commits touching 8,857
  files in the 30 days before our copy, so every merge would conflict.
- Cost: upstream fixes and features no longer arrive by themselves. The `upstream` remote stays for
  reading; a fix worth having is ported by hand.
- Kept as is: the copyright line in `app/LICENSE.md` (hard rule 3), and every Paradev or Superset
  hostname until step 3 of phase 1 removes them; renaming those blindly would point at domains we do
  not own.
- Removed with it: the apps Organon never runs and the desktop does not depend on (`marketing`,
  `mobile`, `web`, `docs`, `agent-worker`, `gate`, `realtime`, `review-host`, `usercontent`), and
  upstream's CI in `app/.github/`. `apps/api` and `apps/relay` stay until step 4 no longer needs them
  as a reference.
- Claude Code hooks: with `ORGANON_HOME_DIR`, Organon writes its own hook entries in
  `~/.claude/settings.json` beside the official app's. Neither app treats the other's entries as its
  own, and each set does nothing outside its own app's terminals.
- Chosen by the owner on 2026-11-18.

## D-15 · 2026-11-18 · The API runs inside the app, on loopback, for one local user

The desktop main process serves the API the app and the host service already call, at
`NEXT_PUBLIC_API_URL` (default `http://127.0.0.1:4890`), from
`app/apps/desktop/src/main/lib/local-api/`. On first launch it creates one user, one organization
and a session token in `<app home>/local-identity.json` (mode 0600), writes the token to the app's
own token file, and the app opens with no sign-in screen.

- Reason: the host service is a separate process that calls the API over HTTP, so the stub cannot
  be in-process only (finding of 2026-11-18); a real tRPC router with superjson keeps the wire
  format the clients expect, batched and streamed.
- What it answers: the 18 procedures of the baseline plus `user.me`,
  `v2Project.findByGitHubRemote`, and the auth routes (`get-session`, `token`,
  `get-full-organization`, `set-active`, `sign-out`) and `/api/desktop/version`. Every other
  procedure fails with tRPC `NOT_FOUND`.
- Security: it listens only on the loopback address and answers data only to the session token or
  a JWT it signed (HS256, secret in the identity file).
- Plan reported as `pro`, so no paywall hides a local feature. Cloud screens (automations, tasks,
  pages, the getting-started card, "Organon anywhere") are hidden.
- Onboarding (2026-11-18): a new local user starts not onboarded, so the welcome screens
  (terminal or chat, first project) show once; the choice, the language and the finish time are
  kept in `local-identity.json`.
- Removed with it: `apps/api`, the Neon and cloud setup scripts, and Postgres from the dev setup.
  Packages only the API ran (`auth`, `trpc`, `db`, `email`, `sandbox`) stay for their types until
  they are cut loose.

## D-16 · 2026-11-18 · Project folders come from the repository's parent folder

The sidebar groups projects into folders named after the directory that holds each repository:
`~/Projects/doa-sas/perizinan-bali` shows under `doa-sas`. Folders collapse, a project can be
moved to another folder by hand, and a folder can get a display name. The grouping lives in the
local SQLite database, not in localStorage (`app/apps/desktop/AGENTS.md`: entity-keyed data belongs
in SQLite).

- Reason: the owner's projects are already filed by organisation on disk, so the tree needs no
  setup. Chosen by the owner on 2026-11-18 over folders made by hand.
- Built 2026-11-18 on `feat/project-folders` (`3059827`, [#2](https://github.com/viko-nexus/organon/pull/2)): local-db migration `0061`, router
  `projectFolders`, folder header in the sidebar, "Move to folder" in the project menu.

## D-17 · 2026-11-18 · A folder that holds repositories imports them, not `git init`

When the owner opens a folder that is not a git repository, Organon looks for repositories up to
two levels inside it. If it finds some, the dialog lists them with checkboxes and imports each
chosen one as its own project. `git init` stays as the secondary action, and a folder with no
repositories inside gets the old "Initialize git repository?" dialog.

- Reason: the owner picked `~/Projects/doa-sas` to add its projects and was asked to run
  `git init` on it. That folder holds 9 repositories directly and 7 more one level deeper
  (`flowdealing`, `inventaset`, `mankop`, `siprodev`), counted on 2026-11-18. Turning the parent
  into a repository would have made it one project that holds the others.
- Scan limits: two levels, at most 200 repositories, and it skips hidden folders,
  `node_modules` and the inside of a repository.
- **Changed 2026-11-26 by phase 12 (D-77).** `git init` is no longer offered here. A folder with no
  repositories inside opens as it is, with no dialog. A folder that holds repositories still lists
  them, and the secondary action now opens the folder itself without git. "Create new project"
  makes a plain folder as well. "Initialize git" in the workspace's Changes tab turns either into
  a repository later. Evidence: [#147](https://github.com/viko-nexus/organon/pull/147).
- The imported projects fall into the sidebar folders of D-16 by their own parent folder, so
  `doa-sas/siprodev/siprodev-app` shows under `siprodev`, not `doa-sas`. Nested folders are not
  built.
- Built 2026-11-18 on `feat/import-repo-folder` (`b1008c6`, [#3](https://github.com/viko-nexus/organon/pull/3)): `findChildRepos` in the
  host service, the `childRepoPaths` field on `project.findByPath`, the checklist in
  `GitInitConfirmDialog`.

## D-18 · 2026-11-18 · Automations run in the app, on a schedule, while Organon runs

Automations are stored in the local SQLite database and started by a scheduler in the Electron
main process, which calls this machine's host service the way the cloud dispatcher called it
through the relay. Only schedule triggers are offered.

- Reason: their cloud dispatcher is a Paradev service (hard rule 1). The host service is stopped
  when the app quits (`host-service-coordinator.ts` on `before-quit`), so a scheduler there would
  not outlive one in the main process, and the main process already serves the local API and opens
  `local.db`.
- Schedules run while Organon runs; closing the window keeps it running on macOS. A run more than
  ten minutes late (Organon closed, Mac asleep) is recorded once as missed and not run later.
  Chosen by the owner on 2026-11-18.
- Event triggers (GitHub, Slack, Linear, Sentry, webhook and the others) need a public address or
  their cloud integrations, and stay hidden. So do cloud hosts, environments, machine sizes,
  "Create with AI" and the `organon automations` CLI.
- Open windows refresh run lists through a nudge socket the local API now serves, the job their
  realtime service did.
- Built 2026-11-18 on `feat/local-automations` ([#4](https://github.com/viko-nexus/organon/pull/4)): steps in
  [phase-02-local-automations.md](../plan/phase-02-local-automations.md), last commits `f41797f`
  (UI) and `5b3c6d8` (nudges). Checked end to end in the dev app: "Run now", a due schedule and a
  missed run.

## D-19 · 2026-11-18 · Remote access is Screen Sharing over Cloudflare Mesh, or Tailscale

The owner reaches this laptop's Organon from another computer with macOS Screen Sharing over a
private network. Cloudflare Mesh is the default; Tailscale is the other choice, picked in Organon's
settings. Organon shows whether the Mac is reachable and can keep it awake while plugged in. The
host service is not exposed.

- Reason: the earlier plan (host service behind Cloudflare Tunnel and Access, used by a desktop
  Organon on another machine) needs remote-host support the app does not have without their relay;
  `host.roster` answers an empty list locally. Screen Sharing needs no app change to reach the
  laptop. Chosen by the owner on 2026-11-18 after comparing four options.
- Mesh over a Tunnel route: the laptop's LAN address changes between networks; Mesh gives each
  enrolled device its own address
  ([device-to-device](https://developers.cloudflare.com/cloudflare-one/setup/replace-vpn/device-to-device)).
- Cloudflare over Tailscale as the default: Tailscale's free Personal plan is for non-commercial use
  ([pricing](https://tailscale.com/pricing)); Cloudflare's Zero Trust free plan covers 50 users at $0
  ([plans](https://www.cloudflare.com/plans/sase-zero-trust.md)). Tailscale stays selectable because
  it is already installed.
- Address clash: Tailscale holds `100.64.0.0/10` on this laptop, which contains Mesh's default
  `100.96.0.0/12`, so the Mesh device range moves to `10.250.0.0/24` and the device profile includes
  only that range.
- Plan: [phase-03-remote-access.md](../plan/phase-03-remote-access.md).

## D-20 · 2026-11-18 · Role agents are Claude Code agents with per-role permission rules

Five roles (Developer, Product, Business Analyst, Tester, Deployer) start from Organon as custom
agents running `claude --dangerously-skip-permissions --agent <role> --settings <role rules>`. Each
role's file says what it does. Its rules file holds the hard limits: `ask` rules stop merge, deploy
and server actions for the owner's yes, and `deny` rules keep roles out of files they must not
change. The Deployer also runs a security check before merge: `/security-review`, a dependency audit
and gitleaks on the PR's own commits.

- Reason: roadmap phase 4 step 1 asks for roles without code changes. Claude Code already runs a
  session as an agent (`--agent`) and loads extra settings per session (`--settings`). Its ask and
  deny rules still apply under `--dangerously-skip-permissions`
  ([permission modes](https://code.claude.com/docs/en/permission-modes)), so the gate needs no
  change to how Organon launches Claude (D-13). Chosen by the owner on 2026-11-18 over hooks in
  the agent file, whose `"ask"` under that mode the docs do not confirm, and over instructions
  alone, which nothing enforces.
- The role files are global (`~/.claude/agents/`), and a project can override one with its own
  `.claude/agents/<role>.md`. Their source and an install script live in this repository under
  `roles/`.
- Security sits in the Deployer, not in a sixth role, so every release passes it without an extra
  manual step. It may become its own role if the trial shows many findings.
- Limit: Bash rules match command text, so the same program run another way can slip past. The gate
  guards against mistakes; it is not a sandbox.
- All five roles are tried on real work for a week, and the result decides roadmap step 2.
- Plan: [phase-04-role-agents.md](../plan/phase-04-role-agents.md).

## D-21 · 2026-11-19 · Organon ships the role agents and edits their persona, skills and memory

Organon carries the default files of the five role agents (D-20) and writes any that are missing into
the Claude config dir when it starts, never over a file the owner changed. A Claude role's page in
Settings › Agent commands edits its persona, skills and memory scope, and resets the role, permission
rules included, to the shipped default. Every default role keeps memory per project and out of git
(`memory: local`), and gets a short list of skills.

- Reason: the owner asked for skills, persona and memory on every agent, "Hermes-like", editable and
  resettable from Organon (2026-11-18). Claude Code already has the parts: the agent file body is the
  persona, and its frontmatter has `skills` and `memory`
  ([sub-agents](https://code.claude.com/docs/en/sub-agents)). So Organon edits the agent file and runs
  no agent of its own; Hermes Agent is not installed.
- Skills are also written into a generated section of the persona, because Claude Code does not
  preload `skills` for an agent run with `--agent` (finding in
  [phase-04-role-agents.md](../plan/phase-04-role-agents.md)).
- `roles/agents`, `roles/settings` and `roles/install.sh` are removed; the defaults live in
  [role-defaults.ts](https://github.com/viko-nexus/organon/blob/7d345962b/app/packages/host-service/src/terminal-agents/claude-roles/role-defaults.ts#L24).
- Git does not ignore `.claude/agent-memory-local/` by itself. On this laptop the owner's global
  excludes file (`~/.gitignore_global`) lists it since 2026-11-19, so a role's notes are not
  committed by mistake in any project.
- Scope: the editor is for Claude roles only. Roles of other providers keep a name and extra
  arguments (PR [#11](https://github.com/viko-nexus/organon/pull/11)).

## D-22 · 2026-11-19 · Agents are defined once and run on the providers that can gate them

An agent (Developer, Product, Business Analyst, Tester, Deployer, or one the owner adds) is defined
once in Settings › Agent commands › Agents, with an Active switch and a "Runs on" choice of
providers. Running on a provider adds a role row under it (D-20, PR
[#11](https://github.com/viko-nexus/organon/pull/11)), so the workspace bar's provider menu lists it.
Only providers whose launcher keeps the agent's persona, skills and permission gate can be picked;
today that is Claude.

- Reason: the owner wants agents and providers shown apart, with each active provider using the
  active agents (2026-11-19). They chose this over showing every agent on every active provider.
  - Codex and Gemini set persona, skills and permissions in their own ways, and neither gate is
    tested yet.
  - Organon starts Codex with `--dangerously-bypass-approvals-and-sandbox`. A Deployer copied onto
    Codex would merge and deploy without asking.
- Data: `host_roles` (key, label, enabled, order) and `host_agent_configs.role_key` (migration 0040).
  The agent's persona stays in the Claude agent file (D-21).
- Next: Gemini (installed, 0.68.0), then Codex (needs installing, with the owner's yes). Each is made
  pickable only after its ask gate is shown to hold.

## D-23 · 2026-11-19 · Clicking a project opens its folder

Clicking a project's name in the sidebar opens the project folder as it is, the way an editor
opens a folder: the project's oldest local workspace (made on first use), with the Files tab shown
in the right sidebar. The project's icon became the button that shows or hides its workspace list.

- Reason: the owner wants a VS Code-like explorer of the project folder (2026-11-19).
  - A worktree workspace holds only committed files. perizinan-bandung has a single empty commit
    (`14fa751`), and every file is untracked, so its "Development" worktree showed only `.git`.
  - A local workspace is the project's own checkout, so its Files tab lists everything, `.env`
    included. The file listing has no hidden-file filter.
- Chosen by the owner over a separate folder button. Two alternatives were rejected:
  - A project page without a workspace: the file API is scoped to a workspace.
  - A tree inside the left sidebar: too large a change to the sidebar.
- No server change: the local workspace is made with the existing `workspaces.create`
  (`checkout: "local"`).
- Code:
  - [open-folder action](https://github.com/viko-nexus/organon/blob/cfbe236dd/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/components/DashboardSidebar/components/DashboardSidebarProjectSection/hooks/useDashboardSidebarProjectSectionActions/useDashboardSidebarProjectSectionActions.ts)
  - [project row](https://github.com/viko-nexus/organon/blob/cfbe236dd/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/components/DashboardSidebar/components/DashboardSidebarProjectSection/components/DashboardSidebarProjectRow/DashboardSidebarProjectRow.tsx)
- Limit: a project whose folder is gone, or that is on a detached HEAD, cannot get a local workspace.
  The click then shows the standard "Couldn't create workspace" screen with the reason.
- Note: `.env` contents show in plain text in the file viewer. Keep that in mind while the screen is
  shared (D-19).

## D-24 · 2026-11-19 · The file tree sits left of the file; agents can sit on the right

Two layout changes asked by the owner on 2026-11-19, for an editor-like reading layout:

1. **The file tree is always on the left of the open file**, with no setting. The file view lays out
   tree, then file, the way an editor's explorer does, and the path breadcrumb starts at the file's
   left edge.
2. **Settings › Appearance › Agent position: Left (default) or Right.** It picks the side of every
   workspace that holds the agent area (terminals, chats, the preset bar). Files, changes and the
   browser take the other side. With Right, a workspace reads
   `[Projects] [Tree | File] [Agents]`, like VS Code with a chat panel on the right.

- Reason: the owner reads code more easily with the tree on the left and the file on the right, and
  wants the agents beside the code on the right without losing the old layout.
- Chosen by the owner: the tree is fixed on the left (a tree setting was offered and declined); the
  agent position is a setting.
- How:
  - The choice is the `agentAreaSide` field of the existing v2 user preferences row, a fixed-size
    value, so it fits the localStorage policy in `app/apps/desktop/AGENTS.md`.
  - The layout is mirrored with CSS (`flex-row-reverse`), so switching sides does not remount the
    terminals or the file area. The resize handle, the slide animation, the title bar tab slots and
    the card corners follow the side.
  - Internal names (`rightPaneArea`) are unchanged; only what is drawn moves.
- Checked in the dev app over CDP on 2026-11-19: both positions, resize, Expand, the collapsed
  projects sidebar and a browser tab moving with its area.

## D-25 · 2026-11-19 · Browser links open in a new tab, not a split

A link that a web page opens in a new tab (`target="_blank"`) now opens in a **new browser tab right
after the current one**, in the pane area's existing tab bar, and that tab is shown. A Cmd+click or
middle click opens the tab **behind** the current one, as Chrome does. The link's right-click menu
gains "Open Link in New Tab" (behind); "Open Link as New Split" stays for when a split is wanted.

- Reason: the owner found that every such link split the browser, which quickly crowds the pane
  (2026-11-19).
- Chosen by the owner over two alternatives:
  - Tabs inside each browser pane: a second row of tabs on top of the area's, and one webview per
    tab, each a full Chromium process.
  - Opening the link in the same pane: the page that held the link is lost.
- How: Electron reports how a link was opened in `disposition`; `background-tab` (Cmd+click, middle
  click) becomes a background tab. Links opened one after another from the same tab line up in the
  order they were opened, as in Chrome. The panes store's `addTab` gained `afterTabId` and
  `activate: false`; callers that pass neither behave as before.
- Unchanged: sign-in popups (`window.open` with features, OAuth URLs) stay real popup windows, so
  their `window.opener` hand-off still works.

## D-26 · 2026-11-19 · A worktree gets its main checkout's Claude context

When Organon makes a worktree workspace, it copies the main checkout's gitignored
`.claude/settings.json`, `.claude/settings.local.json` and `CLAUDE.local.md` into it, and links
`.claude/agent-memory-local/` (the role agents' `memory: local` notes) to the main checkout's
folder. On start, the host service does the same for worktrees made before this existed.

- Reason: the owner found that agents did better work in VS Code than in Organon, with the same
  Claude Code underneath (2026-11-19). A comparison of the local session transcripts showed:
  - The same model (`claude-opus-5-5`), effort (`xhigh`), Claude Code version (2.1.326),
    plugins and hooks, and global CLAUDE.md in both. Organon's chat adapter
    (`claude-agent-acp` 0.107.0) runs the `claude_code` system prompt preset with
    `settingSources: ["user", "project", "local"]`, like the CLI.
  - Auto memory was already shared: Claude Code keys it by repository, and worktree sessions
    were given the main checkout's memory folder.
  - The difference was the worktree: it holds committed files only. In chronicle-labs the
    gitignored settings (732 allowed permissions, a hook, and the setting that enables the
    project's `chronicle` MCP server) were missing, and worktree sessions made no
    `mcp__chronicle__*` calls, against up to 2,657 in one VS Code session in the main checkout.
- How: copied files are a snapshot taken when the worktree is made, and a file the worktree
  already has is left alone. Only files git ignores in the main checkout are copied, so the copy
  stays out of `git status`. The memory link gets a `/.claude/agent-memory-local` line in the
  repository's `info/exclude`, because a directory pattern does not match a symlink.
- Limits: permissions approved inside a worktree may stay in its own copy of
  `settings.local.json`. Correction (2026-11-19): Claude Code's
  [worktree docs](https://code.claude.com/docs/en/worktrees#what-worktrees-share-with-the-main-checkout)
  say the CLI saves them to the main checkout's file; Organon's chat path was not checked. Whether Claude Code resolves `memory: local`
  from the worktree or from the main checkout is not documented; the link makes both cases share
  one folder. VS Code's editor context (selection, open file, diagnostics) has no Organon
  counterpart.

## D-27 · 2026-11-19 · Office documents open in the file view, without a plugin setting

Opening a workbook, Word, slide or ODF file used to show the binary-file warning or garbled text.
Now the file view picks a viewer by extension, like it already did for images and PDF:

- Workbooks (`xlsx`, `xlsm`, `xlsb`, `xls`, `ods`) open as a read-only sheet: SheetJS parses the
  file in the renderer, with sheet tabs, merged cells, column widths and the number formats Excel
  shows. At most 1,000 rows and 100 columns are drawn. `csv` and `tsv` stay text, with the sheet
  as a second view.
- Word, slide and ODF files (`docx`, `doc`, `pptx`, `ppt`, `odt`, `odp`, `rtf` and their
  template forms) are converted to PDF by LibreOffice in the main process and shown in Chromium's
  PDF viewer. A workbook gets the same as a second "PDF" view (its print layout).
- Every document view, and the binary-file warning, offers Quick Look (`BrowserWindow.previewFile`)
  and "Open in Default App".

- Reason: the owner asked for the document support VS Code gets from extensions (2026-11-19).
  VS Code's [Office Viewer](https://github.com/cweijan/vscode-office) (MIT) renders these
  formats with SheetJS, docxjs, pptxviewjs and pdf.js. VS Code extensions cannot run in Organon,
  so the libraries and the system's own tools were weighed instead:
  - LibreOffice, already installed on this laptop, converted the owner's BoQ workbook in 1.5 s,
    but split the sheet over two pages and cut the notes. So workbooks get a sheet, and the PDF
    is only a second view.
  - Quick Look covers every format macOS previews, but in a floating panel, so it is the
    fallback, not the viewer.
- No setting: viewers are chosen by extension, and LibreOffice is found on its own (app bundle,
  `PATH`, Homebrew). Without it, converted formats show Quick Look and the default app instead.
- How:
  - SheetJS 0.20.3 is installed from [its own CDN](https://cdn.sheetjs.com/); the npm release
    stopped at 0.18.5 in 2022.
  - Conversions run one at a time with a private LibreOffice profile, so an open LibreOffice
    window does not block them. PDFs are cached in the app home under `document-preview/` by
    file content, keeping the 50 most recently used.
  - A converted view reads the file itself, so the 10 MB preview cap does not apply to it.
  - Quick Look takes its item from the key window, so the window is focused first.
- Built 2026-11-19 on `feat/document-viewers`
  ([0e52abc](https://github.com/viko-nexus/organon/commit/0e52abc94),
  [6a044fb](https://github.com/viko-nexus/organon/commit/6a044fb89)).
- Limits: the sheet shows values only, not fonts, fills, borders, images or charts, and does not
  edit. LibreOffice's PDF can differ from Word or PowerPoint. Keynote, Pages and Numbers have
  Quick Look only.

## D-28 · 2026-11-19 · The file tree keeps a fixed pixel width

The tree in the file view opens at 260 px (at least 180 px, at most 60% of the view) and keeps
its width when the view resizes. Dragging the handle sets a new width; a double-click restores
260 px.

- Reason: the tree took 35% of the view, about 400 px or more in a wide pane, most of it empty
  (owner's screenshot, 2026-11-19).
- Built 2026-11-19 on `feat/document-viewers`
  ([f0cf7b0](https://github.com/viko-nexus/organon/commit/f0cf7b08b)).

## D-29 · 2026-11-19 · xlsx workbooks are edited in Organon, recalculated with HyperFormula

xlsx and xlsm open in a workbook view that looks like Excel and can be edited. It replaces the
read-only sheet of D-27 for these two formats; xls, xlsb and ods keep it.

- Reason: the owner found the D-27 sheet unlike Excel and not editable (2026-11-19), and chose
  this over the Univer editor or editing only in the default app.
- Evidence, on a copy of the owner's BoQ workbook:
  - SheetJS's free edition reads only cell fills, and saving with it shrank `styles.xml` from
    8,515 to 1,490 bytes and dropped the logo.
  - [ExcelJS](https://github.com/exceljs/exceljs) 4.4.0 (MIT) read fonts, fills, borders,
    alignment, merges and the logo, and after an edit kept `styles.xml` (8,747 bytes), the logo
    (13,603 bytes, unchanged) and all 8 formulas. LibreOffice opened the saved file with the
    new totals.
- How:
  - ExcelJS reads and writes; [HyperFormula](https://www.npmjs.com/package/hyperformula)
    3.5.0 recalculates formulas as cells change. HyperFormula is GPL-3.0, accepted by the owner
    on 2026-11-19 because Organon is never distributed.
  - A save copies the file on disk to `document-backups/` in the app home first (50 kept),
    writes every formula's new result, asks Excel to recalculate on open, and checks the file
    revision.
  - Workbooks with macros, charts, pivot tables, shapes or form controls, tables, links to other
    workbooks, slicers or threaded comments stay read-only, because ExcelJS could lose them.
  - Unsaved edits are kept in memory by file until the app quits.
- Built 2026-11-19 on `feat/document-viewers`
  ([500de58](https://github.com/viko-nexus/organon/commit/500de58b1)).
- Limits: cell values and formulas only, no formatting, row or column changes, multi-cell
  selection, conditional formatting display, frozen panes or charts. Functions HyperFormula does
  not know keep the result saved in the file.

## D-30 · 2026-11-20 · Word, slide and ODF files are edited in LibreOffice, not in Organon

The preview of a converted document (docx, pptx, odt and the rest of D-27) gets an "Edit in
LibreOffice" button. It opens the file in the LibreOffice app; when LibreOffice saves, the file
watcher reloads the document and the preview converts the new version.

- Reason: the owner wanted docx editing (2026-11-20). Two in-app editors were tried on a copy of
  the owner's SPH letter, whose letterhead is one group of 18 shapes and 15 text boxes:
  - SuperDoc 2.x is AGPL, but its `@superdoc/docx-engine` dependency is proprietary: the license
    is accepted by installing it, forbids reverse engineering, AI analysis and benchmarking, and
    can change unilaterally. It was removed before any use.
  - [Eigenpal docx-editor](https://www.npmjs.com/package/@eigenpal/docx-editor-react) 1.9.0
    (Apache-2.0) showed the body correctly but not the letterhead, and saving dropped it:
    `header1.xml` went from 28,311 to 3,131 bytes. It was removed.
  - LibreOffice opened and saved the same file with the letterhead's shapes and text boxes intact.
- How: `open -a` the LibreOffice app bundle that `findSoffice` found (by name for a Homebrew
  wrapper). Only office documents and workbooks are accepted.
- Limits: editing happens in a separate LibreOffice window. Saving a docx there shows
  LibreOffice's own "keep format" prompt.


## D-31 · 2026-11-20 · Quota rings sit in the classic sidebar, beside Organon's own usage switch

Upstream's quota rings ([#9942](https://github.com/paradevai/paradev/pull/9942)) are ported, but
they render at the bottom of the classic sidebar: a row when it is expanded, a column when it is
collapsed. Settings → Usage always shows the "Show quota rings on sidebar" switch, and keeps
Organon's "Show usage in sidebar" switch, which upstream removed.

- Reason:
  - Upstream puts the rings on the navigation rail of its redesigned shell. Organon never shows
    that shell: [`useOrganonShell`](https://github.com/viko-nexus/organon/blob/04d9dd57f/app/apps/desktop/src/renderer/hooks/useOrganonShell/useOrganonShell.ts)
    reads a PostHog flag, and Organon's
    [PostHog client](https://github.com/viko-nexus/organon/blob/04d9dd57f/app/apps/desktop/src/renderer/lib/posthog.ts)
    returns false for every flag. On the rail alone the rings would never be seen.
  - Organon's "Show usage in sidebar" switch also controls the CPU, RAM and disk meters
    ([SidebarSystemUsage](https://github.com/viko-nexus/organon/blob/04d9dd57f/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/components/DashboardSidebar/components/SidebarSystemUsage/SidebarSystemUsage.tsx)),
    which upstream does not have.
- As upstream, the chat and terminal title menus no longer show the account usage card; the
  rings and their hover card replace it.
- Built 2026-11-20 on `feat/quota-rings`
  ([04d9dd57f](https://github.com/viko-nexus/organon/commit/04d9dd57f)).

## D-32 · 2026-11-20 · Skip upstream's workspaces on the navigation rail

Upstream's [#9835](https://github.com/paradevai/paradev/pull/9835) (Workspaces as a rail button,
with pinnable and reorderable rail sections) is not ported. The other changes held back from the
earlier upstream rounds (#9951, #9950, #9657, #9625, and custom theme CSS #9970, #9992, #9995) are
ported on `fix/port-upstream-group-3`.

- Reason: almost all of #9835 lives in the navigation rail (a pin store, `PinnableRailButton`, a
  sortable More menu, a new `rail-pins` localStorage key). Organon never shows the rail, for the
  same reason as D-31: [`useOrganonShell`](https://github.com/viko-nexus/organon/blob/a72beea92/app/apps/desktop/src/renderer/hooks/useOrganonShell/useOrganonShell.ts)
  reads a PostHog flag that Organon's client always answers with false. Ported, it would be code
  that never runs. In the classic sidebar it only changes the Workspaces icon.
- Revisit if Organon turns on the redesigned shell; that is its own project.
- The owner chose this on 2026-11-20.

## D-33 · 2026-11-20 · Antigravity chats start in accept-edits

Antigravity (`agy`) runs as a chat agent through its own ACP server, `agy acp`
([392b7f42c](https://github.com/viko-nexus/organon/commit/392b7f42c)). A new chat starts in agy's
`accept-edits` mode: file edits run without asking, commands still ask in the chat.

- Reason: agy offers no unrestricted mode over ACP (its modes are default, accept-edits, auto and
  plan, checked on agy 1.5.13), so it cannot start in full access as Claude and Codex chats do.
  `accept-edits` is what Organon's Antigravity terminal preset already uses
  ([builtin-terminal-agents.ts L244](https://github.com/viko-nexus/organon/blob/392b7f42c/app/packages/shared/src/builtin-terminal-agents.ts#L244)).
- The owner subscribes to Google AI, which Google moved from Gemini CLI to Antigravity CLI on
  2026-06-18 ([Gemini CLI README](https://github.com/google-gemini/gemini-cli)).
- The mode picker still offers the other three modes.

## D-34 · 2026-11-21 · Index every workspace of this repository with CodeGraph

New Organon workspaces of this repository build a [CodeGraph](https://github.com/colbymchenry/codegraph)
index in their setup ([.organon/setup.sh](https://github.com/viko-nexus/organon/blob/e3730bff6/.organon/setup.sh)),
and `.mcp.json` gives every agent here the CodeGraph MCP server.

- Reason: agents can ask for a symbol, its callers or its impact instead of reading whole files. On
  2026-11-21, `codegraph callers WindowChrome` answered in 0.17 s with 1.5 KB, against about eight
  grep and file reads for the same answer by hand.
- Cost: a full index of the 10,176 files takes about 40 s and about 430 MB per workspace; it is
  deleted with the worktree.
- The server is declared in `.mcp.json` because a `local` server only reaches the main checkout's
  path. Its approval lives in the gitignored `.claude/settings.local.json`, which Organon copies
  into each new worktree.
- CodeGraph runs locally with telemetry off (`--no-telemetry`, and `codegraph telemetry off` on
  this Mac). A machine without `codegraph` skips the index.
- Token use before the change is saved in `~/ccusage-baseline-2026-11-21.txt` (since 2026-11-14),
  to compare against later.

## D-35 · 2026-11-21 · Incognito browser panes share one in-memory session

"Incognito browser" opens a browser pane in the `browser-incognito` session, which Electron keeps
in memory only ([cb0c95d7f](https://github.com/viko-nexus/organon/commit/cb0c95d7f),
[e5bb3f91a](https://github.com/viko-nexus/organon/commit/e5bb3f91a)).

- Like Chrome, all open incognito panes share one session, so a sign-in carries across them. The
  session is wiped when the last incognito page closes, and is gone when the app quits.
- Nothing of an incognito pane reaches disk: no browser history, no URL or title in pane data, no
  row in the downloads list, and the saved workspace layout leaves the pane out. So incognito panes
  are not restored after a restart.
- Extensions are off in incognito, as Chrome's default is.
- The owner chose the shared session over one isolated session per pane on 2026-11-21.

## D-36 · 2026-11-21 · Messages: WhatsApp, Telegram and Google Chat as web pages in Organon

Organon gets a "Messages" page that runs the web versions of WhatsApp, Telegram and Google Chat,
each in a persistent session of its own (`persist:messages-<service>-<account>`), with unread counts
in the sidebar and the Dock and the pages' notifications shown by macOS
([71165e226](https://github.com/viko-nexus/organon/commit/71165e226),
[39b8539cf](https://github.com/viko-nexus/organon/commit/39b8539cf),
[cee8d68f0](https://github.com/viko-nexus/organon/commit/cee8d68f0),
[0bb276475](https://github.com/viko-nexus/organon/commit/0bb276475)).

- Reason: the owner wants two-way chat in these three services next to their work, without an AI in
  between, and chose web pages over native apps on 2026-11-21. WhatsApp for Mac is a Mac Catalyst
  app with no web UI or window that Organon could embed, so web pages are the only way inside the app.
- Code: the recipe runtime, the notification shim and the three recipes are adapted from
  [Ferdium](https://github.com/ferdium/ferdium-app/tree/deabf8308f37cde7d9baba5729f90d885fab3341)
  (Apache-2.0) and
  [ferdium-recipes](https://github.com/ferdium/ferdium-recipes/tree/d606edecc575a08a22f05d8f6113e8906e3d1012)
  (MIT). Each adapted file names its source and changes, and `app/THIRD_PARTY_NOTICES.md` carries
  both licenses.
- Memory: measured in the dev app with the three sign-in pages, each page took 175 to 209 MB, and
  the app went from 999 MB to 1,909 MB. With two services asleep it fell to 1,268 MB after about a
  minute. So the default mode is "Saver": a service sleeps after 5 minutes unused and wakes every
  15 minutes to fetch messages. "Always on" and "Manual" are per service.
- Services start off. Each is turned on from the Messages page or Settings › Messages.
- One window runs the webviews, so a message never loads or notifies twice.
- Messages pages write no browser history. Their sessions refuse location, MIDI, USB, serial and HID
  access.
- Not in phase 1: more than one account per service, dark mode styles, custom services.

## D-37 · 2026-11-21 · Messages: several accounts per service, and a dot for group messages

([ae1810adb](https://github.com/viko-nexus/organon/commit/ae1810adb))

- **Accounts:** WhatsApp, Telegram and Google Chat can each have up to five accounts, each in its own
  session (`persist:messages-whatsapp-2`, …). Reason: the owner uses more than one WhatsApp number.
  The limit keeps memory bounded: a page took 141 to 209 MB in the dev app, and seven pages brought
  the dev app to 2,224 MB.
- Extra accounts are named "WhatsApp 2", "WhatsApp 3" until renamed. Removing one logs it out and
  deletes its data. The first account of a service is only switched off. A notification shows the
  account name as its subtitle.
- **Badge:** the number counts direct chats; when only groups or spaces have new messages, a dot shows
  instead, in the sidebar, the service strip and the Dock. "Direct chats and groups" still counts
  groups in the number. Muted WhatsApp chats give no dot, since muting means no reminders. The owner
  agreed on 2026-11-21 after seeing Google Chat spaces with unread messages and no badge.

## D-38 · 2026-11-21 · Messages: clean caches, keep sign-in; show the account photo

([59eb683c4](https://github.com/viko-nexus/organon/commit/59eb683c4),
[83864fbc0](https://github.com/viko-nexus/organon/commit/83864fbc0))

- **Storage:** the owner's installed WhatsApp session held 485 MB on 2026-11-21: HTTP cache 187 MB,
  CacheStorage 134 MB, `blob_storage` 104 MB, IndexedDB 32 MB. Settings › Messages shows each
  account's disk use and cache.
- **Clean cache** clears the HTTP, code, GPU and CacheStorage caches only. IndexedDB, localStorage and
  cookies hold the sign-in and chats, so they stay. Checked in the dev app with a signed-in WhatsApp:
  86 MB became 62 MB and WhatsApp stayed signed in without a new QR scan.
- By default an account whose cache is over 500 MB is cleaned when it wakes, before its page loads.
  Reason: the owner's disk often fills up.
- `blob_storage` is not cleaned: Electron has no API for it.
- **Photo:** a recipe reports the account's own photo. Main takes it only from the service's photo
  hosts (WhatsApp's `*.cdn.whatsapp.net` and `pps.whatsapp.net`, Google's `*.googleusercontent.com`)
  or as image data of at most 512 KB, stores it at 64 px, and deletes it on log out. Phase 1 reads
  the photo for WhatsApp only. Telegram and Google Chat keep their logo, as the owner chose on
  2026-11-21.
- **Google Chat photo, added 2026-11-21** at the owner's request
  ([3efcd75b5](https://github.com/viko-nexus/organon/commit/3efcd75b5)): read from the Google bar's
  account image (`img.gbii`). In Google Chat that account button has no link, so the image class is
  the hook; checked on the owner's signed-in page in the dev app. Telegram keeps its logo.

## D-39 · 2026-11-21 · Mail: a light IMAP/SMTP client, signed in with email and password

Organon gets a "Mail" page for Gmail, Yahoo and email on the owner's own domain at Hostinger
([67f47533e](https://github.com/viko-nexus/organon/commit/67f47533e) and the commits after it on
`feat/mail`).

- Reason: the owner wants email next to their work, light, and signed in with an address and a
  password. A native client over IMAP/SMTP needs no web page per account, unlike Messages.
- Sign-in: Hostinger mail takes its mailbox password
  ([Hostinger](https://support.hostinger.com/en/articles/1575756-how-to-get-email-account-configuration-details-for-hostinger-email)).
  Gmail and Google Workspace refuse a password alone since Google ended "less secure apps"
  ([Google Workspace Updates](https://workspaceupdates.googleblog.com/2023/09/winding-down-google-sync-and-less-secure-apps-support.html)),
  so they take an app password ([Google](https://support.google.com/mail/answer/185833)); Yahoo
  likewise ([Yahoo](https://help.yahoo.com/kb/SLN15241.html)). Outlook needs OAuth
  ([Microsoft](https://learn.microsoft.com/en-us/exchange/clients-and-mobile-in-exchange-online/deprecation-of-basic-authentication-exchange-online))
  and is left for later.
- The provider is found from the domain, or from the domain's MX records for a custom domain, with
  no third-party lookup. Passwords are kept encrypted with the OS keychain key (`safeStorage`).
- Light: one IMAP connection per inbox idles for the unread count and new-mail notifications; a
  second one opens only while the user reads or acts and closes after two idle minutes. An email is
  parsed only when opened, and no mailbox is copied to disk. This runs in the main process rather
  than a separate one, to avoid another Node process.
- Safety: an email is shown in a frame that runs no scripts, under a Content-Security-Policy that
  loads nothing from the internet until the user shows images, so tracking pixels stay off.
- Libraries: `imapflow` 2.11.0, `mailparser` 3.14.2 and `nodemailer` 10.3.1, MIT-style licences,
  each at least two weeks old when added. The editor reuses TipTap, already in the app.
- Checked against the owner's Google Workspace account on 2026-11-21: sign-in with an app
  password, new mail through IDLE (unread and Dock badge), a formatted send and reply, bulk mark
  and delete, and removal of every test email.
- Account strip, added 2026-11-21 at the owner's request
  ([b0009d8f9](https://github.com/viko-nexus/organon/commit/b0009d8f9)): with two accounts the
  folder list stacked every folder of both. The Mail page now has a strip like Messages (all
  inboxes, one avatar per account with its unread count, add account, settings), and the folder list
  shows only the chosen account.

## D-40 · 2026-11-21 · Sidebar project folders nest as on disk; the icon rail shows one button per folder

Changes D-16. Folders were named after each repository's direct parent, so `doa-sas/flowdealing`,
`doa-sas/siprodev` and the others sat beside `doa-sas` instead of inside it
([fd9108257](https://github.com/viko-nexus/organon/commit/fd9108257)).

- Reason: the owner wants the tree to read like VS Code's explorer, and the many identical project
  icons in the collapsed sidebar told the projects apart poorly. Chosen by the owner on 2026-11-21
  over moving projects into one flat folder by hand.
- Tree: folders follow the disk from the common projects folder down, with the folders in between
  even when they hold no repository; subfolders come before projects. The common folder is worked
  out per home area (`/Users/me/Projects`), so a project outside it, such as
  `~/.organon/projects/demo`, does not push every other folder down a level
  ([901a02870](https://github.com/viko-nexus/organon/commit/901a02870)). Saved names, collapsed
  state and "Move to folder" keep working, because they are keyed by the folder's path.
- With the owner's projects (read-only preview on 2026-11-21): Doa SAS holds Flowdealing,
  Inventaset, Mankop and Siprodev, and ForecastInn holds Luxso Dashboard.
- Icon rail: one button per top-level folder, with its initials, a colour from its path, and the
  strongest agent status inside. Hovering shows its subfolders, projects and workspaces; a click on
  a workspace opens it.
- Project dropdowns follow the same tree (added 2026-11-21 at the owner's request): the new
  workspace and session composer, automations, task runs, the project filter, environment links
  and terminal preset targeting. Each folder is a group headed by its path, such as "Doa SAS /
  Flowdealing"; names are sorted inside a group, and a folder name finds its projects in search.

## D-41 · 2026-11-21 · Builds are signed with a local self-signed certificate, not trusted system-wide

macOS asked for the login keychain password on the first start after every install, to reach the
"Organon Safe Storage" key that encrypts mail passwords. An ad-hoc signature makes each build a
different app to the keychain; a stable certificate makes them one
([docs/tech/build.md](../tech/build.md#code-signing)).

- Chosen by the owner on 2026-11-21 over marking the certificate trusted for code signing (option
  1) and over keeping ad-hoc builds and clicking "Always Allow" after each install (option 3).
  Marking it trusted was also refused by Claude Code's safety check as weakening security.
- How: the certificate "Organon Local Signing" lives in the login keychain, usable by
  `/usr/bin/codesign` only. electron-builder's custom `mac.sign` hook signs with it by SHA-1
  through `@electron/osx-sign`, with identity validation off, so no trust setting changes.
- Checked on a build: `Authority=Organon Local Signing`, designated requirement
  `identifier "com.vikonexus.organon" and certificate leaf = H"6df5…3e54"`, and `codesign --verify
  --deep --strict` passes. Hardened runtime and entitlements are kept for the app and its helpers.
- Not for distribution: Gatekeeper does not trust a self-signed certificate.

## D-42 · 2026-11-21 · Upstream operations docs are removed; server and billing code is kept for now

An audit on 2026-11-21 found "paradev" 255 times in 34 tracked files. The installed app has none.
Chosen by the owner the same day, after weighing a later commercial release with our own servers.

- Removed, because they describe upstream's own hosted service and would be rewritten for ours
  anyway:
  - `app/plans/20261026-app-domain-move.md`;
  - `app/docs/organon-staging.md` and `app/docs/deploy-workflows.md`;
  - `app/docs/runbooks/incidents.md` and the `incident-triage` skill;
  - the `refresh-compare-pages` command;
  - `app/docs/pages/review-pane-ui/`;
  - `app/SECURITY.md` and `app/CODE_OF_CONDUCT.md`.
  The references to them in `app/AGENTS.md`, `CONTRIBUTING.md`, `docs/environment-variables.md`
  and the `db-migrations` skill were dropped.
- Kept findable: the tag
  [`upstream-cloud-reference`](https://github.com/viko-nexus/organon/tree/upstream-cloud-reference)
  points at [e24180f76](https://github.com/viko-nexus/organon/commit/e24180f76), the last commit
  with them ([docs/tech/upstream-sync.md](../tech/upstream-sync.md)).
- Sample hosts in `origin-list.ts`, its test and `chrome-cookie-import.test.ts` are now
  `example.com`.
- Kept as guards:
  - `app-identity.test.ts`, `own-domains.test.ts` and `cli/src/lib/auth.test.ts`. They check that
    upstream hosts are not ours, and that an upstream root domain does not change the local
    redirect.
  - The fork's history in `AGENTS.md`, `README.md` and `docs/`.
- Held until there is a decision on running our own servers, since billing, email and cloud
  sandboxes may come back with our domains:
  - `app/packages/email`;
  - the billing test in `app/packages/trpc`;
  - `app/packages/db/src/seed-desktop-notices.ts`;
  - `app/packages/sandbox`.
- A commercial release would need its own decision: `AGENTS.md` says Organon is "never sold or
  distributed", and a release needs an Apple Developer ID signature, since D-41's certificate is
  not trusted by Gatekeeper.

## D-43 · 2026-11-21 · Chats are kept three months after their last activity

`chat.db` held every chat in full: messages, reasoning and tool output, which can include tokens or
file contents. On 2026-11-21 it was 170 MB with 106 chats on this laptop. The host now deletes a chat
with no activity for longer than the owner's setting, three months by default.

- Chosen by the owner on 2026-11-21 (default three months).
- Setting: Settings › General › "Keep chat history": 1 month, 3 months, 6 months, 1 year or
  forever. Stored in `host_settings.chat_retention_days` (host migration 0041); empty means three
  months, 0 means forever.
- When: a minute after the host service starts, then once a day.
- What is kept: running chats, and chats the last shutdown cut off that wait for the resume
  prompt.
- A purge rewrites the file (`VACUUM`), so the deleted text does not stay on disk.
- Not covered: the agents' own transcripts, such as Claude Code's in `~/.claude/projects`, which
  each provider keeps itself.

## D-44 · 2026-11-21 · 9Router is a Claude-based provider, started with Organon on this Mac

The owner asked for 9Router ([decolua/9router](https://github.com/decolua/9Router), 0.5.15
installed with npm) as a provider "like Claude or Antigravity", using the accounts they log in to,
and connected when Organon opens.

- **What it is:** 9Router is a local proxy, not a coding agent. It answers Claude Code's
  `/v1/messages` on `http://127.0.0.1:20128` and sends each request to an account logged in in its
  dashboard.
  - Checked on 2026-11-21: with no account logged in it answered
    "No active credentials for provider", without asking the client for a key.
- **Provider:** the "9Router" provider is a row on the Claude preset (`presetId: "claude"`), with
  `ANTHROPIC_BASE_URL` set to 9Router. So Claude's hooks, resume, fork and chat apply.
  `ANTHROPIC_AUTH_TOKEN` is a placeholder, so Claude Code does not send the owner's own Claude
  login to 9Router. Organon adds the row once when 9Router is installed, and does not add it again
  after the owner removes it.
- **Start and stop:** Organon starts `9router --no-browser --skip-update --host 127.0.0.1` when it
  opens. It never binds to the network (9Router's default is `0.0.0.0`), and it does not start a
  second one when one already answers. On quit it stops only the one it started.
  - Logs go to `logs/9router.log` in the app's data folder.
  - Settings › General › "Start 9Router with Organon" turns this off, and "Open dashboard" opens the
    page where accounts are logged in.
- **Not checked:**
  - Which 9Router model Claude Code's own model names map to once accounts are logged in.
  - Whether using a subscription login through a third-party proxy fits Anthropic's or OpenAI's
    terms.
  - 9Router sees every prompt and file that passes through it.

## D-45 · 2026-11-21 · Organon adds the owner's answer rules to every Claude session it starts

Asked for by the owner: Claude must answer in short sentences, give an overview and a
recommendation, back claims with facts, and not over-promise. Scope chosen by the owner the same
day: Claude sessions started by Organon only. `~/.claude/CLAUDE.md` is left alone, so Claude in VS
Code or a plain terminal is unchanged.

- **Text:** Settings › General › "Instructions for Claude". The default is the rule set above.
  - Stored in `host_settings.claude_instructions` (host migration 0042). Empty means the default; an
    empty string means none.
  - "Restore default" brings the default back.
- **Terminal:** every Claude-preset launch (Claude, 9Router and the role agents) gets
  `--append-system-prompt-file <host data>/claude-instructions.md`. The file is written at each
  launch.
  - Checked with `claude -p` on 2026-11-21: asked whether its instructions contain "Never
    over-promise", it answered YES with the file and NO without.
- **Chat:** `claude-acp` chats send `_meta.systemPrompt.append`, which claude-agent-acp 0.107.0
  turns into the `claude_code` preset plus the text. This applies on new and resumed sessions.
  - Checked through Organon's own `AcpAdapter` and the adapter: YES with the instructions, NO
    without.
- **Not covered:** chats on the older pre-ACP `claude-code` harness, which new chats no longer use.

## D-46 · 2026-11-21 · Usage shows 9Router's accounts and quota; the leaderboard card is removed

Asked for by the owner: the owner's 9Router runs on a server, and Organon's Usage page showed
nothing for it. The owner chose both a dashboard link (A) and the quota itself (B), and chose to
remove the leaderboard card rather than point it at a GitHub repo, since Organon is private and
its star buttons are turned off.

- **Server:** Usage › 9Router has a server setting: an address and the dashboard password.
  - The address follows the `ANTHROPIC_BASE_URL` in the 9Router agent's command, so the server
    is set in one place. Without that agent it is this Mac's `http://127.0.0.1:20128`.
  - An address typed in the dialog wins over the agent's. Saving the agent's own address, or this
    Mac's, keeps Usage following the agent. Changed the same day after the owner found Usage
    still on `127.0.0.1` while the agent used the server.
  - The password is encrypted with the OS keychain key (`nine-router-secrets.json`, the same
    scheme as mail passwords). It is stored per address, so it is only sent to the server it was
    saved for.
  - The 9Router provider itself still runs Claude Code through this Mac's 9Router; the setting only
    covers the dashboard and quota.
- **A, dashboard link:** "Open dashboard" opens `<address>/dashboard`.
- **B, quota:** Organon logs in with `POST /api/auth/login`, lists accounts with
  `GET /api/providers` (9Router strips their keys and tokens), then reads each account with
  `GET /api/usage/:id`. It reads at most every 5 minutes, like the other providers.
  - These are the dashboard's own endpoints, read from the
    [v0.5.104 source](https://github.com/decolua/9router/tree/v0.5.104/src/app/api), not a
    documented API, so a 9Router update can change them.
  - 9Router locks logins after failed attempts. Organon never retries a password the server
    rejected, and waits out a lockout before logging in again.
- **Checked on 2026-11-21:**
  - Unit tests cover the parsing and the login, lockout and session-expiry cases.
  - The dev app was run against a stand-in server with the v0.5.104 response shapes. Three
    accounts showed: Claude Code and GLM with their quota bars, and Codex with its message.
  - Not yet checked: the owner's own server, which needs the owner's password.
- **SSO sign-in (added 2026-11-21):** the owner's 9dev server is shared and run by DevOps, so
  its dashboard password is not available. Its login is Google SSO, with password and SSO both
  enabled (`GET /api/auth/status`).
  - **Sign-in:** when the server offers OIDC, Usage shows its own button (here "Sign in with
    Google"). The button opens `<server>/api/auth/oidc/start` in an Organon window. The window
    uses its own session (`persist:nine-router-signin`) and presents itself the way the browser
    panes and Messages do (`presentAsChrome`), so Google accepts the sign-in.
  - **Session:** Organon keeps the dashboard's `auth_token` from that session. It lasts 24 hours
    (`setExpirationTime("24h")` in 9Router's `dashboardSession.js`).
  - **Renewal:** when the session ends, Organon tries once to renew it in a hidden window, which
    works only if Google still remembers the owner without input. If that fails, Usage asks to
    "Sign in again". A failed renewal is not retried on every poll.
  - **First release bug:** after Google's 2-step check, the window stayed "loading". A trace of
    the sign-in in the dev app showed the document load after the check cancelled
    (`net::ERR_ABORTED`). The app-wide `will-navigate` guard sends any page-started http(s)
    navigation in a non-webview window to the system browser.
  - **Fix:** the sign-in window is marked like a pane's sign-in popup
    (`allowInPlaceNavigation`), so it navigates in place.
  - **Checked after the fix (dev app):** with the owner's Google session from the first attempt,
    the sign-in finished on its own. Usage then listed the 9dev accounts (Claude Code, OpenAI
    Codex, Zai GLM, Xiaomi) with their quota. Whether the quiet renewal after 24 hours works is
    still not verified.
- **Leaderboard card:** removed from Usage. Its collapsed-state key is in `DEAD_KEYS`. The
  leaderboard section in Settings › Account and its auto-publish are unchanged.

## D-47 · 2026-11-21 · Lighter background: Messages wakes briefly, caches, the usage worker and unwatched chat agents are bounded

Asked for by the owner: Organon felt heavy. Measured with macOS `footprint` 10 minutes after start.
CPU was low (about 1.7%); memory was the cost, about 2.4 GB in all:

| Part | Memory |
|---|---|
| 4 Messages pages (3 WhatsApp, 1 Google Chat) | about 1,180 MB |
| Main window | 311 MB |
| host-service | 299 MB |
| Main process | 243 MB |
| Everything else | about 400 MB |

- **Messages:** saver mode woke each service to check for messages, then kept it loaded for the
  whole idle time (15 minutes in the owner's settings).
  - **Fix:** a wake while the service is off screen now sleeps after 3 minutes
    (`BACKGROUND_WAKE_MS`), or sooner if the idle time is shorter. Showing the service makes it
    a normal wake again.
  - The owner also set sleep after 5 minutes, waking every 60 minutes.
- **Browser cache:** the browser panes' HTTP, code and Cache Storage caches had reached 623 MB
  with no limit.
  - **Fix:** they are cleared at start once over 300 MB, as Messages does. Sign-ins, cookies and
    site data stay.
- **Open chats:** each open chat kept its agent running until the chat was closed: the adapter
  (about 65 MB) plus the `claude` process (217–256 MB), with nothing stopping it when idle.
  - **Fix:** the host checks every minute and stops an agent that has rested for 10 minutes
    (`UNWATCHED_AGENT_STOP_MS`) while no chat pane showed it. "Rested" means status `idle`, not
    busy, nothing queued and no background tasks. "Shown" means a pane is subscribed to its
    stream. The chat stays open.
  - **Getting it back:** a pane that shows the chat again starts the agent itself, resuming the
    same agent session. This path is in `AcpChatPane` and is the one used after a restart.
    "Send to agent" into a stopped chat starts it again first (`continueSession`) and then sends.
  - **Not tested live, at the owner's choice.** Covered by unit tests only. To check after
    installing: leave a chat out of view for more than 10 minutes, see its `claude` process
    end, then open the chat and send a message.
- **Re-measured after the fixes (installed build, 26 minutes after start, no open chat agents):**
  every Organon process together came to about 1,170 MB, against about 2,400 MB before. The
  largest were a renderer (305 MB), the main process (221 MB) and the main window (196 MB);
  host-service was 68 MB. The moment and the use differ from the first measurement, so the
  comparison is indicative, not exact.
- **Measured, not a problem:**
  - **Main window JS:** heap 77 MB after GC in the dev app, localStorage 0.09 MB. These are not
    the problem.

## D-48 · 2026-11-21 · Every provider reads the same in Usage, and a first account is the agent's own sign-in

Asked for by the owner: Claude Code, Codex, Antigravity and 9Router offered different account
actions, and Codex showed a separate profile while Claude Code and Antigravity showed their own
sign-ins. The owner asked for one consistent set across every provider, including 9Router and
providers not signed in.

- **Same sections:** every quota provider (Claude Code, Codex, Grok, Antigravity, OpenCode) has a
  section, signed in or not. An empty one shows its empty state.
- **Same actions:** each section has **Add account**, and each account has the same menu,
  **Switch sign-in…** and **Remove…**. An action that cannot run is shown disabled with its
  reason:
  - Remove on an agent's own sign-in (Claude Code's Keychain login): that sign-in is used outside
    Organon too.
  - Antigravity, Grok and OpenCode sign in from their own app or CLI. `agy help` lists no login
    command, and grok and opencode are not installed here.
- **First account = own sign-in:** when an agent has no sign-in of its own, Add account signs in
  to that own (system-default) login, for example `codex login` with no `CODEX_HOME`. Only later
  accounts become separate Organon profiles. Checked: `codex login status` said "Not logged in"
  for `~/.codex` and "Logged in using ChatGPT" for the Organon profile `~/.codex-eksant-gmail-com`.
- **9Router:** the section has Add account (SSO when the server has it, else the password
  dialog). Organon's own sign-in shows as a card with Switch sign-in… and Remove…; Remove signs
  out (the SSO session, the saved password and the SSO mark) without changing 9Router.

## D-49 · 2026-11-22 · Servers can be added in Organon; they go to an included file, not into ~/.ssh/config itself

Asked for by the owner: "nambah server jg bisa di halaman server. seperti nambah email atau chat
di sidebar". Until now a server had to be typed into `~/.ssh/config` by hand.

- **Where it is written:** Organon writes each server as a Host block to `~/.ssh/config.d/organon`
  (0600) and, the first time only, backs up `~/.ssh/config` to
  `~/.ssh/config.organon-backup-<date>` and puts one line at its top:
  `Include ~/.ssh/config.d/organon`. The rest of the owner's config is not changed.
- **Why at the top, in its own file:** ssh keeps the first value it reads. Checked with `ssh -G`
  (OpenSSH_10.3p1) on test configs:
  - a block appended after `Host *` with `User root` connected as `root`, not the user typed in
    the form;
  - the same block in an Include on the first line kept its own user and port, still got the
    `Host *` defaults it does not set, and changed nothing for the other hosts;
  - an Include of a file that does not exist is ignored.
- **What Organon may remove:** only the servers in its own file. Hosts the owner wrote stay
  hide-only.
- **Keys and passwords:** the form picks a key pair already in `~/.ssh` or leaves ssh's defaults.
  "Install key" runs `ssh-copy-id` in Organon's terminal panel; the password is typed there and
  goes to ssh, and Organon does not keep it.
- **Evidence:** unit tests for the validation, the Host block, the Include line, removal and the
  file writer (in a temporary folder); a dev-app run that added and removed a test server on the
  real `~/.ssh`, after which the config was restored byte for byte.

## D-50 · 2026-11-22 · Servers read in the background for alerts; Organon can open at login

Asked for by the owner: "lanjut keduanya [alerts and nginx/Traefik] lalu tambahkan auto run /
start saat OS start / restart di halaman setting".

- **Background readings (changes the MVP rule "readings only while the page is open"):** while
  Servers and **Notify me about server problems** are on (the latter on by default), the main
  process reads the shown servers every 5 minutes, the first time 60 s after start. Each reading
  also updates the page's data and the sidebar badge.
- **Alerts on change only:** the first reading is a baseline. Then one notification per server
  and reading lists what changed: offline after 3 failed readings in a row and back online, a
  container that turns unhealthy or restarting and recovers, a running container that stops (with
  its exit code), a web server unit that leaves or returns to active. Clicking it opens the
  server. A state that holds raises nothing again.
- **Web servers:** the reading asks systemd for nginx, apache2, httpd, caddy, traefik and haproxy
  units (`systemctl show`, no sudo) and the page also lists containers whose image is a proxy
  (traefik, nginx, caddy, haproxy, envoy, openresty, nginx-proxy-manager). A `failed` unit makes
  the server Warning. The card shows only when the server has one.
- **Open at login:** Settings › General › Open Organon at login uses Electron's
  `app.setLoginItemSettings`; macOS is the source of truth (`getLoginItemSettings`), and a
  "requires approval" status points the owner to System Settings › Login Items.
- **Evidence:** unit tests for the alert rules, the monitor, the web parsing and the login-item
  state; a dev-app run where the sidebar badge changed from a background reading without the
  Servers page open, the Web servers card listed nginx or proxy containers on four real servers,
  and Open at login switched on and off.

## D-51 · 2026-11-22 · Links in Mail and Messages open in a panel in Organon

Asked for by the owner: "review halaman email dan message: carikan solusi kl klik link maka buka
browser dari organon bukan external browser". The owner chose a panel beside the page, like the
Servers terminal, over a separate window or a workspace tab.

- **Before:** Mail sent a clicked link to the default browser
  ([MailBody.tsx L36-41](https://github.com/viko-nexus/organon/blob/c3fd33b28/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/mail/components/MailBody/MailBody.tsx#L36-L41)),
  and so did a Messages page opening a link in a new window
  ([messages-sessions.ts L40-47](https://github.com/viko-nexus/organon/blob/c3fd33b28/app/apps/desktop/src/main/lib/messages/messages-sessions.ts#L40-L47)).
- **Now:** both go through one main-process function. A web link (http or https) opens in a panel
  on the right of the Mail or Messages page: back, forward, reload, the page title and address,
  "Open in your browser", and close; its width can be dragged. A second link replaces the page;
  a popup inside the panel opens in the panel. `mailto:` and other schemes keep going to the OS.
- **Isolation:** the panel uses its own session, `persist:organon-links`, so sign-ins made there
  persist but stay apart from WhatsApp, Telegram and Google Chat. It refuses every permission
  except full screen and clipboard writes, and its downloads go through the usual download
  manager.
- **Choice:** Settings › Browser › Links in Mail and Messages: "Panel beside the page" (default)
  or "Default browser". With no window open to show the panel, a link goes to the default
  browser.
- **Evidence:** unit tests for the link check and the setting; a dev-app run where a page in a
  Messages webview called `window.open`, the link loaded in the panel and not in the default
  browser, in-panel navigation and Back worked, a second link replaced the page, the Mail path
  opened its link in the panel, Close removed the webview, and the setting saved both ways.

## D-52 · 2026-11-22 · Links open as tabs in the page header; Antigravity's lapsed token is stale, not expired

Asked for by the owner after D-51: "kl browser pas diklik muncul di tab gimana menurutmu? kl
disamping kurang enak liatnya", and "cek kenapa antigrafity perlu sign-in, ada solusi biar aktif
seperti codex atau claude?".

- **Tabs (the new default):** a link from Mail or Messages opens as a tab in the page header,
  after the page's own tab (the Messages account name, or Mail). The page shows full width with
  the same toolbar as the panel. Switching back to the page's tab shows it again; every tab stays
  loaded until closed, at most six per page (the oldest closes first). Closing the tab on screen
  shows its left neighbour, which for the first link tab is the page. On Messages the service
  strip stays visible and the service's webview is hidden while a link tab is in front of it.
- **Choice:** Settings › Browser › Links in Mail and Messages now offers "Tab in the page"
  (default), "Panel beside the page" and "Default browser". The first version's saved choice
  (`organon`) reads as a tab.
- **Antigravity:** Organon reads Antigravity's token from the Keychain and treated an access
  token past its expiry as a lost sign-in. Google access tokens last about an hour; Antigravity
  renews it from its refresh token when it next runs, as Claude Code does. With a refresh token
  present the card now says "Refreshes when Antigravity next runs" and keeps the last quota it
  read. Organon does not renew the token itself: that needs Antigravity's own OAuth client ID and
  secret, which would mean acting as Antigravity. Claude Code and Codex look active because their
  CLIs run often, not because Organon refreshes them.
- **Evidence:** unit tests for the tab rules, the setting and the token classes; a dev-app run
  where two links from a Messages page opened as header tabs, the page's webview hid behind them
  and came back, a closed tab went back to the page, the panel mode still worked, and the
  Antigravity card read "Refreshes when Antigravity next runs".
- **Follow-up (same day):** after a chat with Antigravity renewed its token, the card kept "Refreshes
  when Antigravity next runs" for up to ten minutes: the host caches every provider's quota for
  5 minutes and the page asked every 5 minutes. Now, while the cached Antigravity account is
  lapsed, the host reads Antigravity alone again at most every 30 s (a Keychain read, and the quota
  call only once the token is live), and the page asks every minute. Claude and the others keep
  the 5-minute cache, so Anthropic's endpoint is not polled more often.
- **Gemini has no ring because Google sends none:** with a live token,
  `retrieveUserQuotaSummary` answered with one group only, "Claude and GPT models" (`3p-weekly`).
  No Gemini bucket came back for this account, so Organon has no Gemini number to show.


## D-53 · 2026-11-22 · Cloud account settings are hidden; servers count a recent restart as failing

Asked for by the owner: "lanjut perbaiki F-1 sampai F-5, F-7 dan F-8 lalu prosedur deploy", and
during the round "perbaiki juga change foto profile failed". Findings:
[phase-06-qa-findings-2026-11-22.md](../plan/phase-06-qa-findings-2026-11-22.md).

- **Hidden, not deleted:** Settings › Mobile, Organization, Teams, Integrations, Billing and
  API Keys need the upstream cloud account, which Organon does not have (hard rule 1). They are
  no longer offered in the settings sidebar, search or command palette, and a visit to any of
  their routes goes to Account before the page loads, so none of their cloud calls runs. The page
  code stays: removing it would touch the paywall, sidebar cards and onboarding, which still link
  to these routes. Those links now land on Account; removing them is an open item (F-10).
- **Recent restart = failing:** a running container counts as failing when Docker shows it started
  less than two minutes ago, at least two minutes after it was created and after the server
  booted. A crash loop therefore stays "failing" between its restarts. A container counts as
  recovered only after two readings in a row without a failure. F-11, added later the same day:
  Docker's `RestartCount` rises only when the restart policy restarts a container, and a manual
  start or restart, a daemon restart or a reboot sets it back to 0
  ([container.go](https://github.com/moby/moby/blob/8b0c45e42959ea5322cfb33bfb97a40ed64d4a07/daemon/container/container.go#L691-L692)).
  So a recent start with a count of 0 is not failing on screen, and the monitor counts a
  container as failing when its count went up since the last reading, or when it had started
  again at two readings in a row (that also catches restarts made from outside Docker, such as
  autoheal, which keep the count at 0). A reading without a count neither clears nor raises a
  failure.
- **Profile name and picture are local:** the local API keeps them in the identity file. The
  picture is scaled to 256 pixels and stored as a data URL; the JWT keeps no picture, so
  host-service requests stay small.
- **Evidence:** unit tests per finding; the dev-app run and the installed build in the round
  document.

## D-54 · 2026-11-22 · A sleeping Messages service with unread wakes sooner

Asked for by the owner: "badges chat telat atau ga update ketika saya balas chat di hp, tp di
Organon masih counted yg lama".

- **Cause:** in Saver mode a service sleeps after 5 idle minutes and wakes every 15
  ([settings.ts L63-64](https://github.com/viko-nexus/organon/blob/ed26e4e82d865ad7945c3fcc55549a898306307d/app/apps/desktop/src/shared/messages/settings.ts#L63-L64)).
  While it sleeps its last badge stays
  ([serviceActions.ts L34](https://github.com/viko-nexus/organon/blob/ed26e4e82d865ad7945c3fcc55549a898306307d/app/apps/desktop/src/renderer/lib/messages/serviceActions/serviceActions.ts#L34)),
  so a chat read on the phone kept its count for up to 15 minutes.
- **Change:** a sleeping service whose badge shows a count or a dot wakes every 5 minutes instead
  of the configured interval. It also wakes when the owner comes back to Organon after at least a
  minute in another app, if it had slept at least a minute before that return. It wakes as a
  background check, so it sleeps again after 3 minutes. Unread the badge does not show (muted
  WhatsApp chats under the "direct" scope) does not count, so a service only wakes sooner while
  there is a number or dot to clear.
- **Return, not focus:** the main process watches window focus across all Organon windows. Moving
  focus between a page and a web view inside Organon does not count as a return.
- **Not changed:** the badge of a sleeping service is not hidden or dimmed; a service in Manual
  mode never wakes on its own.

## D-55 · 2026-11-22 · A Rust + TypeScript rebuild may be built beside Organon

Asked for by the owner: "aturan 7 di agents.md di longgarkan, kita ga memindahkan tp membuat yg
sama dgn rust" and "kita bukan memindahkan tp buat sama persis dgn rust + typescript (atau
react-vite TS)".

- **Change:** hard rule 7 in `AGENTS.md` no longer forbids Rust. A second app with a Rust core and
  a React + Vite TypeScript UI may be built to match Organon feature for feature.
- **Not changed:** Organon is not migrated. `app/` stays TypeScript and Organon stays the app in
  use until the rebuild matches it. Hard rules 1 to 6 apply to the rebuild: no Paradev servers or
  branding, the MIT notice kept for copied code, private, and its own app id, URL protocol, data
  folder and ports.
- **Still true from D-06:** the agents, not the shell, use most of the memory, and a Rust shell
  still needs a web engine. On macOS Tauri uses WebKit, not Chromium
  ([webview versions](https://v2.tauri.app/reference/webview-versions/)), so the browser pane's
  DevTools Protocol control and Chrome extensions have no equivalent there.
- **Evidence:** [app-rs/analysis.md](../app-rs/analysis.md), with a
  `rust-anything analyze` run on `app/` at `0233ef1` and the vendor docs it cites.
- **Next:** nothing is built until the owner answers the open questions in that analysis; then
  the spikes it lists come first.

## D-56 · 2026-11-22 · The rebuild keeps Chromium in the app and lives in app-rs

The owner's answers to the open questions of D-55: "browser pane jangan dihilangkan. fitur
kendali agent dan ekstensi tetap ada. Chromium wajib jalan di aplikasi termasuk CEF", a Node or
Bun process for the Claude SDK is allowed "atau menurut kamu yg terbaik dan ga menghilangkan
fitur", code in a folder next to `app/`, docs in their own folder under `docs/`, and the name
stays "Organon".

- **Decided:** Chromium runs inside the rebuild, and the browser pane, agents driving it over the
  DevTools Protocol, and Chrome extensions all stay. CEF is allowed. Code goes in `app-rs/`, docs
  in `docs/app-rs/`.
- **Proposed, waiting for the owner's yes:**
  - A thin Electron shell with a Rust core
    ([browser-engine.md](../app-rs/browser-engine.md#recommendation-option-5)). It is the only
    option that keeps extensions in the browser pane today: an embedded CEF browser is always
    Alloy style, and Alloy supports only the extension APIs the PDF viewer needs. Stock CEF builds
    also have no H.264 or AAC, which Electron ships.
  - `chat-runtime` stays TypeScript in its own process, started by Electron as host-service is
    today, so no agent feature is lost and no separate Node or Bun binary ships.
  - The name "Organon Next" and ids ending in `next` while both apps run, then the plain
    "Organon" ids once the rebuild matches Organon ([README.md](../app-rs/README.md#name-and-ids)).
- **CEF later:** re-checked when Tauri's CEF runtime is stable, CEF supports extensions in an
  embedded pane, and the codecs are solved.
- **Evidence:** [app-rs/browser-engine.md](../app-rs/browser-engine.md), with CEF, Tauri and
  Electron sources dated 2026-11-22 or earlier.

## D-57 · 2026-11-22 · Organon Next is an Electron shell with a Rust core

The owner's answers after the browser-engine research: the goal is "ringan dan stabil", nothing
may be dropped, and the browser pane stays as it is today ("ga boleh ada yg lentur"); "setuju
semua, spike host-service rust"; and the name "Organon Next".

- **Architecture:** a thin Electron shell keeps windows, web views, the browser pane, extensions,
  the DevTools Protocol bridge and OS hooks in TypeScript. A Rust core takes host-service,
  terminals, git, files, the database, process control and the local API. The UI stays React +
  Vite. Agents stay in a TypeScript process started by Electron
  ([browser-engine.md](../app-rs/browser-engine.md#recommendation-option-5)).
- **Why not a Rust shell:** on macOS an embedded CEF browser is always Alloy style, without
  extensions, and stock CEF has no H.264 or AAC. Electron keeps every browser feature as it is.
- **Name and ids:** "Organon Next", `com.vikonexus.organon.next`, `organon-next://`,
  `~/.organon-next`, its own ports. It takes the plain "Organon" ids only when it matches Organon
  and the owner says so ([README.md](../app-rs/README.md#name-and-ids)).
- **First spike, done the same day:** part of host-service in Rust used 4.1 to 4.5 MB beside the
  Node host-service's 195 to 267 MB (two runs) on the same 17 workspaces, and read the same refs
  for all 15 non-session workspaces. It covers a slice of host-service's work, not all of it
  ([spike-host-service.md](../app-rs/spike-host-service.md)).
- **Evidence:** the spike's code at
  [`7353a63`](https://github.com/viko-nexus/organon/tree/7353a637bb7095648facc5d3d87c4206e2a8f88b/app-rs/crates/host)
  and the measurement in the spike doc.

## D-58 · 2026-11-22 · host-service moves to Rust behind a front door

The owner's answers on how to move the rest of host-service, all four as recommended.

- **Front door:** the Rust host owns the host port from the start. Procedures ported to Rust are
  answered there; the rest go to the original host-service behind it. The app works at every
  step, and the share answered by the original only goes down.
- **"The same":** the same tRPC output once random ids, timestamps and durations are normalized,
  and exactly the same error messages and codes. Proved by recording the original and replaying
  the cases against Rust; each skipped pointer is written down with a reason.
- **Scope:** everything Organon's UI can reach is ported. Code that looks cloud-only (`sandbox`,
  `teleport`, `mobile`, `/desktop`) is checked, listed with evidence, and left out only with the
  owner's yes.
- **Protocol:** the Rust host speaks the UI's protocol, tRPC 11 `httpBatchStreamLink` with
  superjson, so the UI does not change and fast answers do not wait for slow ones.
- **Checkpoints:** the owner's go-ahead after each wave.
- **Evidence:** [host-port-plan.md](../app-rs/host-port-plan.md), with wave 0's results.


## D-59 · 2026-11-23 · How wave 2 writes are ported and proved

The owner approved the wave 2 plan and its three open points ("setuju semua").

- **Proof for a write:** each call runs from the same starting database and folders, restored
  before every call. A case keeps the answer and what the call changed: rows per table (rowid
  included), files per folder, and messages on `/events`. Fresh ids read `<uuid-N>`, numbered
  across the answer and the changes, and times inside the call read `<now>`. Rust must match all
  of it, on scratch copies only.
- **Atomic, then the original:** a Rust write procedure commits its database writes in one
  transaction. On any error nothing is committed and the call goes back to the original, so a
  failure behaves exactly as the original's, partial writes included.
- **Kept as the original does it:** `filesystem.deletePath` with `permanent: false` deletes for
  good, as the original does. Fixing it in Organon is a separate task.
- **Later waves:** the writes that send events (`tagFolders.upsert`, `tagFolders.delete`,
  `workspace.update`) wait for `/events` in wave 4; terminals, workspaces, agents, cloud and `gh`
  calls wait for waves 3 to 6.
- **Evidence:** the survey and the harness in
  [host-port-plan.md](../app-rs/host-port-plan.md#wave-2-local-writes).

## D-60 · 2026-11-24 · Organon runs on the Rust front door, on by default

The owner chose the three options recommended for Milestone A ("Aktif + saklar file", "Ya, lewat
front door", "3 hari kerja").

- **On by default.** After the install, the desktop starts the front door in front of
  host-service. Creating `~/.organon/next-front-door-off` and restarting Organon turns it off. It
  also falls back to host-service alone when the binary is missing or its health check fails.
- **The CLI goes through it.** host-service writes the front door's address in its manifest,
  so `organon` takes the same path as the desktop.
- **Trial:** three working days of real work. It passes with no 5xx or panic from the front
  door, no freeze, the expected fallback rate, and memory measured.
- **Evidence and steps:** [milestone-a.md](../app-rs/milestone-a.md).


## D-61 · 2026-11-24 · Take ideas from OpenBot, not its code

The owner and Claude went through eleven OpenBot features one at a time, against Organon's current
state. What was agreed for each is in [phase-10-openbot-ideas.md](../plan/phase-10-openbot-ideas.md).

- **Ideas, not code** (replaced by [D-92](#d-92--2026-12-12--openbot-code-and-prompts-may-be-copied-settings-follow-openbot) on 2026-12-12). OpenBot is licensed under PolyForm Noncommercial 1.0.0
  ([LICENSE](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/LICENSE)),
  and Organon is used for business work. We copy no OpenBot code, catalog entries, agent prompts
  or assets, and we write our own code for each idea.
- **Agent prompts.** Of three options (write our own on the same structure; buy a commercial
  licence, then copy; start from permissively licensed collections), the owner chose the first.
- **Performance first.** No new always-on window, timer or connection, except the chat-bot
  connections the owner turns on (D-62). Each item is measured before and after with the resource
  journal, and an item that raises idle memory needs the owner's yes.
- **Not taken:** OpenBot's always-on notch window on every display (Organon shows its pill only
  when there is news), the agent dock window, OpenBot's cloud services, and the `bloub` avatars
  (they recreate the x.ai bot avatar). Automatic memory summaries are a setting, off by default.

## D-62 · 2026-11-24 · Agents answer chats: a Telegram bot, then WhatsApp through an unofficial client

This changes D-36 for bots only. The Messages pages stay as they are, without an AI in between.

- **Telegram first**, through the official Bot API ([docs](https://core.telegram.org/bots/api)). The
  bot is made in Telegram with @BotFather, so the user installs nothing. Only accounts the owner
  allows can give work.
- **WhatsApp through an unofficial client**, as Hermes Agent and OpenBot do, not the official Cloud
  API. Reason: the Cloud API needs a Meta Business account, number verification and a public webhook
  ([Cloud API](https://developers.facebook.com/docs/whatsapp/cloud-api)), which the owner finds too
  complex.
- **Risk:** WhatsApp's terms forbid reverse engineering its services and unauthorised access, also
  through automated means ([terms](https://www.whatsapp.com/legal/terms-of-service)), so the linked
  number may be banned. Hermes Agent's docs give the same warning
  ([whatsapp.md](https://github.com/NousResearch/hermes-agent/blob/20fe5a9bba5cb1cfc9d493e69441596c18eddb86/website/docs/user-guide/messaging/whatsapp.md)).
- **Guards:** the app explains the risk before a number is linked and the owner confirms once; it
  advises a dedicated number; the bot never writes first, sends no bulk messages and answers only
  allowed contacts and groups; a broken link after a WhatsApp protocol change is shown, not hidden.
- **Licence:** Baileys is MIT and depends on GPL-3.0 `libsignal`. Organon is never distributed, so
  the GPL's conditions on distribution do not come into play (a reading of the licence, not legal
  advice).

## D-63 · 2026-11-24 · If Organon is sold: developers worldwide, the app and not the AI, no chat data

Selling is not decided yet, and AGENTS.md's "never sold or distributed" stays until the owner says
go. These are the owner's choices for when it is sold; the plan and its prerequisites are in
[phase-11-commercial-release.md](../plan/phase-11-commercial-release.md).

- **Buyers:** developers worldwide.
- **What is sold:** the application. Buyers bring their own AI accounts or keys; Organon resells no
  model access.
- **Privacy:** Organon records no chats or AI output and uses nothing for training or any other
  purpose.
- **Model, proposed:** a free local app, paid features unlocked by a licence, and later paid hosted
  servers. Paradev and OpenBot both charge for unlocked features and for servers they run; OpenBot
  also charges for commercial use.
- **Payments, proposed:** a Merchant of Record (Polar first, Lemon Squeezy second), because Stripe
  accounts in Indonesia process no cross-border transactions
  ([Stripe Indonesia FAQ](https://support.stripe.com/questions/indonesia-faq)).
- **Repo and brand (added 2026-11-24):** this repo stays for research and testing until Organon is
  stable. The product is then made in a new repo under an organisation of its own, with a brand name
  not yet in use, chosen after the features are done.

## D-64 · 2026-11-25 · Token savings come from Organon's own features first, not bundled outside tools

The owner asked whether Organon should ship tools such as rtk and codegraph, so that agents save
tokens on any laptop. The owner's concern: depending on outside tools whose saving has not been
measured.

- **Measured on this Mac.** rtk reports 610.9K tokens saved over 7,669 commands, all time
  (`rtk gain`). In the last 7 days alone, the agents on this Mac processed 7,179M tokens, 98.7% of
  them cache reads of the chat context. One chat made 2,828 model calls at about 490K tokens each.
  The cost comes from context size times steps, not from command output.
- **Decision.** Bundle neither tool for now. rtk is Apache-2.0 and codegraph is MIT, so either could
  be bundled later. codegraph's process used about 865 MB here, against the performance-first rule.
  Organon's own answer to the main cost is the token hint and "Continue in a new chat"
  ([#118](https://github.com/viko-nexus/organon/pull/118)). Per-project usage
  ([#117](https://github.com/viko-nexus/organon/pull/117)) lets us measure the effect.
- **Revisit** when the usage pages show a saving we can attribute to a tool, measured before and
  after on comparable work.

## D-65 · 2026-11-25 · The Workspaces page opens or closes every group at once

The owner asked for an expand / collapse all button on the Workspaces page (2026-11-25): with a
dozen project groups, opening them one by one was slow.

- **How.** One button beside Display in the filter bar reads "Collapse all", or "Expand all" once
  every group is closed. It hides when the list is flat (no grouping).
- **State.** Status groups keep their collapse in the existing persisted project-meta store, as
  before. Project, host and creator groups still collapse for the session only, now in a small
  in-memory store the list and the button share, so nothing new reaches localStorage
  (`app/apps/desktop/AGENTS.md`). The group holding the open workspace stays open, as before.

## D-66 · 2026-11-25 · A new project workspace opens on its files, with a chat beside them

The owner asked that a new workspace open like a project folder does (D-23): the file tree and
file on one side, an AI chat on the other, instead of a bare agent area (2026-11-25).

- **Chosen by the owner:** keep the "What should we build next?" composer for the prompt, agent,
  worktree or local checkout and branch, and change only what opens afterwards. Skipping the
  composer was offered and declined: each click would make a worktree and branch with defaults.
- **How.** On submit, the composer asks for the Files tab with the same intent the sidebar's
  project row uses, then navigates. The workspace page shows Files in the right sidebar and, when
  no agent was launched from the prompt and the agent area is empty, opens a new chat there. An
  agent launched from the prompt brings its own chat. With Agent position Right (D-24) this reads
  `[Tree | File] [Chat]`.
- **Not changed.** Sessions (no project) and cloud workspaces open as before. If the server gives
  the workspace another id, the request moves to that id.

## D-67 · 2026-11-25 · "New folder" makes a real folder in the projects root; only an empty one is renamed on disk or deleted

The owner asked for a way to make a new folder at the root of the sidebar's Projects tree, and to
edit or delete it (2026-11-25). Changes D-40, where every folder came from a project's path.

- **Chosen by the owner:** a real folder on disk, over a grouping that lives only in Organon.
- **Where.** "New Folder" in the Projects header's add menu makes the folder in the projects root:
  the folder the top-level folders sit in (`~/Projects` on this Mac), worked out from the
  projects' paths. Each folder row also has a + button on hover that makes a folder inside it
  (added 2026-11-25 after the owner looked for one on the Doa SAS row and found only the pencil). The sidebar shows it even while it is empty. Projects go in by cloning or
  creating them there, or with "Move to folder" (sidebar only, as before).
- **Edit.** The pencil renames a folder made here on disk while it is empty (only Finder's
  `.DS_Store` inside). Once it holds anything, and for every other folder, the pencil sets a display
  name as before: renaming on disk would move the repositories inside it.
- **Delete.** Only a folder made here shows a delete button. It moves the folder to the macOS Trash,
  where it can be put back, and refuses a folder that holds anything on disk or still shows
  projects moved into it by hand.
- **Safety.** Every path must be inside the home folder; a name is one plain segment (no `/`, `\`,
  `:`, no leading dot, at most 100 characters); an existing name is refused, never overwritten.
- **Storage.** Local SQLite: column `created_in_app` on `project_folder_settings`
  (migration `0065`).

## D-68 · 2026-11-25 · An open workspace says which one it is: in the title bar and in the sidebar

The owner opened a workspace from the Workspaces page and could not tell which one it was: no name
showed anywhere, and its row in the sidebar sat inside collapsed folders (2026-11-25). Both fixes
below were the owner's choice.

- **Title bar.** The start of the title bar row above the agent area reads
  `[project icon] Project › Workspace · branch`. The branch is left out when it only repeats the
  workspace name; a session shows its name alone. It stays while the Files side is expanded.
- **Sidebar.** The folders and the project that lead to the open workspace show open, so its row
  (already highlighted) is on screen and scrolls into view. This is display only: the saved
  collapse state does not change. A revealed row closed again by hand stays closed until another
  workspace is opened; opening one (or coming back) reveals afresh.

## D-69 · 2026-11-25 · An empty folder made with New Folder can open as a project, by its Open Chat button

The owner made a folder (`doa-sas/skemaplus`) and clicked it to chat with an agent and see its
files, but no "local" workspace appeared: a folder is only a group, and a chat or file list belongs
to a project's workspace (2026-11-25). Extends D-67.

- **How.** The "Open Chat" button on a folder made with New Folder that still shows nothing
  inside it runs the existing folder import on that path. A click on the folder only opens and
  closes it (changed 2026-11-26 at the owner's request: a plain folder must not be asked about git). It asks the usual "Initialize git repository?" question;
  on yes, the host runs `git init` with an empty first commit and adds the folder as a project
  named after it. Its local workspace then opens on its files with a chat beside them (D-23, D-66).
- **After.** The folder shows as that project (with its "local" workspace), no longer as an empty
  folder. A folder that already holds projects or folders still opens and closes as before.
- **Why not without git, yet.** Workspaces, the Files tab and chats are built on a project's git
  checkout; the import path with its empty first commit is the existing, tested way to give a plain
  folder one. Opening a plain folder with no git, as VS Code does, is proposed in
  [phase 12](../plan/phase-12-plain-folder-workspaces.md).
- **Changed 2026-11-26 by phase 12 (D-77).** "Open Chat" now adds the folder as it is, with no git
  question: its local workspace opens on its files with a chat beside them, and Changes offers
  "Initialize git" instead.

## D-70 · 2026-11-26 · Server cards show the space left and the host's address

On the Servers page the owner read the third ring as total storage used. It was the used share of
the fullest partition, which could be a small `/boot` (2026-11-26). What the owner needs is the
space left, and the server's IP.

- **Disk ring.** The middle shows the space left ("67 GB"), as `df` reports it (Available). The
  ring still fills with the used share and colours as before. The label reads "Disk free", or
  "Disk free /data" for a disk other than `/` (renamed from "Available" on 2026-11-26 at the
  owner's request, in the words a technician reads on a dashboard). The disk is the fullest one that holds data: `/boot`
  and `/boot/efi` are left out unless they are all there is. The detail page lists the space left
  for every disk.
- **Address.** Each card and the detail header show the address the alias connects to, from
  `ssh -G <alias>`. ssh resolves the owner's own config (Include, Match, HostName) without
  connecting, so it also shows for a server that cannot be reached.
- **Health is unchanged.** Warning at 90% and critical at 98% of any disk, `/boot` included.

## D-71 · 2026-11-26 · The chat suggests the next prompt, with the chat's own agent

The owner asked for Claude Code's greyed-out next-prompt suggestion in Organon's chat, for every
provider (2026-11-26). The running-agents count it also asked about already existed: the
"Subagents · N" and "Background · N" chips above the composer.

- **How.** When a reply finishes while the chat is open, host-service runs the chat's own agent CLI
  once, headless, with its small model where it has one: Claude haiku, Codex gpt-5.6-luna, Gemini
  flash, and Antigravity's `agy -p`. It gets only the last user message and the end of the reply,
  and answers one short message or NONE. The composer shows it greyed out while empty; Tab puts it
  in to send or edit.
- **Tools off.** The reply can carry text from a fetched page or file, so the run has no tools or
  read-only ones: Claude `--tools ""` (MCP already off), Codex `--sandbox read-only`, Gemini
  `--approval-mode plan`, Antigravity `--mode plan` (flags checked with each CLI's `--help`).
  opencode, pi and mastracode are read-only already; any other preset gets no suggestion.
- **Checked on this Mac** with the real CLIs and those flags: Claude haiku answered in 3.6 s,
  Codex in 5.8 s and Antigravity in 11.1 s, each with a fitting next message in the user's
  language. Gemini was not run.
- **Limits.** At most two suggestion runs at once; a third is skipped. Only a completed turn
  counts (a cancelled one leaves a partial reply), and only a reply begun after the chat opened.
  Tab in an empty composer takes the suggestion, so Tab no longer moves focus out of it then.
- **Cost.** One small-model call per reply seen in an open chat. Opening an old chat costs nothing.
  On by default (owner's choice), off in Settings › Behavior › "Suggest the next prompt".
- **Not in the CLI.** A terminal agent draws its own screen, so Organon cannot put text in it.
  Claude Code's CLI has its own suggestion.
- The CLI runner the workspace naming used is now shared (`headless-agent.ts`), unchanged in
  behaviour.

## D-72 · 2026-11-26 · File, folder and project icons follow VS Code's vscode-icons

The owner asked for the icons in the projects sidebar and the file tree to look like VS Code with
the vscode-icons extension (2026-11-26). Chosen by the owner: both the sidebar and the file tree,
and a project drawn as a folder.

- **Source.** Mappings from `vscode-icons-js` 11.6.1 (MIT, last published 2023), artwork from
  Iconify's `@iconify-json/vscode-icons` 1.2.100 (set version 13.0.0, Nov 2026). They replace
  `material-icon-theme`. `generate-file-icons.ts` writes one SVG per icon, a `sprite.svg` for the
  tree and the lookup manifest: 803 icons, 666 file names, 788 extensions, 370 folder names. The
  dark-theme variant is used where the tables name a light one.
- **Licence.** Iconify lists the set as MIT, pointing at vscode-icons' licence. The vscode-icons
  README is reported (search summary, not read first-hand) to put the icon artwork under CC BY-SA.
  Organon is private; if it is ever distributed (phase 11), credit vscode-icons and check this.
- **File tree.** Every file name and extension the manifest knows now uses vscode-icons over
  Pierre's own icons. Pierre draws only a chevron for a folder, so CSS adds the folder icon after
  it (open when expanded, typed by name such as `src`), and moves file icons one column right so
  names line up as in VS Code.
- **Sidebar.** Folder rows show a folder icon (open when expanded). A project shows VS Code's
  workspace-root folder icon instead of the GitHub avatar; a custom project icon still wins.

## D-73 · 2026-11-26 · A link clicked in chat opens a new browser tab, never over an open page

The owner asked that a link clicked in a chat open a new browser tab instead of replacing the URL of
the browser tab already open (2026-11-26). A plain click used to reuse the unpinned browser in the
active tab of the right pane area.

- A web link from chat now shows the tab that already has that URL, or opens a new browser tab.
  Without the right pane area it opens a new tab instead of the current one.
- Terminal links keep the old behaviour (reuse the browser in the active tab); the owner asked
  about chat only. Pull request links still open the PR pane.

## D-74 · 2026-11-26 · Server detail matches the card; a high load raises the status

The owner found the server detail page unclear (2026-11-26): the disk sizes showed only on hover,
the "Fullest disk" chart was the used share while the card shows the space left, and hermes-pm read
"Healthy" with a red load ring (load 11.7 on 2 CPUs). Both changes below were the owner's choice.

- **Detail page.** Rings: CPU, RAM, "Disk free" (the same disk as the card), Swap when there is
  some, and "Load (15 min) · N CPU". The chart is labelled "Disk used". Each disk row shows its sizes
  beside the bar: "26 GB / 49 GB · Disk free 22 GB".
- **Status.** The 15-minute load per core now counts: Warning above 2 times the cores, Critical
  above 4 times. These lines are the owner's choice, not a vendor default. Desktop notifications
  (`shared/servers/alerts.ts`) still cover RAM, disk, containers and web services only.

## D-75 · 2026-11-26 · `.env` files get vscode-icons' dotenv icon

After D-72 the owner's file tree showed `.env.example` with the plain file icon (2026-11-26).
vscode-icons draws VS Code's `dotenv` language with its dotenv icon
([supportedExtensions.ts L1394](https://github.com/vscode-icons/vscode-icons/blob/7375713b3a2374208fe6afc65475b32ceaf6dcd9/src/iconsManifest/supportedExtensions.ts#L1394),
[languages.ts L173](https://github.com/vscode-icons/vscode-icons/blob/7375713b3a2374208fe6afc65475b32ceaf6dcd9/src/iconsManifest/languages.ts#L173)).
VS Code gives that language to `.env`, `.flaskenv`, `user-dirs.dirs`, `*.env` and `.env.*`
([dotenv/package.json L18](https://github.com/microsoft/vscode/blob/a0913d44a9bfd44328303300cd8a668e6967de76/extensions/dotenv/package.json#L18)).
The `vscode-icons-js` 11.6.1 tables predate it: `env` mapped to the config icon and `.env.*` to the
plain file icon.

- **Rule.** The manifest maps those names and the `env` extension to `file-type-dotenv`, and gains a
  `fileNameContains` table with `.env.`. Pierre's trees have no prefix rule, so the tree and
  `getFileIcon` both use the substring, before extensions, as Pierre does. Trade-off: a code file
  such as `app.env.ts`, `config.env.js` or `foo.env.d.ts` gets the dotenv icon over its language
  icon (VS Code itself gives `.env.ts` the dotenv language). None of the owner's projects had such a
  name on 2026-11-26, while `tunnel.env.example`-style names did.
- **Fix found on the way.** Since D-72 a failed sprite load was an unhandled rejection, which failed
  four `useChangedFilesTree` tests; the tree now keeps Pierre's icons and retries on the next mount.

## D-76 · 2026-11-26 · Google redirect links open their page; an account click shows the account

The owner reported two things in Messages (2026-11-26): a link opened on Google's "Redirect Notice"
page instead of the page itself, and clicking an account in the left strip left a link tab in front.

- **Redirect links.** Google Chat and Gmail write links as `www.google.com/url?q=<page>`. Opened in a
  link tab, which has its own session without a Google sign-in, Google answers with the notice page
  (checked 2026-11-26: HTTP 200 and the notice for a link without a valid signature, no redirect).
  Links from Mail and Messages to `google.<tld>/url` now open the `http(s)` page they point to; any
  other target, such as `javascript:`, keeps the link as it was. Trade-off: Google's notice is a
  guard against links dressed as Google; the page's real address shows in the tab instead.
- **Account click.** Picking an account in the Messages strip now shows that account's page, in
  front of any open link tab; the link tabs stay open.

## D-77 · 2026-11-26 · Plain folders: git is read from the folder, and a workspace may have no branch

The owner approved phase 12 on 2026-11-26 after the Milestone A trial passed, with two design
choices proposed that day ([phase-12](../plan/phase-12-plain-folder-workspaces.md)):

- **No "not a repository" marker in `host.db`.** Whether a project's folder is a git repository is
  read from the folder when it matters, the way VS Code does. After `git init` the git features
  appear with nothing to sync. `project.create` gets a `folder` mode that opens a folder as it is: a
  repository is adopted as an import adopts it (its git root becomes the project's folder, as
  today); any other folder becomes a project without git.
- **A workspace on a plain folder has no branch.** `workspaces.branch` becomes nullable, through a
  drizzle migration that rebuilds the table (SQLite cannot drop NOT NULL in place). `host.db` is
  backed up before the first install with it. Trade-off: every reader of `branch`, in host-service,
  the desktop and the Rust front door, must handle null; the typecheck lists the TypeScript ones.

## D-78 · 2026-11-26 · Phase 13 approved: finish the Rust host in Organon and retire host-service

The owner agreed to all four open points of [phase 13](../plan/phase-13-rust-host-cleanup.md)
("setuju semua, lanjut wave 3").

- **A. UI contract.** After host-service retires, its tRPC router definitions stay as a
  types-only TypeScript package, so the desktop (64 files import `@organon/host-service`), the
  CLI and `workspace-client` compile unchanged.
- **B. Off switch.** `~/.organon/next-front-door-off` and the fallback to host-service stay until
  Milestone B passes.
- **C. No separate Organon Next app.** D-58 and D-60 already run the Rust host inside Organon;
  after phase 13 Organon is the shape D-57 described (Electron shell, Rust core, React UI,
  TypeScript agent runtime). The separate app of D-55 and D-57 is not built. Hard rule 7 in
  `AGENTS.md` now says so.
- **D. Start.** Wave 3 comes first, now that phase 12 has settled the project and workspace
  behaviour it ports. Its survey is in [host-port-plan.md](../app-rs/host-port-plan.md#wave-3-git-writes-projects-and-workspaces).

## D-79 · 2026-11-27 · Role prompts version 2 approved; About shows 0.0.0 until the first release

The owner approved both on 2026-11-27 ("review draft role prompt setuju", "versi 0.0.0 di about
juga setuju").

- **Role prompts v2.** The five drafts of [phase 8](../plan/phase-08-role-prompts-v2.md) replace
  each role's `persona` in
  [role-defaults.ts](https://github.com/viko-nexus/organon/blob/7c44be62e/app/packages/host-service/src/terminal-agents/claude-roles/role-defaults.ts#L24),
  with a test that every persona has the ten parts in order. The Rust copy
  (`app-rs/crates/host/src/procedures/claude_roles.json`) is regenerated from it. A role file
  the owner already has is not overwritten: each is updated with Settings › Agent commands ›
  Claude › the role › Reset to default.
- **About shows 0.0.0.** Only the macOS About panel changes (`setAboutPanelOptions`). The
  packages keep 2.0.9, because the version is compared elsewhere: a host-service below
  [MIN_HOST_SERVICE_VERSION 1.21.0](https://github.com/viko-nexus/organon/blob/7c44be62e/app/packages/shared/src/host-version.ts#L33)
  is treated as incompatible, and attachment parts need
  [2.0.4](https://github.com/viko-nexus/organon/blob/7c44be62e/app/packages/shared/src/attachment-limits.ts#L38).
  Real version numbers and release tags wait for the first release ([phase 10](../plan/phase-10-openbot-ideas.md), item 2).

## D-80 · 2026-11-27 · Telemetry code is removed, in three steps

Organon sends no telemetry since phase 1: the PostHog client is a stub, `track()` does nothing,
no Sentry address is set in our builds, and host-service's `analytics.captureEvent` reached the
local API, which answered `null`. The owner asked to remove the code too ("setuju").

1. host-service, the CLI and the local API: done 2026-11-27. host-service's workspace and
   config-usage events, the CLI's command events (and its `reported-commands.json`), and the
   two local API procedures that answered them are gone.
2. The desktop: done 2026-12-02 in [#195](https://github.com/viko-nexus/organon/pull/195). Every `track()` and `posthog.*` call, the PostHog stub and
   components, `TelemetrySync`, the desktop `analytics` router, the unused telemetry settings
   procedures, the impression plumbing that only fed events (`onShown`, `useTrackShownOnce`) and
   the PostHog and Sentry env wiring are gone. `PostHogUserIdentifier` became
   `ActiveOrganizationIdSync`, which keeps its one real job: the active organization id in
   localStorage. The onboarding "where did you hear about us" question, whose answer then went
   nowhere, was removed too at the owner's word ("iya di hapus juga", 2026-12-02).
3. Feature flags, which read the same stub and are always off. The list of 16 flags went to the
   owner on 2026-12-02, who agreed to every recommendation ("setuju"):
   - On, as fixed code: `stacked-pull-requests` (upstream meant it on for everyone; Organon's
     always-off stub had turned it off; the stack reads GitHub through this machine's `gh` login)
     and `workspace-config-toml` (the config.toml editor replaces the config.json form; it still
     reads and converts a config.json).
   - Removed with the code behind them, since they need upstream's cloud, which the local API
     does not serve: `channels`, `cloud-workspaces`, `workspace-moves`, `mobile-pane`,
     `automation-event-triggers`, `pdev-agent` and `hiring-banner`.
   - Off, as fixed code, for a later look: `organon-shell` (a large UI change, untested here) and
     `plugins` (part local, part cloud).
   - Removed as unused: `slack-thread-follow-ups`, `mobile-live-activity`,
     `agent-surface-fork`. `mobile-voice-mode` and `sandbox-agent-tools-drive` stay while
     upstream's cloud server code in `packages/trpc` still names them.

   Done in parts: stacked pull requests, config.toml, the hiring banner and the unused flags in
   [#198](https://github.com/viko-nexus/organon/pull/198); `pdev` in
   [#199](https://github.com/viko-nexus/organon/pull/199); the mobile pane in
   [#200](https://github.com/viko-nexus/organon/pull/200); event triggers in
   [#201](https://github.com/viko-nexus/organon/pull/201); workspace moves in
   [#203](https://github.com/viko-nexus/organon/pull/203); cloud workspace entry points in
   [#204](https://github.com/viko-nexus/organon/pull/204); cloud rows with sandbox access (C2a) in
   [#205](https://github.com/viko-nexus/organon/pull/205); the cloud display chain, the Cloud filter
   and the environments UI (C2b) in [#206](https://github.com/viko-nexus/organon/pull/206); the
   sandbox host kind, the Desktop (VNC) pane and cloud attachments (C3a) in
   [#208](https://github.com/viko-nexus/organon/pull/208); host-service's sandbox run mode with its
   CLI and Rust host mirrors (C3b) in [#209](https://github.com/viko-nexus/organon/pull/209);
   Channels, Devs and the `CHANNELS` flag in [#250](https://github.com/viko-nexus/organon/pull/250)
   (2026-12-12); Tasks in [#251](https://github.com/viko-nexus/organon/pull/251) (2026-12-12).
   Still to do: automations' cloud target and the CLI's cloud workspace commands, and last the
   flag hook itself.

## D-81 · 2026-11-28 · A browser, files and terminal panel beside Mail and Messages

The owner asked for an icon button on the Mail and Messages pages that opens a right panel, so
a browser, the laptop's files and folders, and a terminal are at hand without leaving the page.
Asked how, the owner chose a terminal inside the panel (not Terminal.app), a file shown inside
the panel (not only in its app), and to build it before wave 5-2 ("oke setuju").

- **No workspace behind it.** The plan put the terminal in a "Laptop" session workspace, since
  host-service terminals need one
  ([terminal.ts L30](https://github.com/viko-nexus/organon/blob/5d9cf0140/app/packages/host-service/src/trpc/router/terminal/terminal.ts#L30)).
  The desktop's own
  [CommandTerminal](https://github.com/viko-nexus/organon/blob/5d9cf0140/app/apps/desktop/src/renderer/routes/_authenticated/components/CommandTerminal/CommandTerminal.tsx#L25),
  which the Servers page already uses for ssh, runs a shell with no workspace, in the home
  folder; the panel uses it, so nothing new shows in the sidebar.
- **Files** list through host-service's `browseHost` and show through a new
  `documentPreview.readFile` in the main process. It reads any file the user picks, as
  `quickLook` and `backupFile` beside it already do.
- **Lifetime.** The panel is mounted once beside every page and shown only on Mail and Messages,
  so a shell keeps running elsewhere. Its tabs are not kept across restarts.

Built in [#177](https://github.com/viko-nexus/organon/pull/177).

## D-82 · 2026-12-01 · Unused GitHub procedures are not ported to Rust

The wave 5 survey of phase 13 looked for every caller of host-service's `pullRequests` and
`github` procedures in the desktop, the CLI and the agent tools. 24 have none: 11 in
`pullRequests` (`getContent`, `getContentByRepo`, `getDiff`, `getDiffByRepo`, `addComment`,
`getThreads`, `mergePR`, `replyToThread`, `setDraft`, `setState`, `setThreadResolution`) and
13 in `github` (`getPRStatus`, `getPR`, `listPRs`, `getRepo`, `listDeployments`,
`listDeploymentStatuses`, `getUser`, `getPullRequestDetail`, `mergePR`, `markPullRequestReady`,
`updatePullRequestBranch`, `reopenPullRequest`, `dequeuePullRequest`). 18 of them say
`@deprecated ... Kept for released clients`
([pull-requests.ts L77](https://github.com/viko-nexus/organon/blob/698c1c782/app/packages/host-service/src/trpc/router/pull-requests/pull-requests.ts#L77),
[github.ts L52](https://github.com/viko-nexus/organon/blob/698c1c782/app/packages/host-service/src/trpc/router/github/github.ts#L52)); Organon has
no released clients. The desktop's pull request actions go through its own main process or the
API, never the workspace's host
([pullRequestClient.ts L166](https://github.com/viko-nexus/organon/blob/698c1c782/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/pull-requests/utils/pullRequestClient/pullRequestClient.ts#L166)).

- `workspaceCreation.searchRemoteBranches` joins them. Its one caller runs only for a cloud
  workspace ([useBranchContext.ts L58](https://github.com/viko-nexus/organon/blob/698c1c782/app/apps/desktop/src/renderer/routes/_authenticated/components/DashboardNewWorkspaceModal/components/DashboardNewWorkspaceForm/hooks/useBranchContext/useBranchContext.ts#L58)),
  behind the `CLOUD_WORKSPACES` flag
  ([NewWorkspaceScreen.tsx L193](https://github.com/viko-nexus/organon/blob/698c1c782/app/apps/desktop/src/renderer/routes/_authenticated/components/DashboardNewWorkspaceModal/components/NewWorkspaceScreen/NewWorkspaceScreen.tsx#L193)),
  and every flag is off in Organon
  ([feature-flags.ts L5](https://github.com/viko-nexus/organon/blob/698c1c782/app/apps/desktop/src/renderer/lib/feature-flags/feature-flags.ts#L5));
  cloud workspaces are not planned. Its port was written and matched the original (wave5-3 25/25,
  every wave 1038/1038) before the review found this, and was not merged.
- They stay in host-service and go when it retires; the Rust host never answers them.
- The owner agreed on 2026-12-01 ("setuju"; for `searchRemoteBranches`, "oke").
- Limit: callers were found by their `.query`/`.mutate` calls; a call built from a name held in
  a string would not show.
- Amended by D-118 (2026-12-25): the 24 are removed from host-service now, not when it retires.

## D-83 · 2026-12-01 · New workspaces use the project folder, not a worktree

A new workspace now starts on Local, the project's own folder; a git worktree under
`~/.organon/worktrees` is a choice made for that one workspace and is no longer remembered.

- Why: the owner works in the project folder and found worktrees piling up (five chronicle-labs
  worktrees of about 530 MB each on 2026-12-01). Worktrees stay available for parallel agents.
- Before: the default was `checkout: "worktree"`, remembered from the last pick
  ([v2-workspace-create-defaults.ts L111](https://github.com/viko-nexus/organon/blob/491c61d21/app/apps/desktop/src/renderer/stores/v2-workspace-create-defaults.ts#L111)).
- The six existing worktrees are listed in
  [phase 14](../plan/phase-14-owner-review-2026-12-01.md#worktree-audit-item-1); none is deleted
  without the owner's yes.
- The owner agreed on 2026-12-01 ("setuju").

## D-84 · 2026-12-02 · A Providers page for accounts and the provider switch

Settings gets a Providers page: the provider switch at a usage limit (item 6) and the account
controls of each provider. The Usage page keeps the usage only and links to Providers.

- Why: the owner looked for the switch with the providers, not in General, and chose a page of its
  own over a card on the Usage page (asked 2026-12-02), so the Usage page reads as usage only.
- Both pages show the same provider sections; Usage without the controls.
- Details: [phase 14](../plan/phase-14-owner-review-2026-12-01.md#follow-up-presets-bar-providers-page-mail-sign-in-2026-12-02).
- The owner agreed on 2026-12-02 ("setuju").

## D-85 · 2026-12-03 · Providers per login: chat account choice, fallback order, rings and a local event log

The owner asked that the chat's provider dropdown, the provider fallback and the sidebar quota
rings follow Settings › Providers, with each Anthropic login (Keychain and `~/.claude-chronicle`)
as its own choice, and that the fallback and token-saving features leave a log for analysis.

- Picking a login in a chat uses the existing account switch: the chat continues on that login,
  and the login becomes the default for new agents. The owner chose this over a per-chat login,
  which would need host changes.
- The fallback order lists one entry per login (keys `<agent>:<selection>`); a login of the chat's
  own provider is an account switch, another provider is a handoff. Saved orders with plain
  provider keys keep working.
- Quota rings show one group per login with readable quota, 9Router accounts included, with
  previous/next buttons when they do not fit. The Usage page shows token usage only.
- `~/.organon/events.jsonl` records provider switches, account switches, usage limits, cache-guard
  choices, idle agent stops and the window watchdog. It stays on this Mac (hard rule 1).

Evidence: [#210](https://github.com/viko-nexus/organon/pull/210),
[#212](https://github.com/viko-nexus/organon/pull/212),
[#213](https://github.com/viko-nexus/organon/pull/213); installed 2026-12-03 22:19 (install-213,
E2E passed).

## D-86 · 2026-12-03 · Self-learning memory: stage 1 first, review model by quota, two memory layers

After the Hermes Agent research ([phase 15](../plan/phase-15-self-learning-memory.md)), the owner
approved:

1. Stage 1 first: a manual "Review this chat" whose proposals wait for the owner's approval; the
   automatic trigger and the skill review come later.
2. The review runs on a cheaper model, chosen from the providers that still have quota.
3. Memory has two layers, chosen automatically by the reviewer: global
   (`~/.organon/memory/global.md`) and per project (`~/.organon/memory/projects/<project-id>.md`),
   both size-capped and kept outside the repositories.

Evidence: the plan and its links to Hermes' code at commit 82d59654; owner's replies in chat,
2026-12-03.

## D-87 · 2026-12-04 · Fallback continues from the top; a provider tab click moves the chat

The owner's Claude chat hit its 5-hour limit twice with no fallback (`hasFallback:false` in
`~/.organon/events.jsonl`, 2026-12-03 15:58Z and 16:00Z): with the order 9Router, Claude eko,
Claude eksant, Antigravity, Codex, the search went only down the list and Antigravity and Codex
were out of quota. The owner chose:

1. After the entries below, the fallback search continues from the top of the list. Entries the
   chat already left because of a limit are skipped for the app's lifetime, so it cannot bounce
   between two providers on stale quota readings.
2. Clicking a provider tab in the chat's model picker moves the chat to that provider with its
   default model; keyboard tab cycling still only views.

Evidence: the event log lines above and the owner's answers in chat, 2026-12-04.

## D-88 · 2026-12-04 · The fallback list is the one provider list

The owner's concept: the provider fallback list (one entry per login and per 9Router upstream)
decides the provider a new chat starts on (the first entry with quota), the order of the sidebar
quota rings and of the chat picker's tabs, and where a chat moves at a limit; each move is shown in
the chat as a short line. 9Router upstreams are picked by model name (the server's family aliases
`codex`, `claude`, `glm`, `mimo`, checked 2026-12-04 with the owner's permission). Plan:
[phase 16](../plan/phase-16-one-provider-list.md).

Replaced in part by [D-91](#d-91--2026-12-12--agents-and-fallback-follow-openbot-in-the-rust-host)
(2026-12-12): a chat moves along its agent's backup order; this list becomes the default agent's order.

## D-89 · 2026-12-06 · Self-learning memory runs on its own, as Hermes does

The owner replaced item 1 of [D-86](#d-86--2026-12-03--self-learning-memory-stage-1-first-review-model-by-quota-two-memory-layers):
no "Review this chat" button. The memory review runs on its own, the way Hermes Agent does it, and
tells the owner when memory changed or needs a change:

1. After every 10 user turns in a chat, a background review reads a digest of older turns plus the
   last 24 messages and proposes memory changes.
2. An addition that passes the safety gate (duplicates, size cap, prompt-injection, secrets and
   invisible-Unicode scan) is saved at once, and the owner is told what was added and can remove it.
3. A change or removal of an existing entry waits for the owner's approval.
4. The review never edits `CLAUDE.md`, `AGENTS.md` or any file in a repository.

Items 2 and 3 of D-86 (cheaper review model by quota; global and per-project memory) stay. The skill
review (Hermes' second trigger) stays a later stage.

Evidence: Hermes' trigger and safety rules as read in
[phase 15](../plan/phase-15-self-learning-memory.md#what-hermes-does); owner's reply in chat,
2026-12-06.

## D-90 · 2026-12-09 · Memory review model and approval page

The owner answered the two open questions of the
[phase 15 stage 1 design](../plan/phase-15-self-learning-memory.md#stage-1-design-2026-12-06):

1. The memory review runs on the chat's own provider with that provider's small model, the one
   prompt suggestions already use. It is skipped when the provider's quota reading says it is at its
   limit. Choosing a provider from the fallback order stays a later step, because the host cannot read
   the renderer's order.
2. Memory entries are listed, removed, approved and rejected on a Memory page in Settings.

Evidence: owner's reply in chat, 2026-12-09.

## D-91 · 2026-12-12 · Agents and fallback follow OpenBot, in the Rust host

The owner answered the five questions of the
[phase 19 plan](../plan/phase-19-openbot-agents-and-fallback.md#questions-for-the-owner):

1. **The fallback list is per agent, exactly as in OpenBot.** Each agent has its own provider,
   model and backup order (at most 8 entries, "automatic" or "ask first"). This replaces the single
   global list of [D-88](#d-88--2026-12-04--the-fallback-list-is-the-one-provider-list) as the
   source of a chat's moves; today's global list becomes the backup order of a default agent that
   every chat without another agent uses.
2. **A chat goes back** to the provider it left once that provider's limit has reset, at the cost
   of one handoff per move.
3. **A chat continues on the backup after the agent has already done work**, with the work so far
   in the handoff; a tool step may run twice.
4. **The memory review stays every 10 user prompts** ([D-89](#d-89--2026-12-06--self-learning-memory-runs-on-its-own-as-hermes-does)).
   A per-agent memory layer was not asked for and is not planned.
5. **The fallback order, holds and move decision live in the Rust host** (hard rule 7), not in
   the renderer and not in host-service.

Evidence: OpenBot at commit 74c84ab, as read in phase 19; owner's reply in chat, 2026-12-12.

## D-92 · 2026-12-12 · OpenBot code and prompts may be copied; settings follow OpenBot

The owner replaced the "ideas, not code" part of
[D-61](#d-61--2026-11-24--take-ideas-from-openbot-not-its-code):

1. **Organon is personal and never sold**, so OpenBot code and prompts may be copied into Organon.
   Copied code keeps OpenBot's licence terms and its `NOTICE` copyright line beside it, as the
   licence's distribution terms ask
   ([LICENSE L19](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/LICENSE#L19)).
2. **Components and icons are not copied as is.** Components are rebuilt or adapted with
   `@organon/ui`; icons are adapted or drawn in Organon's Greek-symbol style.
3. **The Settings pages for providers, agents and skills follow OpenBot's design and layout**, and
   providers, agents and skills follow OpenBot's logic, inside the limits of D-83 (nothing is
   written into a project folder unless the owner asks) and D-91 item 4 (memory).

Caveat told to the owner: the licence's personal-use grant covers use "without any anticipated
commercial application"
([LICENSE L37](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/LICENSE#L37));
using Organon for paid client work may fall outside it. A commercial licence is offered in
OpenBot's [NOTICE](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/NOTICE).
The owner decided to go ahead.

Evidence: owner's reply in chat, 2026-12-12.

## D-93 · 2026-12-12 · Agent settings in two places; memory review moves to the Rust host

The owner answered the round 2 questions of
[phase 19](../plan/phase-19-openbot-agents-and-fallback.md#questions-for-the-owner-round-2-answered-2026-12-12-d-93):

1. **Agent settings live in both places**: a side panel next to the chat, as OpenBot has it, and a
   page under Settings › Agents with the list on the left and the same panel content on the right.
   Both edit the same agent store.
2. **A Greek icon set is drawn first** and shown to the owner before the settings pages are built
   (draft in [docs/brand](../brand/README.md#icons-approved-2026-12-12)).
3. **The memory review moves to the Rust host**, and skill learning is built there, not in
   host-service's TypeScript review. This applies hard rule 7 to the review that
   [D-89](#d-89--2026-12-06--self-learning-memory-runs-on-its-own-as-hermes-does) put in host-service;
   its behaviour (every 10 user prompts, safety gate, approval for changes) stays.

Evidence: owner's reply in chat, 2026-12-12.

## D-94 · 2026-12-12 · An orchestrator agent is the goal; migrations move to the Rust host

The owner answered how agents relate to chats and where agent profiles are stored:

1. **Chats stay as they are**: per workspace, many per project. Each chat picks an agent
   (the default when none); agents are reusable profiles, global or for one project. Only the
   settings pages and the way providers, agents and skills work follow OpenBot.
2. **The end goal is one orchestrator agent** that gives work to the other agents by their
   title, description and skills, in the right project or workspace, and gets their results
   back, as OpenBot's delegation does (`list_agents`, `send_message`, `create_agent`). Phase 19's
   last step becomes this orchestrator.
3. **The host database's migrations move to the Rust host** now (phase 13), and agent profiles
   move from `agent.json` files into a table shaped as OpenBot's `projection_agents` (id, order,
   `agent_json`). The per-agent folder stays for instructions and skills.

Evidence: owner's replies in chat, 2026-12-12.

## D-95 · 2026-12-12 · The agent runtime moves to the Rust host

The owner chose option A: the agent runtime moves into the Rust host now, as
[phase 20](../plan/phase-20-rust-agent-runtime.md), and phase 19's fallback steps 2 to 6 are built
on it, so moves, handoffs and the return to the first provider run in the host for every chat,
on screen or not.

- **Replaces** the "agents stay in a TypeScript process" part of
  [D-57](#d-57--2026-11-22--organon-next-is-an-electron-shell-with-a-rust-core) and D-56, and
  the same words in [D-78](#d-78--2026-11-26--phase-13-approved-finish-the-rust-host-in-organon-and-retire-host-service)
  and hard rule 7.
- **Stays Node:** the ACP translators that ship as npm packages (Claude, Codex, Pi), started and
  driven by the Rust host as host-service does today. The renderer's chat UI does not change.
- **Why:** with the runtime in TypeScript, the Rust host could decide a move but not carry it
  out; a chat not on screen would not move (phase 19 step 2 review, 2026-12-12).

Evidence: owner's reply in chat, 2026-12-12; runtime size and agent launch in phase 20.


## D-96 · 2026-12-12 · Custom provider keys live in the macOS Keychain

A custom provider (phase 19 step 7) is Claude Code pointed at an Anthropic-compatible endpoint,
as 9Router is. The owner chose to keep its API key in the login keychain and to start with
Claude Code only.

- **Where the key is:** a keychain item, service `Organon provider`, account = a random id. The
  Rust host writes it (`providers.saveKey`, through `security -i` on stdin so the key is never in
  a process list) and removes it (`providers.deleteKey`).
- **Where it is not:** host.db and its backups hold only the account id
  (`ORGANON_PROVIDER_KEY`) and a placeholder token, so Claude Code never sends its own login to
  the provider when no wrapper runs.
- **How it reaches the agent:** the `claude` wrapper reads the key at launch and exports
  `ANTHROPIC_AUTH_TOKEN`. Terminals, the presets bar and chat all start the wrapper, so the key
  is never in a terminal's scrollback or shell history. With no key the launch stops.
- **TypeScript part:** reading the key for a gateway's model list stays in host-service's
  `gatewayModelConfig` until the agent runtime moves to Rust (D-95). Rust reads it too since
  [#353](https://github.com/viko-nexus/organon/pull/353).
- **Not done:** Codex and other CLIs; a page per custom provider.

Evidence: owner's answers in chat, 2026-12-12; the keychain write, read and delete were tried on
this Mac with a test item, then removed.

## D-97 · 2026-12-12 · Team chat is its own phase, after the Rust runtime

The owner showed OpenBot's team chat (an orchestrator agent hands parts of a request to other
agents in one chat, with a "Waiting for sub-tasks" card) and agreed to build it as
[phase 21](../plan/phase-21-team-chat.md).

- **Order:** after phase 19 step 8 (Agents page) and phase 20 (agent runtime in the Rust host,
  D-95). Hand-offs must go on while the chat is not on screen, so the coordinator lives in the
  host; building it in TypeScript first would mean writing it twice.
- **Model:** OpenBot's channels, tasks and channel tools (`channel_assign`, `channel_result`,
  `channel_reply`, …), copied under D-92.
- **Replaces** the narrower "Delegation" step 13 of phase 19, which becomes part of phase 21.

Evidence: owner's reply in chat, 2026-12-12; OpenBot code read at commit 5464e57, linked in the
phase file.

## D-98 · 2026-12-12 · The phase 4 roles become agents in phase 20

The owner answered the questions of the role proposal in
[phase 19](../plan/phase-19-openbot-agents-and-fallback.md#proposal-the-phase-4-roles-become-agents-2026-12-12-for-the-owner-to-decide):

- **When:** in phase 20, with an agent's Instructions and Rules, so a role agent follows its
  instructions in chat from the first day ([phase 20 step 6a](../plan/phase-20-rust-agent-runtime.md)).
- **Role rows:** after the move, the role rows under the Claude provider are removed
  (D-20's terminal role launch is replaced by the agent).
- **Deployer:** its stop-for-a-yes applies in chat as well as in its terminal.
- **The set:** Developer, Product, Business Analyst, Tester and Deployer stay as they are.

Evidence: owner's reply in chat, 2026-12-12.

## D-99 · 2026-12-12 · The Rust ACP client is hand-written JSON-RPC over Tokio, not the `agent-client-protocol` crate

The phase 20 step 1 spike ([`acp_spike.rs`](https://github.com/viko-nexus/organon/blob/1db24f444/app-rs/crates/host/examples/acp_spike.rs#L1-L388)) tested a minimal hand-written newline-delimited JSON-RPC 2.0 client over `tokio::process` against real agents on this Mac and compared it with `agent-client-protocol` 5.9.0 from crates.io:

- **Zero new dependencies vs 73 crates:** the hand-written client uses `tokio`, `serde`, `serde_json` and `anyhow`, already in [`app-rs/crates/host/Cargo.toml`](https://github.com/viko-nexus/organon/blob/1db24f444/app-rs/crates/host/Cargo.toml#L9-L26). `agent-client-protocol` 5.9.0 (with `unstable_protocol_v2`) pulls 73 crates into its dependency subtree (`agent-client-protocol-schema` 1.25.0, `darling`, `derive_more`, `strum`, `serde_with`, `futures-concurrency`, `futures-lite`, `uuid`), and its `process`/`stdio` features pull a second async runtime (`async-io`, `async-process`, `blocking`) alongside Tokio.
- **Protocol v1 + v2 duality and Organon extensions:** Organon's adapter ([`acpAdapter.ts`](https://github.com/viko-nexus/organon/blob/1db24f444/app/packages/chat-runtime/src/harness/acp/acpAdapter.ts#L1029-L1054)) sends a unified `initialize` carrying both v2 (`info`, `capabilities`) and v1 (`clientCapabilities`) fields, negotiates `protocolVersion` dynamically, accepts unknown fields loosely ([`wire.ts`](https://github.com/viko-nexus/organon/blob/1db24f444/app/packages/chat-runtime/src/harness/acp/wire.ts#L4-L8)) and uses Organon `_meta` and extension methods (`_session/steering`, `_sh.organon/subagent/background`, `AIR_CLIENT_META`). By contrast, `agent-client-protocol` splits `Client.v1()` and `Client.v2()` into separate builders, separate schemas (v2 gated behind `unstable_protocol_v2`), and different session APIs.
- **Size:** the stripped release `acp_spike` binary is 1.0 MB (1.4 MB unstripped) with 1.3–2.0 MB peak memory footprint, vs 173–286 MB RSS for the running Node `host-service.js` and 17.6–20.4 MB RSS for `organon-next-host serve`.

Evidence: spike measurements in [phase 20](../plan/phase-20-rust-agent-runtime.md#step-1-spike-results-2026-12-12-d-99) and `agent-client-protocol` 5.9.0 evaluated from crates.io on 2026-12-12.

## D-100 · 2026-12-12 · One active home for each roadmap item

The owner approved grouping the [roadmap](../plan/phase-00-roadmap.md#phases-in-order) by disposition
without changing phase numbers or deleting history. Mark moved, superseded, and archived items
closed in their old phase, with a label so a checked box does not imply delivery or verification.
Keep unresolved verification in its destination phase.

- [Phases 4](../plan/phase-04-role-agents.md#steps) and [8](../plan/phase-08-role-prompts-v2.md#progress)
  are historical rollout and prompt records. The November trial closed without a recorded verdict.
  Validate effective prompts and role approvals in [phase 20.6a](../plan/phase-20-rust-agent-runtime.md#how),
  under D-98. The review pipeline, workspace role picker and board remain separate ideas.
- Archive [phase 10](../plan/phase-10-openbot-ideas.md) as an ideas catalogue. Keep
  [phase 11](../plan/phase-11-commercial-release.md) deferred; no sale was approved.
- Close the old global fallback design in [phase 16](../plan/phase-16-one-provider-list.md). Keep
  applicable provider UI verification in [phase 17](../plan/phase-17-chat-provider-dropdown.md#acceptance)
  and runtime fallback in [phase 20.5](../plan/phase-20-rust-agent-runtime.md#how), under D-91 and D-95.
- Keep live cache-guard verification in [phase 14](../plan/phase-14-owner-review-2026-12-01.md#item-7-local-handoff-and-cache-guard-2026-12-02)
  and per-provider resume in [phase 20](../plan/phase-20-rust-agent-runtime.md#how).
  [Phase 2](../plan/phase-02-local-automations.md) remains shipped, not superseded by Team Chat.

Evidence: owner approval in chat on 2026-12-12 and the [updated roadmap](../plan/phase-00-roadmap.md#phases-in-order).

## D-101 · 2026-12-13 · Memory updates in chat with an opt-in

Replace D-90's Settings Memory page and D-89's manual review queue UI. Show an informational
notice in the originating chat after a memory write, with no Approve or Reject card. Put one
opt-in control in Settings › General. Off is the default and pauses automatic updates, without
removing already saved memory or bypassing filters on recall. On authorizes future safe reviews,
not retroactive approval of pending entries. Keep existing stored data and the safety gate.

Evidence: owner decision in chat on 2026-12-13 and the [Phase 15 revision](../plan/phase-15-self-learning-memory.md#approved-revision-memory-updates-in-chat).

## D-102 · 2026-12-16 · Rust chats go live per agent, behind a file

New chats run in the Rust host only for the agents named in `~/.organon/rust-chat-on`, read at
start. No file means none; an empty file means Antigravity. Removing it and restarting sends new
chats to Node again. Each chat keeps the host that created it (D-95), until
[D-105](#d-105--2026-12-16--rust-takes-over-the-chats-node-made-9router-goes-on) for Node's: since [#347](https://github.com/viko-nexus/organon/pull/347), chats already in
Rust still open there without the file. Before, they stopped until it was back.

An agent goes in the file only after its live check, resume included, and once the gaps its step
lists in [phase 20](../plan/phase-20-rust-agent-runtime.md#how) are closed. Antigravity is first.

Claude on a gateway (9Router or a custom provider) has a name of its own, `9router`, which counts
only beside `claude` ([#353](https://github.com/viko-nexus/organon/pull/353)). Those chats were checked against a stand-in gateway only, so turning
them on is the owner's separate choice. Made on 2026-12-16 (D-105).

Evidence: owner approval of the cutover plan in chat on 2026-12-16, [#335](https://github.com/viko-nexus/organon/pull/335) and
[#338](https://github.com/viko-nexus/organon/pull/338).

## D-103 · 2026-12-16 · Every change ends with docs, cleanup and an install

The owner set the order for all further development: update every affected doc, plan and phase; open
the PR from a branch; merge; delete logs, caches and old bundles that are safe to delete, to keep
disk space free; build; install. This is standing authorization to merge, build and install, so
none of them needs a separate yes.

The safety gates stay. An install still waits for the owner at the Mac, idle chats, no busy
terminal, a verified candidate and a rollback bundle ([build runbook](../tech/build.md#installation-gate)).
Turning on a switch, such as D-102's, is a separate decision. Cleanup never takes chat or memory
data, unpushed work, or LM Studio and its models.

Evidence: owner instruction in chat on 2026-12-16.

## D-104 · 2026-12-16 · An agent's rules hold in every chat, or the chat does not start

An agent's rules (D-98) are Claude Code permission rules in two lists: ask first, and never allow.

- **Claude** (9Router too) gets them as session settings. They hold in every permission mode,
  Full access included (Claude Code 2.1.326).
- **Each `Bash(X)` rule is also given as `Bash(rtk X)` and `Bash(rtk * X)`.** The owner's global `rtk` hook rewrites
  commands before Claude matches the rules, so the plain rule alone let `gh pr merge` through.
- **Codex and Antigravity** have no such rules. An agent that has any starts there in the mode that
  asks the owner, and the chat fails to start when that mode is refused. On Codex that mode is
  `read-only`, shown as "Ask for approval": `workspace-write` edits files without asking.
- **OpenCode and Pi** have neither, so they do not run an agent with rules, and its backup models
  pass them over.
- **The rules stay with the chat** when it is opened again, restarted, forked, or moved to another
  provider. Such a chat does not open in a terminal, which would run it without them.
- The owner can still change the mode of an open chat by hand; on Claude the rules hold after that
  too, on Codex and Antigravity the chosen mode counts.
- Deleting an agent deletes its rules: its open chats go on without them from their next start.
- Known limit: `rtk` runs some commands under another name (`cat .env` becomes `rtk read .env`), so a
  rule on `cat` does not match there. A rule on the file, `Read(.env)`, covers Claude's own tool only.

Evidence: live runs on 2026-12-16 ([phase 4 finding](../plan/phase-04-role-agents.md#finding-2026-12-16-ask-rules-hold-in-every-mode-unless-a-hook-rewrites-the-command))
and [#351](https://github.com/viko-nexus/organon/pull/351).

## D-105 · 2026-12-16 · Rust takes over the chats Node made; `9router` goes on

Two choices of the owner, both so that the daily Claude work runs in the Rust host and `chat-v3`
can go:

- **`9router` is on** in `~/.organon/rust-chat-on`, beside `claude`, since 19:59 WITA. New Claude
  chats on 9Router and other gateways run in Rust.
- **A chat Node made goes on in Rust** the next time a pane opens it, when its agent is on the
  switch. The alternative was to leave those chats readable only. This replaces D-102's "each chat
  keeps the host that created it" for Node's chats; a Rust chat still never goes back to Node.

How it takes one over: Rust asks Node before it opens the agent session and again just before it
keeps it. Node says no while it runs or starts an agent on that chat, and while a turn or prompts a
restart cut off wait for the owner's answer. The history is copied and Node's copy closed in one
transaction, so two hosts never drive one agent session. When Node does not answer, the agent
cannot open the conversation, or eight Rust chats already run, Node opens the chat as before.

Evidence: the owner in chat on 2026-12-16 ("ya, nyalakan 9Router, chat lama dilanjutkan oleh
Rust") and [#356](https://github.com/viko-nexus/organon/pull/356).

## D-106 · 2026-12-17 · OpenCode goes on the Rust switch

`opencode` is in `~/.organon/rust-chat-on` since 08:40 WITA, beside `claude` and `9router`. It counts
from the next time Organon opens. Only the owner's yes was missing: turns, an
approval, cancel and resume had passed with the real OpenCode.

The OpenCode CLI is not installed on this Mac and no OpenCode chat exists, so nothing changes today.
The choice closes OpenCode's line in what still needs `chat-v3`.

Evidence: the owner in chat on 2026-12-17 ("ya, nyalakan OpenCode di Rust"),
[#334](https://github.com/viko-nexus/organon/pull/334) and
[#337](https://github.com/viko-nexus/organon/pull/337).

## D-107 · 2026-12-17 · Pi and Gemini CLI no longer run as chats

Both stay agents for a terminal; only their chats go. Neither could be checked: `pi` is not installed
on this Mac, and the spike's `session/new` was rejected for the available Gemini account. No chat with
either exists in the owner's `chat.db`, and Gemini CLI had only a harness in host-service, which the
app never offered. Waiting for them would have kept `chat-v3` alive for agents nobody chats with.

What changes: opening Pi starts it in a terminal, also where chat is the default. `pi` in
`~/.organon/rust-chat-on` is ignored with a line in the log. The `pi-acp` package is no longer shipped.

Evidence: the owner in chat on 2026-12-17 ("hentikan Pi dan Gemini CLI") and
[#372](https://github.com/viko-nexus/organon/pull/372).

## D-108 · 2026-12-17 · `panes.newTab` moves to Rust in phase 13

It opens a chat or terminal in a new tab of the desktop, over a pane bridge that host-service holds.
That bridge moves in phase 13, so moving the one call earlier would mean building the bridge twice.

It no longer holds back the removal of `chat-v3`, with one condition: it [looks the chat up](https://github.com/viko-nexus/organon/blob/2447670f90/app/packages/host-service/src/trpc/router/sessions/session-service.ts#L99-L123)
in `chat-runtime` today. The PR that removes `chat-v3` makes that lookup ask the Rust host.

Evidence: the owner in chat on 2026-12-17 ("setuju, pindahkan panes.newTab ke fase 13").

## D-109 · 2026-12-17 · Agents learn skills when the owner lets them

A chat that went through a correction or a hard fix can leave its lesson in a skill of its agent. The
prompts come from OpenBot (D-92). How it works here:

- **One setting, three choices**, in Settings › General below the memory switch: Automatic, Ask first
  and Off. It starts **Off**, as the memory review did (D-101), since it spends the chat's own quota.
- **Its own question.** OpenBot asks for memory and skills in one prompt. Here the skill question runs
  after the memory review, so that review stays unchanged and either can be on without the other. The
  price is one more small run per ten prompts, and one more when a skill is written.
- **Ask first is a button in the chat**, beside the lesson it is about, not a list in Settings.
- **Nothing is lost.** Each save is a new revision in the skill library. A skill the owner turned off,
  changed by hand or set back to an older version is not touched.

Evidence: the owner in chat on 2026-12-17 ("lanjut langkah 11 skill learning + PR") and [#381](https://github.com/viko-nexus/organon/pull/381).

## D-110 · 2026-12-17 · Chats can share the accounts of a provider

With two or more accounts of one provider, chats can use them as one pool. The rules are OpenBot's
([provider-account-pool.ts](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent/provider-account-pool.ts), D-92):
Fill first empties one account before the next, Spread keeps them level.

- **It starts Off.** A move costs the provider's prompt cache, and which account pays is the owner's
  choice. Without a pool nothing changes: a new chat uses the default account.
- **A picked account wins.** A chat whose account was chosen by hand is not moved by the pool, only by a
  limit or an error. The same holds for an agent whose configuration fixes its account.
- **At a limit the pool comes before the backup models**, because the same model on another account is
  closer to what the owner asked for than another model. It also applies to an agent without backups
  or one that asks first: turning the pool on is the yes.
- **Usage reads back off only after a refusal** (429 or 5xx), per account. A lost network is tried again
  at once, so that the page recovers when the laptop wakes.
- **Terminals stay on the default account**: Organon does not start each of their prompts, so it cannot
  move them between two.

Evidence: the owner in chat on 2026-12-17 ("lanjut langkah 12 kumpulan akun + PR") and [#383](https://github.com/viko-nexus/organon/pull/383).

## D-111 · 2026-12-19 · The Rust terminal mirror uses `vt100` first

The Rust host needs its own terminal emulator for the screen mirror that host-service keeps with
`@xterm/headless` (phase 13, step 6-4d-2b-2). It uses the [`vt100`](https://crates.io/crates/vt100)
crate (MIT), which is small and has the screen, scrollback, cursor and cell APIs the mirror needs.

- **What it gives up:** it does not reflow wrapped lines on resize, so a screen snapshot after a
  width change differs from xterm's. Transcripts are not affected.
- **The fallback** is `alacritty_terminal` (Apache-2.0), which reflows but is larger. It is taken
  if 6-4d-4's E2E shows a difference that matters.
- **It is checked against xterm** with a recording of host-service's own tracker; see the
  [6-4d-2b-2 results](../app-rs/host-port-plan.md#6-4d-2b-2-results).

Evidence: the owner in chat on 2026-12-19 ("ya, pakai vt100 dulu, lanjut 6-4d-2b-2 + PR").

## D-112 · 2026-12-22 · Test base URLs for the usage readers, and the last cloud leftovers go

Two owner calls for the rest of phase 13.

- **Test-only base URLs for the usage quota readers (step 6-3b).** Each provider the quota
  readers call (Claude, Codex, Grok, Antigravity, OpenCode) gets an environment variable that
  points the Rust reader at a local fake server in tests, as `ORGANON_GITHUB_API_URL` does for
  GitHub. Tests never call a real provider and never spend quota. The variables are read only in
  debug builds, so a release build always calls the real hosts.
- **`/fwd`, `attachments.importFromCloud` and `searchRemoteBranches` are dropped** once each is
  proven to have no local caller (step 5, D-58). `pageWatch` is checked first, because the UI and
  the CLI reach it; it stays unless it is proven to call a cloud service.

Evidence: the owner in chat on 2026-12-22 ("boleh dua-duanya, lanjut").

## D-113 · 2026-12-24 · The repository becomes public

The owner makes `viko-nexus/organon` public to submit it to a giveaway that asks for a public
repo. This replaces the "never make the repo public" part of hard rule 4 in `AGENTS.md`; the rule
now forbids secrets and personal data in git instead. Organon stays a personal project: not sold,
no builds published. The MIT notice in `app/LICENSE.md` stays, as hard rule 3 requires.

Before the switch, gitleaks scanned the 1,217 commits not on `upstream`: its six findings are
fake test fixtures (Stripe's documented example key, placeholder tokens) and Vercel project IDs,
none of them credentials. No `.env`, key or certificate file was ever committed.

Evidence: owner decision in chat on 2026-12-24.

## D-114 · 2026-12-24 · Remote port forward and Pages go; an exited agent stays ended

The owner decided three open points of phase 13:

- `/fwd`, the remote port forward, is removed instead of ported to Rust
  ([#476](https://github.com/viko-nexus/organon/pull/476)). It served cloud workspaces only, and
  the CLI's `organon ports` listed only forwards reported to the cloud.
- Page watchers (`pageWatch`) are removed ([#477](https://github.com/viko-nexus/organon/pull/477)),
  and with them the rest of Pages ([#479](https://github.com/viko-nexus/organon/pull/479)): publishing, the viewer, comments, the CLI `pages`
  commands and Organon's `artifact-guard` hook that sent agents to Pages. Every part called the
  cloud `api.page.*`, which Organon does not run (hard rule 1); locally the list was always empty.
  The cloud server packages (`packages/trpc`, `packages/db`) are left as they are.
- Typing `exit` in an agent's shell ends the agent for good: a shell that exits by itself marks
  the agent `detached`, not a resume candidate
  ([#478](https://github.com/viko-nexus/organon/pull/478)). Resume after a crash, sleep, daemon
  loss or an account switch is unchanged.

Evidence: owner decision in chat on 2026-12-24.

## D-115 · 2026-12-24 · Sidebar pages open as a layer by default

Pull requests, Messages, Workspaces, Mail, Servers and Usage open as a resizable layer over the
workspace, between the sidebar and the chat pane, which stays visible. A ⤢ button switches a page
to full page, which covers the chat pane too. Settings has one "Layer / Full page" choice per page;
Layer is the default for all six. Plan: [phase 22](../plan/phase-22-overlay-pages-layout.md).

Evidence: owner request with a screenshot and answers in chat on 2026-12-24.

## D-116 · 2026-12-30 · Antigravity goes on the Rust switch

**Accepted 2026-12-30.** The live check passed and the owner said yes to the check, to a dev app
where only `agy` runs with the real HOME, and to going on to install.

`agy` joins the agents in `~/.organon/rust-chat-on`: `claude 9router opencode codex agy`. The
number was taken on 2026-12-24 for a draft ([#501](https://github.com/viko-nexus/organon/pull/501)) that waited for quota; Codex went on
first (D-117). New Antigravity chats now run in the Rust host, and the chats Node made with it go
on in Rust when a pane opens them (D-105). No code changes for the switch: the host already reads
`agy` from the file (D-102). The installer writes the new content as it quits the app, checks it
after the restart, and puts the old content back if it rolls back.

Why now: the Rust host has run Antigravity's turns, cancel, approvals and the Node fallback since
2026-12-15. What was missing was a real answer on the owner's subscription login and a resume
after a restart, which waited for quota. Both passed on 2026-12-30.

Undo: remove `agy` from the file and restart the app; new Antigravity chats run in Node again.

Evidence: the owner in chat on 2026-12-30 ("boleh, lanjut cek live Antigravity sampai install",
"pakai home asli untuk agy, lanjut test dev sampai install"); the live check in
[phase 20 step 3](../plan/phase-20-rust-agent-runtime.md#how); [#646](https://github.com/viko-nexus/organon/pull/646).

## D-117 · 2026-12-24 · Codex goes on the Rust switch

**Accepted 2026-12-24.** The live check passed and the owner said yes to the check and to the
switch that day.

`codex` joins the agents in `~/.organon/rust-chat-on`: `claude 9router opencode codex`. Antigravity
did not go first: its weekly quota reads 0 until 2026-12-29 21:23 WITA, so its own switch (D-116,
draft in [#501](https://github.com/viko-nexus/organon/pull/501)) waited; it went on 2026-12-30. New Codex chats then run in the Rust host through
`codex-acp`, which the Rust host starts with Electron's own Node, and the chats Node made with Codex
go on in Rust when a pane opens them (D-105). No code changes: the host already reads `codex` from
the file (D-102), and the next installer checks the new content.

Why now: everything Node did for Codex and Rust did not was closed on 2026-12-17 (forms, steering,
checkpoints, rewind and fork, sub-agents and the turns Codex starts by itself). What was missing is a
real answer and a resume after a restart, which waited for the account's usage limit to end
(2026-12-22). The owner allowed a few short live turns on 2026-12-24.

Cost seen: one percentage point of the 30-day Codex window (20% to 21%). Host-service's prompt suggestions and
workspace-name generation also call `codex exec` (5 calls in the check), so they spend Codex quota
too.

Evidence: the owner in chat on 2026-12-24; the live check in
[phase 20 step 4](../plan/phase-20-rust-agent-runtime.md#how), passed 2026-12-24 (harness 1 passed in
16.83 s; dev app reply, approval, Stop, steer and resume after a restart), recorded in QA's run record
on this Mac, not in git;
[#338](https://github.com/viko-nexus/organon/pull/338), [#342](https://github.com/viko-nexus/organon/pull/342)
to [#344](https://github.com/viko-nexus/organon/pull/344).

## D-118 · 2026-12-25 · Procedures with no caller leave host-service

Host-service drops 40 tRPC procedures that nothing calls, instead of keeping them until it
retires (which D-82 said for the `pullRequests` and `github` ones). Phase 13 step 7-1.

- **Removed:**
  - `agentJobs` (all 9: `context`, `exec`, `output`, `kill`, `readFile`, `writeFile`, `mkdir`,
    `stat`, `readdir`), with its job runner;
  - `agentTooling.listSlashCommands`, with the slash command discovery only it used;
  - `workspaces.aiRename` and `workspaces.generateBranchName`, with the rename helpers only
    `aiRename` used;
  - the 13 unused `github` procedures that D-82 lists (`getWorkItem` stays);
  - the 11 unused `pullRequests` procedures that D-82 lists (`getContent`, `getContentByRepo`,
    `getDiff`, `getDiffByRepo`, `addComment`, `getThreads`, `mergePR`, `replyToThread`,
    `setDraft`, `setState`, `setThreadResolution`), with the content, diff and after-write
    helpers only they used;
  - `filesystem.copyPath`;
  - `git.getPullRequestThreads`, `git.replyToReviewThread` and `git.setReviewThreadResolution`.
- **Already covered:** D-82 named the 11 `pullRequests` and 13 `github` procedures as uncalled.
  The phase 13 plan and [MAP.md](../../app-rs/MAP.md) also left `agentJobs`,
  `listSlashCommands`, `aiRename` and `generateBranchName` unported "as D-82" after a search on
  2026-12-18. The other four are new here: `copyPath` and the three `git` review-thread
  procedures.
- **Kept**, because they have a caller:
  - `notifications.show`: the CLI's `organon notifications show`
    ([command.ts L40](https://github.com/viko-nexus/organon/blob/9744dfb3a9/app/packages/cli/src/commands/notifications/show/command.ts#L40));
  - `sessions.capabilities`: the desktop's automation dispatcher calls it by name
    ([dispatcher.ts L167](https://github.com/viko-nexus/organon/blob/9744dfb3a9/app/apps/desktop/src/main/lib/automations/dispatcher.ts#L167));
  - `project.setTagSetting`: the desktop's fallback for a host without `tagFolders`.
- **Why:**
  - Organon has no released clients to keep them for (D-82).
  - Dead procedures still had to be read, typechecked and listed in every survey of what the
    Rust host still sends to Node.
  - The desktop's pull request actions go through the API, never the workspace's host: its
    `getPullRequestThreads` and `dequeuePullRequest` are the API's `integration.github` ones
    ([pullRequestClient.ts L24-L43](https://github.com/viko-nexus/organon/blob/9744dfb3a9/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/pull-requests/utils/pullRequestClient/pullRequestClient.ts#L24-L43)).
- **Evidence:** a search on 2026-12-25 of every tracked `.ts`, `.tsx`, `.js`, `.rs`, `.json`,
  `.jsonl`, `.sh` and `.py` file in `app/` and `app-rs/`, outside host-service's own source, for
  each procedure:
  - as a typed call (`group.name`), a path string (`"group.name"`, `group/name`) or a bracket
    lookup;
  - and by its bare name, to catch names built from strings.
  - The only hits outside host-service were tests of the procedures themselves, an example
    string in host-client's transport test, the Rust replay case for `copyPath`, and unrelated
    functions with the same name (the shared `generateBranchName`, the workspace-fs `copyPath`
    that `external.copyPath` uses).
  - The workspace-fs client's `copyPath` is used only for its types in the desktop.
  - The desktop's `setThreadResolution`, `replyToThread` and `getThreads` in the pull request
    page are local mutation names; they go through its pull request client (main process or API),
    not host-service
    ([PullRequestCodeTab.tsx L316](https://github.com/viko-nexus/organon/blob/9744dfb3a9/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/pull-requests/components/PullRequestCodeTab/PullRequestCodeTab.tsx#L316)).
- **Limit:** a name sent from outside this repository, such as by a hand-written `curl`, would
  not show. The front door's `/next/stats` after install lists any path that still reaches Node.

## D-119 · 2026-12-25 · At the chat cap, the chat that rested longest stops its agent

The Rust host keeps its cap of 8 running chat agents (`MAX_SESSIONS`). When a new or resumed Rust
chat finds no room, Rust stops the agent process of the running chat whose last activity is
oldest among those that rest. The chat stays open, and its next message
starts the agent again on the same agent session. When all 8 are busy (none rests), the start is
refused with "Too many chats are open. Close one and try again." (`CONFLICT`). Phase 13 step 7-4,
behind `ORGANON_NEXT_CHAT_EVICT=1` until its switch.

- **Owner's choice:** 2026-12-25, option B ("Hentikan chat lama", stop the old chat) with A
  (refuse) as its fallback, the cap kept at 8.
- **Why:** today the ninth chat goes to Node, which has no cap
  ([native_chat.rs L1309-L1323](https://github.com/viko-nexus/organon/blob/8a18651896/app-rs/crates/host/src/native_chat.rs#L1309-L1323)).
  After host-service retires, the ninth chat has nowhere to go. A resting agent holds memory and
  does nothing, and the host already stops an agent no pane has shown for 10 minutes the same way
  ([stopped.rs L74-L118](https://github.com/viko-nexus/organon/blob/8a18651896/app-rs/crates/host/src/native_chat/stopped.rs#L74-L118)).
- **Evidence:** the survey of `native_chat.rs` at 8a18651896:
  - the cap check counts running agents against 8
    ([L1774-L1781](https://github.com/viko-nexus/organon/blob/8a18651896/app-rs/crates/host/src/native_chat.rs#L1774-L1781));
  - a create at the cap goes to Node
    ([L1309-L1323](https://github.com/viko-nexus/organon/blob/8a18651896/app-rs/crates/host/src/native_chat.rs#L1309-L1323));
  - a resume at the cap is refused
    ([L1678-L1689](https://github.com/viko-nexus/organon/blob/8a18651896/app-rs/crates/host/src/native_chat.rs#L1678-L1689));
  - fork and move allow one over the cap
    ([branch.rs L94](https://github.com/viko-nexus/organon/blob/8a18651896/app-rs/crates/host/src/native_chat/branch.rs#L94),
    [moves.rs L599](https://github.com/viko-nexus/organon/blob/8a18651896/app-rs/crates/host/src/native_chat/moves.rs#L599)).
  - PR: [#522](https://github.com/viko-nexus/organon/pull/522).
- **Limits:**
  - "Last activity" is the chat row's `updated_at`, which every journal append sets.
  - Fork and move keep their one over the cap.
  - Node's own chats (Antigravity until its switch) do not count.
- **Amended 2026-12-25 (QA of [#522](https://github.com/viko-nexus/organon/pull/522)):** a chat that
  a pane shows is never stopped; at the cap with only shown chats resting, the start is refused.
  A pane whose chat stops starts it again at once (`AcpChatPane`'s `recover()`), and that start
  stopped the next chat, one after another. Shown is the unwatched reaper's own test, a stream
  subscriber beyond the host's report
  ([stopped.rs L88-L118](https://github.com/viko-nexus/organon/blob/8a18651896/app-rs/crates/host/src/native_chat/stopped.rs#L88-L118)).

## D-120 · 2026-12-25 · One shared chat module with the VS Code look

The AI chat becomes one module that every screen uses: one composer, one model picker, one
provider list and one transcript, so the chat pane, the new-workspace screen, the draft chat, the
terminal input and the comment boxes look and behave the same. The shared composer takes the look
of the VS Code extension's chat: context chips, one compact control row and a status line.
Phase 23.

- **Owner's words:** "satu modul chat dipakai sama di semua layar dan tampilan seperti VSCode",
  in answer to a choice between shared parts only (A) and A plus a chat panel on every page (B).
- **Scope:** [phase 23](../plan/phase-23-shared-chat-module.md) steps 0 to 8 and the VS Code look
  (step 4). A chat panel that opens from any page (step 9) is out until the owner asks for it.
- **Why:** today three model sources and two provider lists make the same agent show different
  names and options on different screens, and two composer stacks and several textarea composers
  repeat the same work (survey in the phase file).
- **Limit:** the look follows the app's own theme and components; nothing is copied from the
  extension's code or assets.

## D-121 · 2026-12-25 · An agent's start no longer calls `task.start`

When an agent in a workspace with a linked task fires `Start`, host-service called
`ctx.api.task.start` to move the task to In Progress
([fan-out-agent-lifecycle.ts L28](https://github.com/viko-nexus/organon/blob/b6937f4605/app/packages/host-service/src/trpc/router/notifications/fan-out-agent-lifecycle.ts#L28)).
That call is removed instead of moved to the Rust host (phase 13 step 7-11c).

- **Why:** `ctx.api` is the app's own local API, not a hosted service
  ([app.ts L129](https://github.com/viko-nexus/organon/blob/b6937f4605/app/packages/host-service/src/app.ts#L129),
  [createApiClient.ts L63](https://github.com/viko-nexus/organon/blob/b6937f4605/app/packages/host-service/src/api/createApiClient/createApiClient.ts#L63),
  [host-service-coordinator.ts L1362](https://github.com/viko-nexus/organon/blob/b6937f4605/app/apps/desktop/src/main/lib/host-service-coordinator.ts#L1362),
  [env.main.ts L21](https://github.com/viko-nexus/organon/blob/b6937f4605/app/apps/desktop/src/main/env.main.ts#L21): `http://127.0.0.1:4890`;
  [app-identity.ts L30](https://github.com/viko-nexus/organon/blob/b6937f4605/app/packages/shared/src/app-identity.ts#L30)). Its `/api/trpc`
  ([server.ts L173](https://github.com/viko-nexus/organon/blob/b6937f4605/app/apps/desktop/src/main/lib/local-api/server.ts#L173)) has no `task.*`
  procedure ([procedures.ts L69-L135](https://github.com/viko-nexus/organon/blob/b6937f4605/app/apps/desktop/src/main/lib/local-api/procedures.ts#L69-L135)),
  so every call failed and only logged a warning. Nothing changes for the user.
- **Not affected:** no call ever reached a Paradev or Superset service (hard rule 1).
- **Left:** the other calls to `task.*` on the same local API are just as dead. Each goes
  when its procedure or command moves or is removed:
  - host-service: `task.start` in `workspace.update`
    ([workspace.ts L207](https://github.com/viko-nexus/organon/blob/30c476951c/app/packages/host-service/src/trpc/router/workspace/workspace.ts#L207))
    and in the workspace create
    ([workspaces.ts L1392](https://github.com/viko-nexus/organon/blob/30c476951c/app/packages/host-service/src/trpc/router/workspaces/workspaces.ts#L1392)),
    and `task.byId`, the linked task's branch lookup in the create
    ([workspaces.ts L443](https://github.com/viko-nexus/organon/blob/30c476951c/app/packages/host-service/src/trpc/router/workspaces/workspaces.ts#L443));
  - the CLI, whose `ORGANON_API_URL` defaults to the same `http://127.0.0.1:4890`
    ([env.ts L18](https://github.com/viko-nexus/organon/blob/30c476951c/app/packages/cli/src/lib/env.ts#L18),
    [app-identity.ts L34](https://github.com/viko-nexus/organon/blob/30c476951c/app/packages/shared/src/app-identity.ts#L34)): the `tasks`
    commands `create` ([L83](https://github.com/viko-nexus/organon/blob/30c476951c/app/packages/cli/src/commands/tasks/create/command.ts#L83)),
    `delete` ([L31](https://github.com/viko-nexus/organon/blob/30c476951c/app/packages/cli/src/commands/tasks/delete/command.ts#L31)),
    `list` ([L76](https://github.com/viko-nexus/organon/blob/30c476951c/app/packages/cli/src/commands/tasks/list/command.ts#L76)),
    `update` ([L92](https://github.com/viko-nexus/organon/blob/30c476951c/app/packages/cli/src/commands/tasks/update/command.ts#L92)),
    `statuses list` ([L43](https://github.com/viko-nexus/organon/blob/30c476951c/app/packages/cli/src/commands/tasks/statuses/list/command.ts#L43))
    and [tracker.ts L46](https://github.com/viko-nexus/organon/blob/30c476951c/app/packages/cli/src/commands/tasks/tracker.ts#L46), and
    `workspaces update`'s task lookup
    ([updateCloudWorkspace.ts L130](https://github.com/viko-nexus/organon/blob/30c476951c/app/packages/cli/src/commands/workspaces/update/updateCloudWorkspace.ts#L130));
  - the desktop renderer, whose client also calls `NEXT_PUBLIC_API_URL`
    ([api-trpc-client.ts L14](https://github.com/viko-nexus/organon/blob/30c476951c/app/apps/desktop/src/renderer/lib/api-trpc-client.ts#L14)):
    `task.update` ([useOptimisticActions.ts L245](https://github.com/viko-nexus/organon/blob/30c476951c/app/apps/desktop/src/renderer/routes/_authenticated/hooks/useOptimisticActions/useOptimisticActions.ts#L245)) and `task.delete`
    ([useOptimisticActions.ts L364](https://github.com/viko-nexus/organon/blob/30c476951c/app/apps/desktop/src/renderer/routes/_authenticated/hooks/useOptimisticActions/useOptimisticActions.ts#L364))
    and `task.byId`
    ([fetchers.ts L49](https://github.com/viko-nexus/organon/blob/30c476951c/app/apps/desktop/src/renderer/stores/new-workspace-prompt-context/fetchers.ts#L49)).
- **Evidence:** the survey in [#538](https://github.com/viko-nexus/organon/pull/538).

## D-122 · 2026-12-25 · The VS Code chat look is on for every chat

All four parts of the phase 23 look (header, messages, tool rows, composer) default to on
([phase 23](../plan/phase-23-shared-chat-module.md) step 4e).

- **Owner's words:** "pilih opsi 1" (turn all parts on), after the screenshots of the look off,
  on, in a narrow pane and in light and dark.
- **Evidence:** dev-app E2E 5/5 PASS on main `56c736e649`; reviews of
  [#564](https://github.com/viko-nexus/organon/pull/564),
  [#585](https://github.com/viko-nexus/organon/pull/585)–[#588](https://github.com/viko-nexus/organon/pull/588).
- **Undo:** one PR that sets the defaults back to off; a part saved in the `chat-look` key keeps
  its saved value.

## D-123 · 2026-12-26 · Node's vitals log, cloud relay tunnel and self-updater are not ported

When host-service retires ([phase 13](../plan/phase-13-rust-host-cleanup.md) step 7-8b), three
pieces of its start work leave with it and get no Rust version:
- the vitals log ([index.ts L143](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/apps/desktop/src/main/host-service/index.ts#L143));
- the cloud relay tunnel ([index.ts L170](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/apps/desktop/src/main/host-service/index.ts#L170),
  [serve.ts L135](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/packages/host-service/src/serve.ts#L135));
- the self-updater ([serve.ts L152](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/packages/host-service/src/serve.ts#L152)).

- **Reason:** Organon has no cloud (hard rule 1), so the relay has nothing to connect to. The app
  ships as our own signed bundle through our own installer, so a host that updates itself has
  no job. The vitals log is debug output that nothing reads.
- **Decided by:** the coordinator for the owner's package P2, 2026-12-26.
- **Evidence:** the 7-8b survey in the phase 13 plan.
- **Undo:** port the piece in its own PR.

## D-124 · 2026-12-26 · After Node retires, rollback is the previous bundle

Once host-service has left the bundle (phase 13 step 7-8d), the `next-front-door-off` and
`next-terminals-off` files have no Node host to fall back to. Rollback is then installing the
previous bundle, which the installer keeps.

- **Owner's words:** "setuju, rollback cukup install bundle sebelumnya".
- **Evidence:** the owner decision at
  [phase 13 step 7-8c](../plan/phase-13-rust-host-cleanup.md) and
  [next-front-door.ts L7-L10](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/apps/desktop/src/main/lib/next-front-door/next-front-door.ts#L7-L10).
- **Undo:** keep host-service in the bundle with its off files, as before 7-8d.

## D-125 · 2026-12-26 · Browser panes give CDP clients real tabs

A browser pane's CDP endpoint shows the panes opened from it as more `page` targets, a CDP
`createTarget` opens a new pane, and a named `window.open` reuses the pane with that name. Agents'
Playwright tests then stay in Organon's browser instead of falling back to their own Chromium.
`window.opener` across panes stays unsupported. Built behind a flag and switched on after a dev-app
E2E ([phase 24](../plan/phase-24-browser-cdp-tabs.md)).

- **Owner's words:** "organon belum support open tab browser ketika agent menjalankan playwright",
  then "kamu bisa lanjut fase 24".
- **Evidence:** [cdp-target-shim.ts L124-L134](https://github.com/viko-nexus/organon/blob/b5b1401167/app/apps/desktop/src/main/lib/browser/cdp-target-shim.ts#L124-L134),
  [browser-manager.ts L1191-L1213](https://github.com/viko-nexus/organon/blob/b5b1401167/app/apps/desktop/src/main/lib/browser/browser-manager.ts#L1191-L1213).
- **Undo:** turn the flag off; the endpoint is a single-pane target again.

## D-126 · 2026-12-27 · New Workspace shows the chat panel's provider list

The New Workspace screen's agent picker shows the same rows as the chat panel's picker: each chat
provider, its logins, 9Router upstreams and custom providers. Agents that run only in a terminal
leave the New Workspace picker and stay reachable from the terminal. Built behind a flag and
switched on after a dev-app E2E ([phase 25](../plan/phase-25-new-workspace-provider-list.md)).

- **Owner's words:** "harusnya sama dgn side panel kanan", then, on terminal-only agents, "Hapus
  dari New Workspace".
- **Evidence:** [NewWorkspaceScreen.tsx L643-L676](https://github.com/viko-nexus/organon/blob/c65eaea933/app/apps/desktop/src/renderer/routes/_authenticated/components/DashboardNewWorkspaceModal/components/NewWorkspaceScreen/NewWorkspaceScreen.tsx#L643-L676)
  lists every terminal agent config;
  [AcpChatPane.tsx L603-L929](https://github.com/viko-nexus/organon/blob/c65eaea933/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/ChatPane/components/AcpChatPane/AcpChatPane.tsx#L603-L929)
  lists the provider entries.
- **Undo:** turn the flag off; the New Workspace picker lists every agent config again.

## D-127 · 2026-12-29 · Output trimming is dropped from phase 09

Organon does not build its own trimming of command output in the Rust host. Phase 09 allowed it
only if the measurements showed large command output; they do not. The token cost is the chat
context read again at every step, which phase 09's other steps address.

- **Owner's words:** "oke", to the proposal to drop output trimming and close phase 09.
- **Evidence:** `rtk gain` on 2026-12-29: 4.1M tokens saved over 58,094 commands in all its use;
  the 7-day usage history to 2026-12-29: 7,235M tokens, 97.7% of them read from cache
  ([phase 09 re-measure](../plan/phase-09-token-methodology.md#re-measure-2026-12-29)).
- **Undo:** reopen the item in phase 09 when the Usage pages show command output as a large share.

## D-128 · 2026-12-30 · `chat-v3` retires; chats never go to Node

**Accepted 2026-12-30.** The owner picked the recommended answer to all four questions.

1. **A failed Rust launch** shows its error in the pane with Start new, as host-only mode does
   today. There is no retry and no hand-off to Node.
2. **`~/.organon/rust-chat-on` is ignored** once Node runs no chats: Rust runs all five agents, and
   the installer no longer writes or checks the file. The "remove it from the file" undo of D-106,
   D-116 and D-117 ends; the undo is the previous bundle (D-124).
3. **Open chats Node made** move to Rust one by one when their pane opens them (D-105). Rust also
   answers turn changes and Undo for their earlier turns.
4. **Closed chats Node made** fall under the same retention rule as Rust's, so Rust purges them in
   time. chat.db is backed up before that switch goes on.

An import at the cap with no resting chat is refused, as D-119's fallback A already says.

- **Why:** all five agents run in Rust since D-116. Every remaining hand-off to Node is a path
  that stops working when host-service retires (phase 13).
- **Evidence:** the owner's answers in chat on 2026-12-30; the code survey at
  [`55fd4b95ea`](https://github.com/viko-nexus/organon/commit/55fd4b95ea), in the
  [retirement plan of phase 20 step 7](../plan/phase-20-rust-agent-runtime.md#how):
  [create_once L1356-L1435](https://github.com/viko-nexus/organon/blob/55fd4b95ea/app-rs/crates/host/src/native_chat.rs#L1356-L1435),
  [main.rs L65-L110](https://github.com/viko-nexus/organon/blob/55fd4b95ea/app-rs/crates/host/src/main.rs#L65-L110).
- **Undo:** install the previous bundle.

## D-129 · 2026-12-30 · One phase is one package

**Accepted 2026-12-30** by the owner in chat.

1. A phase starts with a code survey. Its step list is written from that survey and then fixed.
2. A finding made during the phase goes to the next phase's follow-up list. It becomes part of the
   current phase only when it blocks the phase or risks data.
3. The phase is built and installed once, at its end. A risky switch (a flag that touches chats or
   data) may be installed on its own, but only when the step list named it from the start.
4. After every E2E run, the phase file and roadmap are ticked with the result and evidence before
   the next step.

- **Why:** phase 20 step 7 grew from one line into 7-r1 to 7-r8 once its code was read, and on
  2026-12-30 alone the app was installed five times (install-646, -658, -662, -664, -669), each
  with its own build, idle wait and checks.
- **Evidence:** [D-128](#d-128--2026-12-30--chat-v3-retires-chats-never-go-to-node), the 7-r list in
  [phase 20](../plan/phase-20-rust-agent-runtime.md), and the owner's reply in chat on 2026-12-30.
- **Cost:** one install holds more changes, so a bug is harder to place and a rollback undoes the
  whole phase.
- **Applies to:** `AGENTS.md` (task delivery checklist) and `CLAUDE.md`.

## D-130 · 2026-12-30 · host-service retires in one install

**Accepted 2026-12-30** by the owner in chat, on the phase 13 survey.

1. No Milestone B trial. Host-only becomes the only mode and host-service leaves the bundle in
   the same install, at the end of phase 13 (steps R0 to R6).
2. No `next-host-only-off` file. A bug found after the install is fixed in the Rust host. The
   previous bundle (install-680) stays as the rollback.
3. `organon start` keeps working without the desktop: the CLI dist ships the Rust host binary for
   its target. A target without a built binary stops the dist build.
4. Taken as recommended: host-service stays as the router types package (D-78 A); its drizzle
   folder moves to `app-rs` byte for byte; the long tail of `Answer::Original` answers one tRPC
   refusal; a session account Rust does not model reads "Login unverified"; 7-16a is dropped
   (the sign-in button is dev-only).

- **Why:** phase 20 moved every chat to Rust, and the installed app sends Node one call out of
  2,221 (`sessions.closedMidTurn`, `/next/stats` read 2026-12-30), which R1 ports.
- **Evidence:** the [retirement package](../plan/phase-13-rust-host-cleanup.md#retirement-package-d-129-survey-2026-12-30)
  in phase 13.
- **Cost:** a flow that only the trial would have found becomes an error after the install, with
  no switch back short of reinstalling install-680. The dev E2E at the end covers the known
  hand-backs. The CLI dist needs a Rust build for each target it ships.

## D-131 · 2026-12-31 · The browser stays a pane with CDP, so the shell stays Electron

**Accepted 2026-12-31** by the owner in chat, after a discussion on going full Rust.

1. The browser stays a pane inside Organon, with a CDP endpoint for agents and Playwright
   (phase 24). So the shell stays Electron and the UI stays React.
2. What can still move to Rust: the pty daemon, the Electron main logic, the CLI, and Codex through
   `codex app-server` with a pinned Codex version and a schema check.
3. The Claude translator stays a Node process: the official Agent SDK is Python and TypeScript
   only, and the CLI's stream-json input and control protocol are not documented.

- **Why:** Tauri 2 on macOS uses WKWebView, which has no CDP; Tauri 3's CEF runtime has CDP but is
  alpha.
- **Evidence:** [Tauri CEF](https://v3.tauri.app/develop/cef/), [Tauri WebDriver](https://v2.tauri.app/develop/tests/webdriver/),
  [Agent SDK overview](https://code.claude.com/docs/en/agent-sdk/overview),
  [Claude headless](https://code.claude.com/docs/en/headless),
  [Codex app-server README](https://github.com/openai/codex/blob/main/codex-rs/app-server/README.md);
  the bundled `codex` binary is a Rust build and `codex-acp` runs `codex app-server`.
- **Cost:** Electron's memory use stays.

## D-132 · 2027-01-01 · Order of the Rust moves: pty daemon, main logic, CLI, Codex

**Accepted 2027-01-01** by the orchestrator, on the owner's request to move to Rust what D-131
allows, with dev agents, an E2E agent and an orchestrator deciding up to install.

1. Phase 28: the pty daemon. Smallest, with a clear boundary: the Rust host already supervises it
   and speaks its protocol.
2. Phase 29: Electron main logic that needs no Electron API (automations first).
3. Phase 30: the CLI. After phase 29, because the CLI's loopback "cloud" calls are answered by
   Electron main today.
4. Phase 31: Codex through `codex app-server`, after 2027-01-21: the Codex quota is spent until
   then and the switch needs live checks.

Each move is one phase with one install (D-129). At most two agents run at once, with the heavy
lock for builds.

- **Why:** risk and dependency order; live checks need the Codex quota.
- **Evidence:** surveys in [phase 28](../plan/phase-28-rust-pty-daemon.md),
  [29](../plan/phase-29-rust-main-logic.md), [30](../plan/phase-30-rust-cli.md),
  [31](../plan/phase-31-rust-codex.md).

## D-133 · 2027-01-01 · No live handoff from the Node pty daemon to the Rust one

**Accepted 2027-01-01** by the orchestrator, in phase 28.

The first install with the Rust pty daemon does not hand live shells over from the Node daemon. Step
28-4 is dropped. The Rust daemon answers `prepare-upgrade` with `ok:false`, so when the host adopts
an old Node daemon its update fails and the supervisor keeps the old daemon running until it exits.
`pty-daemon.js` is no longer in the bundle, so the old daemon cannot hand off to itself either.

- **Why:** the installer already waits for zero terminals and stops the idle daemon before it swaps
  the app, so a handoff never runs on this laptop; it would be the riskiest code in the phase for no
  use.
- **Evidence:** [phase 28](../plan/phase-28-rust-pty-daemon.md) steps 28-4 and 28-5,
  [#706](https://github.com/viko-nexus/organon/pull/706) (test
  `the_supervisor_starts_the_rust_daemon_and_keeps_it_through_a_refused_update`).

## D-134 · 2027-01-01 · Phase 29 scope: automations move to host.db, old rows deleted

**Accepted 2027-01-01** by the owner, after the phase 29 survey.

Phase 29 moves viewer-github, `system.detect*`, `attachments.writeIntoWorktree` and automations
(store, procedures, scheduler and dispatcher) into the Rust host. Automation data moves from
`local.db` to `host.db` with a backup and an idempotent import; after a verified import the old
rows are deleted. The host keeps stopping with the desktop. Settings, resource-metrics and
local-api stay in main.

- **Why:** one place for the logic; the owner chose to delete the old rows rather than keep them
  read-only. The tables stay empty rather than dropped, so an older build still opens `local.db`.
- **Evidence:** [phase 29](../plan/phase-29-rust-main-logic.md) survey.

## D-135 · 2027-01-02 · Phase 30 scope: no cloud commands, CLI ships only with the desktop app

**Accepted 2027-01-02** by the owner, after the phase 30 survey.

The Rust CLI does not port the commands that only call a cloud service nothing on this Mac
answers: connections, environments, tasks, integrations, feedback, mcp, the cloud parts of plugins
and workspaces, `auth login` and `automations trigger-options`. They are removed from the TS CLI
first. The CLI ships only inside Organon.app and updates with it: the standalone distribution,
`organon update` and the GitHub `cli-latest` download are dropped. The orchestrator also chose: clap
for argument parsing, the agent-env automatic `--json` kept, `organization members list` pointed at
the served `organization.listMembers`, and the Rust CLI replaces `packages/cli-framework`.

- **Why:** those commands always fail today (local-api answers NOT_FOUND), and the bundled CLI
  already refuses to self-update; porting them is about 4K lines of dead code.
- **Evidence:** [phase 30](../plan/phase-30-rust-cli.md) survey.
- **Amended 2027-01-02** (step 30-3, [#720](https://github.com/viko-nexus/organon/pull/720)): no clap. The crate ports the cli-framework
  parser, help and schema by hand, because clap's help and errors could not match the goldens byte
  for byte.

## D-136 · 2027-01-02 · Phase 30 plugins: machine commands go through the desktop app

**Accepted 2027-01-02** by the owner (step 30-10).

`organon plugins enable|disable|uninstall|sync` call three new local-api procedures in Electron
main (`plugins.setEnabled`, `plugins.uninstall`, `plugins.sync`). Those procedures reuse the
agent-setup code the desktop already runs, inside the same change queue. With the desktop closed,
the commands fail with a clear message. `plugins create|validate|publish` are ported to Rust as
local file and git work.

- **Why:** one writer of `~/.claude.json`, the Codex config and the plugin ledger. Porting the
  provisioning code to Rust would mean two writers that could drift.
- **Evidence:** [#730](https://github.com/viko-nexus/organon/pull/730).

## D-137 · 2027-01-02 · Phase 32 scope; the resource guard holds automations only on critical

**Accepted 2027-01-02** by the owner, after the phase 32 survey.

Phase 32 fixes the follow-ups of phases 28 to 30 in seven steps. It defers:
- dropping the `local.db` automation tables;
- a scoped CDP token;
- removing the Node pty daemon code;
- moving v1 terminals off `node-pty`.

The resource guard keeps putting chats to sleep on `warn`, but holds scheduled automations only
when memory pressure reaches `critical`.

- **Why:** `warn` is common on the owner's 16 GB Mac, so automations were often late. The deferred
  items risk data or live terminals.
- **Evidence:** [phase 32](../plan/phase-32-follow-ups.md) survey.

## D-138 · 2027-01-02 · Phase 33: v1 command terminals move to the Rust host, node-pty goes

**Accepted 2027-01-02** by the owner, after the phase 33 survey.

The four one-off command terminals (add account, gh auth, ssh, Laptop shell) move from the v1
`node-pty` terminal host to Rust host command sessions. The v1 host, `node-pty`, `@xterm/headless`,
`tree-kill`, the desktop's quit-time daemon stop and the Node pty daemon source are removed. Leftover
v1 daemons are stopped at boot.

- **Why:** hard rule 7. It is the last `node-pty` and Node terminal code in the app, about 10K lines.
- **Evidence:** [phase 33](../plan/phase-33-v1-terminals-to-rust.md) survey.

## D-139 · 2027-01-02 · Resume moves the chat journal; the install prunes old resume copies

**Accepted 2027-01-02** by the owner ("boleh, perbaiki lalu bersihkan saat install").

Resume moves a chat's journal to the new session instead of copying it. The phase 33 install runs
`organon-next-host prune-resume-copies` once, with the app quit, on an APFS clone of chat.db, checks
the shrunk copy and swaps it in. The untouched clone stays as the backup until the owner confirms.

- **Why:** chat.db reached 9.97 GB with the internal disk at 8 GB free; about 5.9 GB of it was
  closed resume copies that retention would keep for 90 days.
- **Evidence:** [#753](https://github.com/viko-nexus/organon/pull/753), [phase 33](../plan/phase-33-v1-terminals-to-rust.md#bug-fixed-in-this-phase-chatdb-growth-d-139).
