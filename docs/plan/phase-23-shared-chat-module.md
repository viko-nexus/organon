# Phase 23 · One shared chat module

**Status: proposed 2026-12-25. Waits for the owner's answer on scope (below). Not started.**

## Request

On 2026-12-25 the owner sent four screenshots. They are not stored in the repo, because they show
an account. The screenshots were:

1. the chat pane's model picker;
2. the new-workspace screen with its provider list;
3. Settings → Providers;
4. the composer of the Claude Code extension in VS Code.

The owner asked for the AI chat to become one module that any page can use, so it looks the same
everywhere and is easy to maintain. The owner added that it could grow into something like the VS
Code extension's panel (screenshot 4).

## How it works today (main `b39463cd35`)

Links below are relative to
[app/apps/desktop/src/renderer](https://github.com/viko-nexus/organon/tree/b39463cd35/app/apps/desktop/src/renderer).

### What is already shared

The chat pane and the new-workspace screen already use one composer stack:
`AgentComposer` with `ModelPicker`, `ModelPanel`, `EffortSliderCard` and `ModePicker`
([routes/_authenticated/components/AgentComposer](https://github.com/viko-nexus/organon/tree/b39463cd35/app/apps/desktop/src/renderer/routes/_authenticated/components/AgentComposer)).
The pickers still show different things, because they read different sources.

### Why the pickers differ

There are three model sources:

- **The chat pane** shows the live ACP `configOptions` of the running agent: "Default
  (recommended)", the model names, Fast, Ultracode, and the provider agent.
- **The new-workspace screen** shows the static catalog
  [packages/shared/src/agent-models.ts](https://github.com/viko-nexus/organon/blob/b39463cd35/app/packages/shared/src/agent-models.ts)
  plus a made-up "Default model"
  ([NewWorkspaceScreen/utils/launchConfigOptions](https://github.com/viko-nexus/organon/tree/b39463cd35/app/apps/desktop/src/renderer/routes/_authenticated/components/DashboardNewWorkspaceModal/components/NewWorkspaceScreen/utils/launchConfigOptions)).
  The names differ from the live ones, and Fast and Ultracode are missing.
- **The AgentPanel's Brain picker** reads its own `brainChoices`.

There are also two provider lists:

- [useProviderEntries](https://github.com/viko-nexus/organon/tree/b39463cd35/app/apps/desktop/src/renderer/routes/_authenticated/hooks/useProviderEntries)
  has one entry per login, shown as "Claude · account".
- [useV2AgentChoices](https://github.com/viko-nexus/organon/tree/b39463cd35/app/apps/desktop/src/renderer/hooks/useV2AgentChoices)
  has one entry per agent config.

The draft chat has no picker at all: a new chat before its first message
([AcpChatPane/components/DraftChat](https://github.com/viko-nexus/organon/tree/b39463cd35/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/%24workspaceId/hooks/usePaneRegistry/components/ChatPane/components/AcpChatPane/components/DraftChat)).

### Duplicates

The counts come from a read-only survey on 2026-12-25. They are approximate.

- **A second composer stack.** `TerminalRichInput` builds on `@organon/ui/ai-elements/prompt-input`
  and `TiptapPromptEditor`, about 3,800 lines
  ([TerminalPane/components/TerminalRichInput](https://github.com/viko-nexus/organon/tree/b39463cd35/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/%24workspaceId/hooks/usePaneRegistry/components/TerminalPane/components/TerminalRichInput)).
- **Three raw-textarea composers:**
  - [AgentCommentComposer](https://github.com/viko-nexus/organon/tree/b39463cd35/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/%24workspaceId/hooks/usePaneRegistry/components/AgentCommentComposer)
  - [PullRequestCommentComposer](https://github.com/viko-nexus/organon/tree/b39463cd35/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/pull-requests/components/PullRequestCodeTab/components/PullRequestCommentComposer)
  - [DesignModePopover](https://github.com/viko-nexus/organon/tree/b39463cd35/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/%24workspaceId/hooks/usePaneRegistry/components/BrowserPane/components/DesignModePopover)
- **Separate pickers:** the AgentPanel Brain picker, BackupModels, the automation AgentPicker and
  AgentSelect.
- **Mini transcripts** that redo part of the chat transcript: EarlierChatMessages,
  SubagentTranscriptRow and SubagentView.

### Dead code

- [packages/chat-ui/src/components/MessageComposer](https://github.com/viko-nexus/organon/tree/b39463cd35/app/packages/chat-ui/src/components/MessageComposer)
  has no importer anywhere in `apps/` or `packages/`. It is 27 files and about 1,600 lines.
- About 22 files in `@organon/ui/ai-elements` have no importer, about 3,400 lines. This count is
  from the survey and is checked again in step 0.
- The chat transcript lives inside the route tree (`usePaneRegistry/components/ChatSession`), so
  other pages cannot import it cleanly.

## Proposal

Each step is one PR, behind a flag where it changes what the user sees, following the owner's
rule: build it off, E2E in the dev app, then switch it on.

- [ ] **0 · Delete dead code.** Remove `MessageComposer` and the `ai-elements` files with no
      importer, after a fresh importer check. Nothing visible changes.
- [ ] **1 · One model source.**
  - The host keeps the last live `configOptions` per agent and login.
  - The new-workspace and draft pickers show those, and fall back to the catalog only before the
    first live start.
  - The catalog names are aligned with the live labels.
- [ ] **2 · One provider list.** Per-login entries everywhere; `useV2AgentChoices` becomes a view
      of the same data.
- [ ] **3 · A chat package.**
  - `AgentComposer`, the pickers and the transcript move into one package with a small public API.
  - Proposed parts: `<ChatComposer>`, `<ModelPicker>`, `<ProviderPicker>`, `<Transcript>` and
    `useChatSession(id)`.
  - No visible change.
- [ ] **4 · A picker in the draft chat.**
- [ ] **5 · `TerminalRichInput` moves onto the shared composer.** Its Tiptap editor stays; its
      toolbar and attachments become the package's.
- [ ] **6 · The three textarea composers** use a compact `<ChatComposer>` (no picker, the same
      keys, mentions and attachments).
- [ ] **7 · The separate pickers** (Brain, BackupModels, automation AgentPicker, AgentSelect) use
      the shared picker.
- [ ] **8 · The mini transcripts** use `<Transcript>` in a compact mode.
- [ ] **9 · Owner's choice: a chat panel on every page.** This is like the VS Code extension
      (screenshot 4).
  - A chat panel opens from any page, with context chips (current file, PR, page), a status line,
    and a list of skills and plugins.
  - It needs a decision on which workspace and folder such a chat runs in when the page has none.

## Risks

- Step 5 touches the terminal input that many chats use. It needs its own dev-app E2E with the
  owner's layout.
- Step 1 reads data from running agents. It must not start an agent or spend quota just to fill a
  picker.
- This phase runs beside [phase 13](phase-13-rust-host-cleanup.md) step 7. Step 1's host part is
  written in `app-rs` (hard rule 7).

## Owner decision needed

Choose one:

- **(A)** Steps 0 to 8: one shared module, the same pickers and composer on every existing screen.
- **(B)** Steps 0 to 9: the same, plus a chat panel that opens from any page, like the VS Code
  extension.
