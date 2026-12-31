# Phase 25 · New Workspace uses the chat panel's provider list

**Status: done 2026-12-27 (D-126). Steps 25-1 to 25-3 in
[#633](https://github.com/viko-nexus/organon/pull/633), the switch 25-4 in
[#634](https://github.com/viko-nexus/organon/pull/634); installed and verified as install-634.**

## Request

On 2026-12-27 the owner sent two screenshots, one of the New Workspace screen and one of the
chat panel on the right, and wrote: "modul chat AI kenapa beda antara buka workspace baru dgn chat
yg diside panel kanan? harusnya sama dgn side panel kanan". The screenshots are not stored in the
repo.

Asked what happens to agents that run only in a terminal (Amp, Gemini, Mastracode, Pi, Copilot,
Cursor and others), the owner chose "Hapus dari New Workspace": they leave the New Workspace
picker and stay reachable from the terminal.

## How it works today (main `c65eaea933`)

Both screens draw the same shared `ModelPicker` (phase 23). What differs is the list of agents
each one hands it:

- **The chat panel** builds its list from the provider entries: each chat provider, each of its
  logins ("Claude · <login>"), each 9Router upstream, and each custom provider such as a local
  model. Only presets that open as a chat are offered
  ([AcpChatPane.tsx L603-L929](https://github.com/viko-nexus/organon/blob/c65eaea933/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/ChatPane/components/AcpChatPane/AcpChatPane.tsx#L603-L929)).
- **The New Workspace screen** lists every terminal agent config, with one row per login under the
  same label, so Claude shows up three times without its login
  ([NewWorkspaceScreen.tsx L643-L676](https://github.com/viko-nexus/organon/blob/c65eaea933/app/apps/desktop/src/renderer/routes/_authenticated/components/DashboardNewWorkspaceModal/components/NewWorkspaceScreen/NewWorkspaceScreen.tsx#L643-L676)).

## Scope (D-126)

- The New Workspace picker shows the same rows, in the same order and with the same labels, as
  the chat panel's picker. Picking a row launches the same provider, login, 9Router upstream or
  custom provider that the chat panel would use.
- Agents that open only in a terminal leave the New Workspace picker. A workspace can still be
  made without an agent, if the screen offers that today.
- The model list and the effort controls stay as the chat panel shows them for that provider.
- Not in scope: the chat panel's own list, and the terminal's preset bar.

## Steps

- [x] 25-1: one shared builder for the provider rows, used by the chat panel with no change in
  what it shows. Unit tests. Done 2026-12-27 in [#633](https://github.com/viko-nexus/organon/pull/633):
  [chatProviderRows.ts L38](https://github.com/viko-nexus/organon/blob/d0c0c6a5bc/app/apps/desktop/src/renderer/routes/_authenticated/utils/chatProviderRows/chatProviderRows.ts#L38),
  called by the chat panel at
  [AcpChatPane.tsx L606](https://github.com/viko-nexus/organon/blob/d0c0c6a5bc/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/ChatPane/components/AcpChatPane/AcpChatPane.tsx#L606).
- [x] 25-2: the New Workspace picker uses that builder behind an off flag. Picking a row carries
  its preset, config, model and login into the launch. Terminal-only agents are left out. Unit
  tests. Done 2026-12-27 in [#633](https://github.com/viko-nexus/organon/pull/633). The flag is the
  renderer store `new-workspace-providers`, off by default
  ([store.ts L18](https://github.com/viko-nexus/organon/blob/d0c0c6a5bc/app/apps/desktop/src/renderer/stores/new-workspace-providers/store.ts#L18)), read at
  [NewWorkspaceScreen.tsx L464](https://github.com/viko-nexus/organon/blob/d0c0c6a5bc/app/apps/desktop/src/renderer/routes/_authenticated/components/DashboardNewWorkspaceModal/components/NewWorkspaceScreen/NewWorkspaceScreen.tsx#L464).
  A row maps to its agent config, provider entry and fixed model in
  [providerRowLaunch.ts L16](https://github.com/viko-nexus/organon/blob/d0c0c6a5bc/app/apps/desktop/src/renderer/routes/_authenticated/components/DashboardNewWorkspaceModal/components/NewWorkspaceScreen/utils/providerRowLaunch/providerRowLaunch.ts#L16).
  The launch has no login field, so the row's login is made the default before the create
  ([L952](https://github.com/viko-nexus/organon/blob/d0c0c6a5bc/app/apps/desktop/src/renderer/routes/_authenticated/components/DashboardNewWorkspaceModal/components/NewWorkspaceScreen/NewWorkspaceScreen.tsx#L952)).
  The screen had no "no agent" row, so none was added. To turn it on in a dev app, set the
  `localStorage` key `new-workspace-providers` to `{"state":{"enabled":true},"version":0}`
  and reload.
- [x] 25-3: dev-app E2E. The picker matches the chat panel row for row, and each kind of row
  starts the right chat: a login, a 9Router upstream, a custom provider, and Codex. A workspace
  without an agent still works if offered. With the flag off, the screen is unchanged.
  Done 2026-12-27 in two runs.
  - Run 1, on `7899bd3664`: 5 of 6 checks passed. F1 failed: the host refused a 9Router upstream
    or a custom provider's own model at launch. F1 was fixed in
    [#633](https://github.com/viko-nexus/organon/pull/633), together with the review fixes S1, N1
    and N2.
  - Run 2, on `a64a12437a`: all 5 checks passed, including F1 and the S1, N1 and N2 blockers.
  - Run 2 also found two issues outside its checks. G1: a created 9Router chat marked the default
    Claude login as its current row. G2: when it started again, it lost 9Router's address and
    token. Both are fixed in [#634](https://github.com/viko-nexus/organon/pull/634): the created
    chat's pane now gets the config it launched on.
- [x] 25-4: switch PR, docs, build and install.
  [#634](https://github.com/viko-nexus/organon/pull/634) turns `new-workspace-providers` on by
  default. A value saved off stays off. It also stores the launch's config, model and effort on
  the pane of a chat a workspace create starts, so its label and a fresh restart are right (G1,
  G2). Dev-app E2E rounds 3 and 4 passed on the final head. Installed and verified 2026-12-27 as
  install-634 (merge 873a5185bd; signature, bundle hash, local API, chat sessions and profile
  migration pass; `/next/stats` 163 Rust, 1 original). The installed UI was not exercised.
- Closed 2026-12-27, fixed in [phase 26](phase-26-follow-up-bugs.md) step 26-1
  ([#640](https://github.com/viko-nexus/organon/pull/640)). Follow-up, older than this phase: a chat a workspace create starts does not get its launch
  prompt again when it dies and starts fresh, because its pane keeps no prompt
  ([appendLaunchesToPaneLayout.ts L80-L88](https://github.com/viko-nexus/organon/blob/096f17d170/app/apps/desktop/src/renderer/stores/workspace-creates/appendLaunchesToPaneLayout.ts#L80-L88)).
- Closed 2026-12-27, fixed in [phase 26](phase-26-follow-up-bugs.md) step 26-5a
  ([#638](https://github.com/viko-nexus/organon/pull/638)). Follow-up for E2E: starting a custom-provider chat runs the real `/usr/bin/security`
  against the login Keychain (a hard-coded path, so a test's fake on `PATH` is bypassed). E2E runs
  do not start custom-provider chats until that path can be replaced in tests.

## Risks

- A saved New Workspace choice that pointed at a terminal-only agent must fall back to the first
  row, not leave the screen with nothing picked.
- A launch from a login row must start on that login, not on the host's default login.
