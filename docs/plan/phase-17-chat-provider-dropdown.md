# Phase 17 · Chat provider dropdown and active provider identity

**Status: approved 2026-12-04.** The owner approved the design after reviewing the existing
provider bar and model picker. [#228](https://github.com/viko-nexus/organon/pull/228) was
installed on 2026-12-04. The [#306 follow-up](#installed-ui-follow-up--2026-12-13) verified
manual provider changes and identity. Automatic fallback was seen live on 2026-12-17, in the host
([phase 20 step 5](phase-20-rust-agent-runtime.md#how)).

**Goal:** Choose the provider inside each chat without a duplicate provider launcher bar, and
show the provider that actually runs the chat in its tab and panel header.

**Architecture:** Reuse the ordered provider entries and `providerEntryKey` introduced in
[phase 16](phase-16-one-provider-list.md), including its existing manual/fallback switch path.
Replace the model panel's horizontal provider tabs with the project's dropdown/select UI.
Keep conversation titles separate from provider identity; provider labels change only when a
switch is accepted. Keep the Electron shell, React renderer and existing runtime boundaries.

## Constraints

- No new dependencies, upstream services, credential changes or destructive data migration.
- Keep native account and 9Router upstream entries distinct and in fallback order.
- Manual provider selection does not disable fallback; a limit continues after the selected entry.
- Preserve model selection, favorites, search, effort controls, keyboard access and queued prompts.
- Remove only provider-linked launch buttons from the top shortcuts bar. Keep user scripts and
  the built-in Organon CLI. Do not delete provider configurations, presets or role definitions.
- Retain access to provider/role launching through the bar management/menu surface even when
  provider buttons are not rendered in the bar.
- Existing conversation names and explicit rename values remain stored and accessible in chat
  history/menu. Tab and panel header show the current provider entry; do not confuse a requested
  target with a successfully accepted provider switch.
- Use Lingui for new UI copy and translate every enabled locale.
- One typecheck/build at a time; one independent review round maximum.

## Task 1 · One provider dropdown in the model panel

**Files:** `app/apps/desktop/src/renderer/routes/_authenticated/components/AgentComposer/components/ModelPicker/components/ModelPanel/ModelPanel.tsx`
and its colocated test; extract a component in a colocated folder only if the dropdown requires it.
Moved in [phase 23](phase-23-shared-chat-module.md) to `app/packages/chat-ui`; the dropdown is at
[ModelPanel.tsx L271-L285](https://github.com/viko-nexus/organon/blob/744c045feb/app/packages/chat-ui/src/components/ModelPicker/components/ModelPanel/ModelPanel.tsx#L271-L285).

- [x] Add regression tests using the real dropdown: current entry is selected; another entry calls
  the existing `onSwitch(presetId, model, configId, key)` exactly once; native logins/9Router
  upstreams remain distinct; current/favorites selection does not switch providers.
- [x] Run that specific test file from `app/apps/desktop`; observe the new assertions fail.
- [x] Replace provider tab rendering with one labelled dropdown. Keep favorites available and model
  rows/search/keyboard shortcuts working. A change uses the existing switch callback, not a new
  runtime operation. The confirmed active entry remains the source of truth while a switch waits.
- [x] Run targeted model panel/pill tests and Biome; commit this deliverable.

## Task 2 · Remove duplicate provider buttons without losing script/role access

**Files:** `.../v2-workspace/$workspaceId/components/V2PresetsBar/V2PresetsBar.tsx`, its preset
item/menu components, and `.../components/AddTabMenu/AddTabMenu.tsx` only where copy needs updating.
Use `renderer/lib/agent-launch-command.ts`'s existing `findLinkedAgent` rather than guessing names.

- [x] Verify shortcut rendering and role reachability (2026-12-13): the focused fixture retains a
  user script and Organon CLI but filters a linked provider. On installed [#306](https://github.com/viko-nexus/organon/pull/306),
  the bar showed Organon CLI without provider buttons. The Claude management submenu exposed all
  five role launch actions; none was executed.
- [x] Filter rendering only ([#228](https://github.com/viko-nexus/organon/pull/228)). Keep stored presets, visibility and ordering
  intact. Do not rewrite launch behavior for existing scripts or roles.
- [x] Rename the bar/menu wording to shortcuts where it still refers to mixed script/CLI content;
  update translations through the normal extraction flow, not manual message IDs.
- [x] Run specific tests; commit this deliverable.

## Task 3 · Active provider identity in tab and chat header

**Files:** `.../hooks/usePaneRegistry/components/ChatPaneTitle/ChatPaneTitle.tsx`,
`.../hooks/usePaneRegistry/usePaneRegistry.tsx`, chat pane data/title utilities and tests as needed;
`.../components/ChatPane/ChatPane.tsx` only for accepted-switch identity/title propagation.

- [x] Verify identity and title at the unit and installed UI boundaries (2026-12-13). Focused
  tests cover native and legacy entries, each 9Router label, and accepted/rejected switch behavior.
  Installed [#306](https://github.com/viko-nexus/organon/pull/306) verified native Claude → Codex
  → 9Router Codex and retained the saved title. Live fallback was not exercised.
- [x] Observe failing title assertions and reuse one provider-label resolver for both title surfaces ([#228](https://github.com/viko-nexus/organon/pull/228)); use
  entry identity and configured label, not model-name guessing. Preserve subagent breadcrumbs.
- [x] Implement provider identity precedence and preserve the saved title ([#228](https://github.com/viko-nexus/organon/pull/228)).
  The manual rename and history/menu journey is still part of installed acceptance.
- [x] Run targeted title/switch/fallback/fork tests; commit this deliverable.

## Task 4 · Verification and shipping

- [x] Run affected tests only, strict i18n, Biome and one desktop typecheck.
- [x] One independent read-only review of connected flows; verify and fix real findings inline.
- [x] Reconcile the dev-only E2E checklist (2026-12-13). The [development smoke checks](#parent-integration-verification--2026-12-04),
  installed follow-up, and focused fixtures now record distinct evidence. Do not count a fixture
  or the dev smoke as a live automatic fallback pass.
- [x] Keep upstream OAuth blockers explicit. A synthetic usage-limit fixture is not a live
  provider-limit test. Do not claim every provider works from a passing UI switch.
- [x] Build, merge and install, 2026-12-04 ([#228](https://github.com/viko-nexus/organon/pull/228)).
- [x] Complete the installed manual-switch, title, chooser, and narrow-layout journeys on
  [#306](https://github.com/viko-nexus/organon/pull/306).
- [x] Automatic fallback from a real provider limit, 2026-12-17 00:25 WITA: two chats of the owner
  moved from Claude to 9Router and went on there. Read from the installed app's `chat.db`; details in
  [phase 20 step 5](phase-20-rust-agent-runtime.md#how). The tab label after the move was not checked.
- [ ] Verify the still-uncovered live cases: an accepted move to a Claude model on 9Router, and a
  rejected provider move in the installed UI. Do not induce rate limits or send real work to exercise
  a branch. Left open 2026-12-31: no record of either live case.

## Implementation verification record · 2026-12-04

The isolated implementation worktree lacked React/workspace dependencies. It did not install or
link dependencies. The parent checkout verified the test-only dropdown assertions fail **0/3**
for missing provider/Favorites controls, then the implementation passes **3/0**. Expanded dropdown
coverage passes **5/0** in the parent, including current-provider no-op, distinct entry keys,
favorites, search and keyboard model selection.

The conversation-title assertion failed (`undefined` instead of `Fix login`) before preserving it
through provider moves, then passed **5/0**. A generic display-identity precedence assertion failed
(`Saved tab name` instead of provider identity), then passed **10/0** while retaining all existing
pane title precedence tests. The shared provider-label resolver passes **2/0**, including quota
entries unavailable with the persisted upstream key. The latest combined isolated pure run is
**12/0** across title precedence and provider labels.

Provider buttons are filtered using the existing linked-agent resolver; the same filtered presets
feed bar hotkeys. Providers and their roles remain launchable in the bar's management submenu.
Stored presets/configurations are not deleted. Parent integration still needs the actual menu and
hotkey E2E; the pure shortcut test could not execute in the isolated worktree because workspace
imports were unavailable. Parent reported its integrated focused tests pass **13/0** before the
last fixture/provider-label followup.

Translations are **not complete** in this implementation worktree. The parent extracted exactly
`Manage Shortcuts`, `Provider` and `Show Shortcuts Bar`; the worktree safety hook refused the
multi-catalog write, including a split Python-only attempt. No catalog changes or i18n pass are
claimed. The parent owns final translation/extraction, formatting, typecheck, independent review,
E2E, build and install. No UI/runtime verification or second review was run by this worker.

### Single independent-review corrections

The parent's one independent review found three issues, addressed without a second review round:

1. Native legacy chats with no entry/config ID could inherit the first Claude-based gateway label.
   The regression failed with `9Router` instead of `Claude`; the fallback now uses the native
   preset label and the focused label file passes **3/0**.
2. The removed provider tabs still had an invisible Tab-cycling handler, so the dropdown could name
   Claude while rows belonged to 9Router. The parent confirmed the new assertion fails before the
   change. Provider cycling is removed; Tab uses control navigation or the existing settings-panel
   exit callback. React verification remains with the parent checkout.
3. Same-provider account selection published the target identity, move notice and consumed fallback
   origin before replacement startup succeeded. These writes now run through an accepted callback
   only after `start` returns true. The pure failed/retry assertion failed with target B instead of
   source A before the gate, then passed **1/0**. Queue restoration, closed-session retry state and
   replacement-session commit timing were left intact; parent integration verification is pending.

The parent has separately completed translations with the owner's explicit approval. No additional
catalog write or permission workaround was attempted by the worker.

### E2E unavailable-CLI followup

The parent's real dev E2E selected OpenCode and found its CLI unavailable only after the old chat
had closed and the target name was shown. The installed host's `sessions.installedAgents` returned
`claude`, `codex`, `agy`, while the dev host also returned `opencode`. Source investigation showed
that the installed-agent detector skipped only the current Organon wrapper directory; the shell's
real-binary resolver also skips `$HOME/.organon/bin` and `$HOME/.organon-*/bin`. A dev process that
inherits the installed app's wrapper PATH therefore advertised a forwarding wrapper as a real CLI.

A host regression with current, default and alternate managed wrapper directories failed in the
parent checkout (unexpected OpenCode/Pi). The detector now excludes the same managed directories
as the launch wrapper, while retaining a real binary later on PATH. Parent verification of the
host fix remains required because the isolated worktree lacks workspace dependencies.

The chat picker now advertises only the current agent while availability is unknown. A fresh
installed-agent check runs before any cross-provider close or account mutation; a missing CLI or
failed capability query aborts through the existing toast/error path without changing the session,
entry, notice or fallback origin. Same-agent account/upstream moves retain their existing CLI.
Six focused availability/preflight helper tests pass after their red assertions. The parent owns
live endpoint/dropdown replay, final typechecks, formatting and runtime checks. No new review or
heavy process was started by this worker.

## Parent integration verification · 2026-12-04

All initial tasks and the three independent-review corrections are integrated in the feature
branch. The parent also reproduced and fixed the unavailable-CLI E2E finding. Fresh checks:

- 21 focused desktop tests across seven changed files passed; 21 queue/fallback compatibility
  tests and ten shared pane title tests passed in their targeted runs.
- Three host installed-agent tests passed after the wrapper regression failed before its fix.
- Desktop, shared panes and host-service typechecks passed sequentially; Biome checked 28 changed
  source files clean after formatting and removing one unused import.
- The owner explicitly approved parent-session completion of the three new labels after the
  isolated worker's catalog write was blocked. All 17 translated locales are filled and strict
  `check:i18n` passed. No hook or permission setting was changed.

Real development-app E2E verified the provider combobox, absence of horizontal provider tabs,
Favorites availability, current-provider no-op, shortcuts strip retaining Organon CLI without
provider buttons, and reachable provider launcher submenu. After the capability fix the live dev
endpoint reports `claude`, `codex`, `agy`; the actual dropdown no longer offers OpenCode.

A launcher-menu test accidentally opened an owned Claude terminal. It was stopped through the
host API and removed; new scratch provider sessions, including re-adopted failed OpenCode chats,
were explicitly closed. Preferences, pane layout and presets were restored with identical before
and after SHA-256 `ac6b8ac658563809b1f4e820f93cbd8f25727fcb68379461e4426b833a00b210`.
Private screenshots and evidence are in `~/.organon/phase17-evidence/`, not published.

At the time, manual provider switching, the rename, and narrow right-side chat were still open.
The installed follow-up below covers them. Role menu availability was verified without launching
a role. An automatic fallback remains a fixture check, not a live provider-limit result.

Use this acceptance pass for provider identity, dropdown, and sidebar checks still relevant from
[phase 16](phase-16-one-provider-list.md). Runtime move and fallback policy are tracked in
[phase 20 step 5](phase-20-rust-agent-runtime.md#how); do not require the old global fallback policy.

## Provider agent versus Organon agent

The model picker's **Provider agent** row is the current session's `agent` option, sent by the
provider. It does not list or change Organon profiles. Open a profile chat from **Chat with an
agent** in the chat title menu; it reads [Settings › Agents](phase-19-openbot-agents-and-fallback.md#steps-one-pr-each-in-order).
Only the row label changes. Provider option IDs, entries, and selections are unchanged. The
legacy roles became agents with their instructions and rules in
[phase 20 step 6a](phase-20-rust-agent-runtime.md#how) ([#351](https://github.com/viko-nexus/organon/pull/351)).

- [x] Label and localized catalogs verified, 2026-12-13: the focused picker regression failed
  before the change and passed afterward. Six picker tests, desktop typecheck, Biome, and strict
  i18n passed.
- [x] [#306](https://github.com/viko-nexus/organon/pull/306) installed 2026-12-13 at 03:13 WITA
  from [merge `40a5aca4d`](https://github.com/viko-nexus/organon/commit/40a5aca4dc01657902cb4c92d9158b792bf09f52).
  The owner authorized the one-time idle-gate override. The installer verified the signature,
  both bundle hashes, the local desktop API, and the Rust chat list. The previous bundle was kept
  for rollback. The **Provider agent** row was verified in the installed follow-up below.

## Installed UI follow-up · 2026-12-13

- [x] [#306](https://github.com/viko-nexus/organon/pull/306): the real picker showed one Provider
  combobox, Favorites, model search, and **Provider agent**. Keyboard navigation showed separate
  native logins, 9Router Claude, and 9Router Codex. The shortcut strip retained Organon CLI and
  hid provider buttons; the management menu exposed the five Claude role actions.
- [x] An empty scratch chat switched from native Claude to native Codex, then to 9Router Codex.
  Each accepted move updated the visible identity and notice and left the replacement session live.
  The saved scratch conversation name remained in the pane record and title menu. No message was
  sent. The sidebar chat retained its Codex title and picker in a scratch split with a 28% share.
- [x] 39 focused tests passed across ten files, including distinct gateway Claude and Codex labels,
  legacy titles, failed-switch rejection, automatic fallback fixtures, and shortcut visibility.
  All scratch sessions were closed and the temporary workspace and test window were removed.
  The original window stayed open. No provider settings, credentials, or owner files were changed.

A live 9Router Claude move, a rejected move, and real usage-limit fallback were not exercised in
this pass. The installed quota UI reported 0% remaining for the 9Router Claude weekly window;
this is not a failed move or a verified fallback. Runtime fallback moved to the Rust host in
[phase 20 step 5](phase-20-rust-agent-runtime.md#how), which is done.

## Acceptance

The user sees one provider selector in chat, no duplicate provider launch row, and a tab/header
label matching the actual selected/fallback provider entry. Scripts, Organon CLI, role access,
conversation names, favorites and fallback remain available. Failures remain visible and do not
mislabel the running chat. No item is marked done without a test or runtime evidence.
