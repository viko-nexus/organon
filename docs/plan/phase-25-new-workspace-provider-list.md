# Phase 25 · New Workspace uses the chat panel's provider list

**Status: approved 2026-12-27 by the owner (D-126). Not started.**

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

- [ ] 25-1: one shared builder for the provider rows, used by the chat panel with no change in
  what it shows. Unit tests.
- [ ] 25-2: the New Workspace picker uses that builder behind an off flag. Picking a row carries
  its preset, config, model and login into the launch. Terminal-only agents are left out. Unit
  tests.
- [ ] 25-3: dev-app E2E. The picker matches the chat panel row for row, and each kind of row
  starts the right chat: a login, a 9Router upstream, a custom provider, and Codex. A workspace
  without an agent still works if offered. With the flag off, the screen is unchanged.
- [ ] 25-4: switch PR, docs, build and install.

## Risks

- A saved New Workspace choice that pointed at a terminal-only agent must fall back to the first
  row, not leave the screen with nothing picked.
- A launch from a login row must start on that login, not on the host's default login.
