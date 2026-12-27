# Phase 26 · Follow-up bugs from phases 13, 24 and 25

**Status: approved 2026-12-27 by the owner. Not started.**

## Request

On 2026-12-27, while phase 20 waits for Antigravity's weekly quota (back after 2026-12-29 21:23
WITA), the owner chose to clear the open follow-ups first: "oke kerjakan semua follow-up bug,
verifikasi dl bugnya dan kerjakan + centang kl sdh selesai".

## Rules

- Each bug is first reproduced on main, with evidence. One that does not reproduce is closed with
  that evidence, not fixed.
- One PR per bug, with a test. One independent review round. A dev-app E2E where the bug is in
  the UI. One build and install at the end of the batch.
- Tests and E2E use fakes only. No custom-provider chat is started until 26-5a is done.

## Bugs

- [x] 26-1 · **A chat that a workspace create starts does not get its launch prompt again when it
  dies and starts fresh** (from phase 25). Its pane keeps no prompt
  ([appendLaunchesToPaneLayout.ts L80-L88](https://github.com/viko-nexus/organon/blob/a471482af2/app/apps/desktop/src/renderer/stores/workspace-creates/appendLaunchesToPaneLayout.ts#L80-L88)).
  2026-12-27, [#640](https://github.com/viko-nexus/organon/pull/640). Root cause: the create's chat pane gets no prompt
  ([appendLaunchesToPaneLayout.ts L111-L121](https://github.com/viko-nexus/organon/blob/d533fa053d/app/apps/desktop/src/renderer/stores/workspace-creates/appendLaunchesToPaneLayout.ts#L111-L121)),
  and a chat whose agent died before it had a session restarts with no resume and no prompt
  ([AcpChatPane.tsx L338](https://github.com/viko-nexus/organon/blob/d533fa053d/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/ChatPane/components/AcpChatPane/AcpChatPane.tsx#L338),
  [L949](https://github.com/viko-nexus/organon/blob/d533fa053d/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/ChatPane/components/AcpChatPane/AcpChatPane.tsx#L949)).
  The pane now keeps the prompt until the agent has a session; the transcript cannot tell, since
  the host writes the prompt there when it takes it.
- [ ] 26-2 · **Stop does not cut a failed chat's automatic recoveries** (from phase 13). The pane
  restarts a dead chat up to `MAX_RECOVERIES` (3) times
  ([AcpChatPane.tsx L1109-L1123](https://github.com/viko-nexus/organon/blob/9e347f3768/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/ChatPane/components/AcpChatPane/AcpChatPane.tsx#L1109-L1123)).
- [ ] 26-3 · **A workspace create stays on "Creating workspace" when the host dies mid-create**
  (from phase 13).
- [x] 26-4 · **An open incognito tab is lost when the window switches workspace and back** (F7,
  from [phase 24](phase-24-browser-cdp-tabs.md)). Its pane stays registered and its page live
  until a restart.
  2026-12-27, fixed in [#641](https://github.com/viko-nexus/organon/pull/641); dev-app E2E PASS 6/6. Root cause: a switch makes the pane
  store again from the saved layout ([useV2WorkspacePaneLayout.ts L63-L82](https://github.com/viko-nexus/organon/blob/87f14bd9d7/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/useV2WorkspacePaneLayout/useV2WorkspacePaneLayout.ts#L63-L82)), which
  leaves incognito panes out ([L165](https://github.com/viko-nexus/organon/blob/87f14bd9d7/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/useV2WorkspacePaneLayout/useV2WorkspacePaneLayout.ts#L165)), and the old store's page destroy runs only on
  that store's own changes ([L150-L163](https://github.com/viko-nexus/organon/blob/87f14bd9d7/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/useV2WorkspacePaneLayout/useV2WorkspacePaneLayout.ts#L150-L163)). The renderer now holds each layout's
  incognito panes and puts them back, also after an outside edit of the saved layout; a deleted
  workspace's held panes are destroyed.
- [x] 26-5a · **Tests reach the real Keychain through a custom provider.** The Keychain tool's path
  is fixed in the Rust host
  ([provider_keys.rs L20](https://github.com/viko-nexus/organon/blob/a471482af2/app-rs/crates/host/src/procedures/provider_keys.rs#L20)) and in Node
  ([agentEnv.ts L136](https://github.com/viko-nexus/organon/blob/a471482af2/app/packages/host-service/src/chat-v3/agentEnv.ts#L136)), so a test's fake
  is bypassed. Tests must be able to replace it.
  Done 2026-12-27 in [#638](https://github.com/viko-nexus/organon/pull/638).
  Root cause: `/usr/bin/security` was fixed with no override in Rust, Node and the claude wrapper's
  generator ([agent-wrappers-claude-codex-opencode.ts L309](https://github.com/viko-nexus/organon/blob/a471482af2/app/packages/agent-setup/src/agent-wrappers-claude-codex-opencode.ts#L309));
  `ORGANON_SECURITY_BIN` now names a fake in debug Rust builds and dev or test Node runs only.
- [x] 26-5b · **5 tests in `browser-bridge.test.ts` fail on main** (found in phase 24). CI runs no
  desktop tests, so nothing caught it.
  Done 2026-12-27 in [#639](https://github.com/viko-nexus/organon/pull/639).
  Root cause: a stale test fake, not a product bug: since e2d6418540 `evaluateJS` sends an async
  wrapper first ([browser-manager.ts L1034](https://github.com/viko-nexus/organon/blob/e2d6418540/app/apps/desktop/src/main/lib/browser/browser-manager.ts#L1034)),
  and the fake answered only the bare expression, so the eval never settled.
