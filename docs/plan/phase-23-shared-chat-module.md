# Phase 23 · One shared chat module

**Status: approved 2026-12-25 by the owner (D-120, scope below). Done 2026-12-26: every step is on in install-603 (merge `bd7a9200e1`). Open follow-ups, still open on 2026-12-31: the desktop `Composer` move into `chat-ui`, Storybook, Ultracode, the "Unsupported model" message listing live models, and the failing `brandRenameNotice` test. None is scheduled.**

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

- [x] **0 · Delete dead code.** Done 2026-12-25, installed in install-526. Remove `MessageComposer` and the `ai-elements` files with no
      importer, after a fresh importer check. Nothing visible changes.
      [#532](https://github.com/viko-nexus/organon/pull/532) removes 56 files, 5,682 lines:
      `MessageComposer` (29 files, 1,703 lines) and 27 of the 38 `ai-elements` files (3,979
      lines). The 11 kept (`message`, `prompt-input`, `queue`, `shimmer`, `shimmer-label`,
      `show-code`, `code-block`, `clickable-file-path`, two tests and a story) have live
      importers. It also drops the dependencies only those files used: `@lexical/selection`
      from `@organon/chat-ui`, and `@radix-ui/react-use-controllable-state`, `tokenlens` and
      `use-stick-to-bottom` from `@organon/ui`.
      Follow-up: the catalog messages of the deleted code were pruned 2026-12-25
      ([#565](https://github.com/viko-nexus/organon/pull/565)), in install-554.
- [x] **1 · One model source.** Done 2026-12-26, on in install-603.
  - The host keeps the last live `configOptions` per agent and login.
  - The new-workspace and draft pickers show those, and fall back to the catalog only before the
    first live start.
  - The catalog names are aligned with the live labels.
  - Survey (2026-12-25, main `21bd08fbd7`): every chat already keeps the agent's options in its
    session state in `chat.db`, shaped by `shape_options` (`native_chat.rs`), at start and on each
    `config_option_update`. So no new store is needed: the host reads the newest chat on the same
    agent configuration. `chat_selections` keeps only the picks, not the lists.
  - [x] **1a · Read.** Done 2026-12-25 ([#534](https://github.com/viko-nexus/organon/pull/534)), in install-554. `providers.liveOptions({ agentConfigId, account? })` on the Rust host
        returns the `configOptions` of the newest chat on that configuration (and that pinned
        login, when given), or `null`. It reads `chat.db` and starts no agent. host-service
        declares it for the typed client and answers `null`. Nothing visible changes.
  - [x] **1b · Pickers.** Done 2026-12-25 ([#536](https://github.com/viko-nexus/organon/pull/536)), in install-554. Behind the renderer setting `liveModelOptions` (store
        `live-model-options`, off), the new-workspace picker of a chat launch shows the live model
        and effort names, and keeps to the catalog on `null` or an error. Only choices a launch
        accepts are shown: catalog ids, plus the agent's own default, which launches as no pick.
        So no launch, terminal or chat, gets a live-only value. The efforts show only while the
        model they were reported for is picked, and only then does a chat launch send the effort.
        The draft chat's picker is step 4f.
  - [x] **1c · Catalog names.** Done 2026-12-25 ([#537](https://github.com/viko-nexus/organon/pull/537)), in install-554. Align the catalog labels in `agent-models.ts` with the live ones.
  - [x] **1d · Fast and live-only models.** Done 2026-12-26 (install-603). Split on 2026-12-25:
    - [x] **1d-1 · Rust finds Fast by its id.** Done 2026-12-25 ([#544](https://github.com/viko-nexus/organon/pull/544)), in install-554. Rust looked for Fast by category `fast`; the
          translators name it by id (`fast`, Codex `fast-mode`), so a `fast` start pick was never
          applied on Rust chats. Rust now finds it as Node does
          ([#544](https://github.com/viko-nexus/organon/pull/544)).
    - [x] **1d-2 · Rust re-checks live picks.** Done 2026-12-25 ([#548](https://github.com/viko-nexus/organon/pull/548)), in install-554. Behind `ORGANON_NEXT_LIVE_LAUNCH_OPTIONS` (off),
          the Rust create's catalog check lets a chat launch take a model, effort or `fast` value
          only if it is in `providers.liveOptions` for that configuration and login. The renderer
          is never trusted alone. A terminal launch still takes catalog ids only.
    - [x] **1d-3 · Chat first launches in Rust.** Done by phase 13 step 7-13b
          ([#546](https://github.com/viko-nexus/organon/pull/546), on since switch 3) and its fix
          F1 ([#571](https://github.com/viko-nexus/organon/pull/571)). Node's launch check stays
          catalog-only (hard rule 7): chat first launches for agents Rust runs go to Rust's own
          direct create (the 7-3 code), after the create's
          [`check_launches`](https://github.com/viko-nexus/organon/blob/5e313d567b/app-rs/crates/host/src/procedures/workspace_create/saga.rs#L906).
          The Node fallback stays catalog-only.
    - [x] **1d-4 · Pickers.** Done 2026-12-26 (1d-4a [#589](https://github.com/viko-nexus/organon/pull/589), 1d-4b [#590](https://github.com/viko-nexus/organon/pull/590), 1d-4c [#603](https://github.com/viko-nexus/organon/pull/603)), on in install-603. Behind `liveModelOptions`, the new-workspace picker of a chat launch
          offers Fast and live-only models such as `opus[1m]`. Split on 2026-12-25. Survey (main
          `5e313d567b`): even with the live launch flag on, Rust's chat create checked the model
          against the catalog again and handed a live-only one to Node
          ([sessions.rs L263](https://github.com/viko-nexus/organon/blob/5e313d567b/app-rs/crates/host/src/procedures/sessions.rs#L263)),
          and it did not take `fast` ([L209](https://github.com/viko-nexus/organon/blob/5e313d567b/app-rs/crates/host/src/procedures/sessions.rs#L209)).
          Node's launch schema has no `fast`, so zod drops it.
      - [x] **1d-4a · Rust takes the live picks, or refuses them up front.** Done 2026-12-25
            ([#589](https://github.com/viko-nexus/organon/pull/589)), off. Behind
            `ORGANON_NEXT_LIVE_LAUNCH_OPTIONS` (off), the first chat launch's create takes the live
            model, effort and Fast mode that `check_launches` let through. A launch that would go
            to Node (attachments, a start mode, an agent Rust's chat create does not serve, a
            session workspace, an empty agent table, the 7-13b switches off) is refused before
            anything is made, in words that say what to change, and so is a create that goes to
            Node before it makes anything (a hand-back, such as a project this host lacks). When
            the whole create goes to Node mid-way, the enqueued create sends Node the body without
            those picks and logs a warning.
            - Known limit: after that mid-way hand-back, the chat starts on the agent's default
              model, effort and Fast mode, and only the host's log says so.
            - Known limit: with no pinned login, `read_live_options` takes the newest unpinned
              chat's options, whatever login it ran on. After a change of the default login, a
              model the new login lacks can pass the check; it then fails, visibly, when the chat
              starts.
            - Known difference with the flag off: `check_launches` now runs before the hand-backs
              for a missing bridge, app home or organization. The installed app always has all
              three.
      - [x] **1d-4b · Picker.** Done 2026-12-25
            ([#590](https://github.com/viko-nexus/organon/pull/590)), off. Behind
            `liveModelOptions`, the picker offers the live-only models, efforts and Fast mode only
            where the launch surely starts in Rust: a chat launch of Claude, Codex or OpenCode,
            with no attachments and no start mode. An attachment or a mode added later sends those
            picks as no pick, as in 1b. Every renderer chat launch carries `surface: "chat"`
            (`useSubmitWorkspace` adds it whenever the launch opens as a chat).
      - [x] **1d-4c · Switch.** Done 2026-12-26 ([#603](https://github.com/viko-nexus/organon/pull/603)). `liveModelOptions` and `ORGANON_NEXT_LIVE_LAUNCH_OPTIONS` go on
            together, after a dev-app E2E.
            Dev-app E2E on 7c0a16dc72 with fake agents, together with the #601 and #602 fixes:
            12 of 13 PASS. C-2 failed (a blank tool result still opened an empty box) and was
            fixed after it. Skipped: the login tabs (not faked), the plugin catalog (it comes from
            the cloud) and the pull request's comment box (no reachable PR). B was not
            reproduced (one chip from the same CDP drop), so it is closed as a CDP artefact unless
            the owner sees it with a real drag. Evidence is local only
            (`~/.organon/e2e-ui-followup-evidence/phase-23-switch-b-2026-12-26/`).
            - Open: a refused live pick's "Unsupported model" message lists only the catalog ids,
              not the models the agent reported live. Still open on 2026-12-31: the Rust message
              lists the catalog only
              ([launch.rs L247](https://github.com/viko-nexus/organon/blob/744c045feb/app-rs/crates/host/src/terminal_agents/launch.rs#L247)).
              Node's launch vectors are gone, so only the Rust side needs the change.
            `liveModelOptions` must never go on before `ORGANON_NEXT_LIVE_LAUNCH_OPTIONS`: with
            the setting on and the flag off, a Fast pick is dropped without a word, as Rust lets
            `fast` through unread.
            The renderer default turns `live-model-options` on; a value saved off stays off. The
            Rust flag takes the form the other front-door switches take: the desktop sets
            `ORGANON_NEXT_LIVE_LAUNCH_OPTIONS=1` with them in `nextTerminalsEnv`, so the front
            door's off file and `next-terminals-off` turn it off with the rest. A test pins the
            two defaults together.
            - Known limit, accepted 2026-12-26: in the off-file rollback mode the Rust flag goes
              off but the renderer setting stays on. Creates then go to Node: a live-only model
              fails Node's catalog check visibly, and a Fast pick is dropped without a word.
            - Closed 2026-12-31: `ORGANON_NEXT_LIVE_LAUNCH_OPTIONS` is no longer a flag since
              phase 20 step 7-r8b ([#679](https://github.com/viko-nexus/organon/pull/679)), and
              `nextTerminalsEnv` and the off files are gone since phase 13 R5
              ([#686](https://github.com/viko-nexus/organon/pull/686)). The limit above no longer
              applies.
    - [ ] **Later · Ultracode.** The host's start does not read it yet, so no launch can pass it.
          Open follow-up, not scheduled: on 2026-12-31 no code in `app-rs` or `app` names
          Ultracode (search of main `744c045feb`).
- [x] **2 · One provider list.** Done 2026-12-25 (2a to 2c). Per-login entries everywhere; `useV2AgentChoices` becomes a view
      of the same data.
  - Survey (2026-12-25, main `9ba70cf290`): `useProviderEntries` lists one line per login (chat
    pane tabs, new chat, quota rings, backup models); `useV2AgentChoices` lists one per agent
    configuration (new workspace, new session, automations). A chat recorded its login only when
    pinned, so live options could not be told apart by login.
  - [x] **2a · Record the login.** Done 2026-12-25 ([#551](https://github.com/viko-nexus/organon/pull/551)), in install-554. Every chat start keeps the login it ran on in `login`, apart from
        the `account` pin, which keeps its meaning. Behind `ORGANON_NEXT_LIVE_LAUNCH_OPTIONS`,
        `providers.liveOptions` with `account` reads the chats that ran on that login; a chat from
        before the field counts only by its pin, and one with neither only without `account`.
  - [x] **2b · One source.** Done 2026-12-25 ([#555](https://github.com/viko-nexus/organon/pull/555)), in install-554. One function builds the agent choices from the configurations and
        the provider list; `useV2AgentChoices` is its one-line-per-configuration view.
  - [x] **2c · Logins in the new-workspace picker.** Done 2026-12-25 ([#556](https://github.com/viko-nexus/organon/pull/556)), in install-554. Behind `liveModelOptions`, the picker shows
        a tab per login, and the live options are read for that login. Until 7-13b, a picked login
        is made the default first, as `useNewChatEntry` does; after 7-13b it becomes a field on the
        Rust launch.
- [x] **3 · A chat package.** Done 2026-12-26 (install-603). Storybook and the `Composer` move stay open as follow-ups below.
  - `AgentComposer`, the pickers and the transcript move into one package with a small public API.
  - Proposed parts: `<ChatComposer>`, `<ModelPicker>`, `<ProviderPicker>`, `<Transcript>` and
    `useChatSession(id)`.
  - No visible change.
  - Survey (2026-12-25, main `14aa93fb97`):
    - Size: `ChatSession` (transcript, session view, composer wiring) is 32,879 lines in 600 files;
      `AgentComposer` is 2,848 lines in 55 files, the pickers 1,200 of them. 15 files outside
      each import it.
    - `ChatSession` imports 30 modules of the route tree (`AgentComposer`, workspace and pane
      providers, `CollectionsProvider`, `HostWorkspacesProvider`, dashboard hooks such as
      `useCreateAutomation` and `usePluginMutations`), 12 more of `usePaneRegistry` and the
      workspace route by relative path (attachment sending, subagent and composer stores,
      account usage), and about 40 app modules (`renderer/lib` tRPC and host-service clients,
      `renderer/stores`, `env.renderer`, hotkeys, file and plugin icons).
    - A workspace package cannot import `renderer/*`: that alias is the desktop's own tsconfig
      path. So everything above has to come in from the app.
  - Location: extend `packages/chat-ui`. It is already the chat UI package (`PromptInput`,
    `ChatMarkdown`, `MessageScroller`), the desktop depends on it, and Lingui reads it. No new
    package. The persisted-key registry check now also reads `chat-ui`, so a localStorage writer
    that moves there stays registered.
  - Injection: a value used by one part comes as a prop (the theme for the pickers). The app's
    services (host-service and tRPC calls, the composer, subagent and snapshot stores, opening a
    file, link or workspace, file and plugin icons, hotkeys) come through one `ChatHost` context
    that the desktop provides, so the package has no route dependency.
  - [x] **3a · Pickers.** Done 2026-12-25 ([#557](https://github.com/viko-nexus/organon/pull/557)), in install-554. `ModelPicker` (with `ModelPanel`, `EffortSliderCard`, favorites),
        `ModePicker` and their helpers (`configOptionLabels`, `toggleOption`, `modeCopy`,
        `isUnrestrictedMode`, `useOptimisticSelections`, the picker classes) move to `chat-ui`.
        The theme comes as an `isDark` prop.
  - [x] **3b · Composer.** Done 2026-12-25 ([#561](https://github.com/viko-nexus/organon/pull/561)), in install-554. `AgentComposer` becomes `<ChatComposer>` in `chat-ui`; its draft store,
        tRPC clients and plugin mentions come through `ChatHost`. A chat component rendered
        outside `ChatHostProvider` throws by design, so a new screen that uses one mounts it
        inside the desktop's provider (the authenticated layout has it).
  - [x] **3c · Transcript rows.** Done 2026-12-25 (3c-1 to 3c-4). The rows (`MarkdownView`, code blocks, links and hover cards,
        tool call, reasoning and approval rows) move folder by folder, a few thousand lines per PR,
        with file icons, plugin icons and open actions from `ChatHost`.
    - Split on 2026-12-25 (main `32de546fe1`), bottom-up, so the desktop keeps working after each
        part. The rows land in `chat-ui/src/components/Transcript` with their folder layout and are
        imported as `@organon/chat-ui/Transcript/...`:
    - [x] **3c-1 · Utils and leaf rows.** Done 2026-12-25 ([#566](https://github.com/viko-nexus/organon/pull/566)), in install-554. `Transcript/utils` (19 utils), `thoughtSummary`, and
          `PlanRow`, `MessageTime`, `TruncateStart`, `UnknownItemRow`, `TranscriptFindBar`. No app
          dependency, so `ChatHost` does not change.
    - [x] **3c-2 · Markdown and links.** Split on 2026-12-25:
      - [x] **3c-2a · Links.** Done 2026-12-25 ([#568](https://github.com/viko-nexus/organon/pull/568)), in install-574. `ChatLink`, `LinkHoverCard`, the website, GitHub and chat hover
            cards, `LinkMenu`, `FileLinkMenu`, `CopyButton`, `ChatLinkProvider`,
            `ChatPaneActionsProvider` and the link utils. `ChatHost` gains `FileIcon`,
            `useIsDarkTheme`, `pluginIconUrl`, `webUrl`, `useOpenInApp`, `githubToneText` and
            `previews` (website, GitHub work item, Slack and chat previews); `useCopyToClipboard`
            moves to `chat-ui/hooks`.
      - [x] **3c-2b · Markdown.** Done 2026-12-25 ([#569](https://github.com/viko-nexus/organon/pull/569)), in install-574. `ChatCodeBlock` (with the code theme from `ChatHost`),
            `ChatInlineCode`, `MarkdownView` and `CHAT_MARKDOWN_COMPONENTS`.
    - [x] **3c-3 · Message rows.** Split on 2026-12-25 (main `2ce10dea6c`); QA1 smoke on the dev app passed on main `f904dfb87c`:
      - [x] **3c-3a · Attachments and gallery.** Done 2026-12-25 ([#572](https://github.com/viko-nexus/organon/pull/572)), in install-574. `AttachmentImage`, `AttachmentRail` and
            `ChatImageGalleryProvider`. `ChatHost` gains `images` (`useSource` for the bytes,
            `GalleryOverlay`); the image source hook and the gallery overlay stay in the desktop
            behind it, with their tRPC tests.
      - [x] **3c-3b · Agent rows.** Done 2026-12-25 ([#573](https://github.com/viko-nexus/organon/pull/573)), in install-574. `AgentMessageRow`, `ReasoningRow`, `ReplyFooter` (with
            `ChatForkTarget`) and `NoticeRow`. `ChatHost` gains `useSkillSave(workspaceId)` for
            the skill notice's Save button.
      - [x] **3c-3c · User rows and chips.** Done 2026-12-25 ([#574](https://github.com/viko-nexus/organon/pull/574)), in install-574. `UserMessageRow`, the chip utils (`linkChip`,
            `fileMentionChip`, `commandChip`, `mcpServerChips`), `messageElements`,
            `attachmentSource` and the `linkedContextData` parser. The chip utils take a required
            `icons` argument (`fileIconUrl`, `pluginIconUrl`). `ChatHost` gains `fileIconUrl`,
            `linkedContextChip` (the state icons stay in the desktop), `images.resolveCloudUrl`
            (the desktop's batched resolver) and `images.useAttachmentRead`.
            `fileMentionMatches` and the icon parts of the linked context chips stay in the
            desktop; `LinkedIssue` and `LinkedPR` move with the parser.
    - [x] **3c-4 · Tool-call rows.** Done 2026-12-25. Split on 2026-12-25 (main `e1fa610cec`). `<Transcript>`
          itself moves in 3d.
      - [x] **3c-4a · Tool rows.** Done 2026-12-25 ([#576](https://github.com/viko-nexus/organon/pull/576)), in install-583. The three Transcript providers, `ToolContentList`,
            `ToolCallRow`, `ApprovalRow`, `SubagentEventLine`, `NestedToolCallRow` and
            `ChildItemsList`, with `DiffStatText` and the `PluginMentionOption` type. `ChatHost`
            gains `PluginIcon`; `FileIcon` takes `isDirectory`.
      - [x] **3c-4b · Turn sections.** Done 2026-12-25 ([#577](https://github.com/viko-nexus/organon/pull/577)), in install-583. `TurnGroupSection` with its cards, `TranscriptRowItem`,
            `TurnFailureActionsProvider`, `filePlace`, `useTurnChanges` and
            `DiscardConfirmDialog`; `absolute-paths` moves to `@organon/shared`. `ChatHost` gains
            `PathActionsMenuItems`, `useGitChanged` and `useOpenProviderSettings` (the failure
            card's Providers button).
      - [x] **3c-4c · Transcript hooks.** Done 2026-12-25 ([#578](https://github.com/viko-nexus/organon/pull/578)), in install-583. The eight Transcript hooks, `useTranscriptFind`
            included, and `carriedReaderPosition`; `useDebouncedValue` moves to
            `@organon/ui/hooks`. `ChatHost` gains `useFindHotkey`.
      - [ ] **Storybook for chat-ui stories.** The desktop Storybook scans only
            `apps/desktop/src/renderer`, so the stories that moved into chat-ui (`PromptInput`,
            `TurnFailureCard`) are not shown. Adding chat-ui's folder needs more than the glob:
            those components read `ChatHost`, so `preview.tsx` also needs a host decorator.
            Open, not scheduled, and not part of 3c-4. Still open on 2026-12-31: Storybook scans
            only `src/renderer` ([main.ts L17](https://github.com/viko-nexus/organon/blob/744c045feb/app/apps/desktop/.storybook/main.ts#L17)).
- [x] **3d · Session.** Done 2026-12-25, in install-583; dev-app E2E 6/6 PASS on main `9ca6a003eb` (chat pane, find, draft restore, queue, console; evidence on the laptop in `~/.organon/e2e-ui-followup-evidence/phase-23-3d-2026-12-25/`, not in the repo). `<Transcript>`, the session view and `useChatSession(id)` move; the
        session data stays in the app behind `ChatHost`. `useChatSession` is already in
        `@organon/chat/react`, and `SessionView` already takes the session client as a prop, so
        `useSessionClient` stays in the app.
  - `<ProviderPicker>`: amended on 2026-12-25. The `AgentChoice`, `AccountChoice` and
    `AgentSwitcher` types already live in `@organon/chat-ui/ModelPicker`; 3d-4 only drops the
    desktop `Composer` re-export. The provider tabs and the account list already moved with
    `ModelPicker` in 3a; what `AcpChatPane` still builds from `agentChoices` (accounts, the
    switch and the fallback) is app logic and stays in the desktop.
  - Split on 2026-12-25 (main `3f363a5449`), bottom-up, each part a pure move with no flag:
    - [x] **3d-1a · Transcript.** Done 2026-12-25 ([#579](https://github.com/viko-nexus/organon/pull/579)), in install-583. `<Transcript>`, the chat column and gutter classes (now
          `@organon/chat-ui/utils/chatColumnClasses`) and `omittedDescendantIds`. No new
          `ChatHost` entry.
    - [x] **3d-1b · Leaf views.** Done 2026-12-25 ([#580](https://github.com/viko-nexus/organon/pull/580)), in install-583. `WorkDrawer`, `SessionHeader`, `SubagentView` and
          `PendingPromptsView`; `useDrawerEntry` moves to `@organon/chat-ui/hooks` with them
          (the drawer's test uses it). No new `ChatHost` entry.
    - [x] **3d-2 · Pure session parts.** Done 2026-12-25 ([#581](https://github.com/viko-nexus/organon/pull/581)), in install-583. The pure `SessionView` utils and hooks (now
          `@organon/chat-ui/SessionView/...`) and the pure `ChatSession` utils, with
          `ComposerTarget` in `ChatComposer`. `@organon/ui` already has `useNow(intervalMs)` and
          the desktop `useNow` also takes `enabled` and `read`, so 3d-2 merges the two into one
          API that serves both, with the desktop defaults. `useStableList` moves to
          `@organon/chat-ui/hooks`, not `@organon/ui`: its test needs a DOM and `@organon/ui` has
          no DOM test setup. The one `useSubagentTarget` test that reads the desktop draft store
          stays in the desktop. No new `ChatHost` entry.
    - [x] **3d-3 · Notices and app-bound hooks.** Done 2026-12-25 ([#582](https://github.com/viko-nexus/organon/pull/582)), in install-583. `CacheGuardNotice`, `ComposerChips`,
          `UsageLimitNotice`, `useAgentSignIn`, `usePromptSuggestion`, `useSubagentNavigation`
          and `useRestoreUnsentPrompts`, with `collectAgentWork`, `AgentWorkRow` and
          `formatResetIn` (pure moves, each in its own commit). `ChatHost` gains `usage`
          (`useHostUsageQuota` and `useSetDefaultUsageAccount`), `useOpenAgentSignIn`,
          `usePromptSuggestionQuery`, `subagents` (the crumb store; `SubagentCrumb` now lives in
          `ChatHost`) and `drafts.prependToDraft` (the draft store writes localStorage, so it
          stays in the app). The account menu's Providers item uses the existing
          `useOpenProviderSettings`, which opens the same page the same way, so no separate
          usage settings entry is needed. The tests that need the desktop's query client, draft
          store or breadcrumb run next to `DesktopChatHostProvider`.
    - [x] **3d-4 · Session view.** Done 2026-12-25 ([#583](https://github.com/viko-nexus/organon/pull/583)), in install-583. `SessionView` itself, with the composer's props and handle
          types; the desktop `Composer` re-export of the agent switch types is dropped.
          `ChatHost` gains `SessionComposer` (the desktop
          `Composer`, following the `FileIcon` and `GalleryOverlay` pattern, per D-120's one
          composer everywhere), `useWorkspaceHostUrl`, `usePluginMentionOptions`, the prompt
          suggestions preference, `useTurnSnapshotsEnabled`, the feature events and the worktree
          path. As built: `ComposerProps` and `ComposerHandle` move to `ChatComposer` and
          `ChatEditRequest` to `SessionView`; the `OpenFile` type is the one
          `ChatPaneActionsProvider` already has, and the session account reuses the
          `SessionAccount` type of 3d-3. `drafts.prependToDraft` takes the `persisted` flag the
          view passes. The desktop `Composer` index keeps only `Composer`.
    - [ ] **Follow-up: the desktop `Composer` moves into `chat-ui`.** After 3d; until then it
          reaches `SessionView` through `ChatHost.SessionComposer`. Not scheduled. Still open on
          2026-12-31: the desktop host still passes it
          ([DesktopChatHostProvider.tsx L107](https://github.com/viko-nexus/organon/blob/744c045feb/app/apps/desktop/src/renderer/routes/_authenticated/providers/DesktopChatHostProvider/DesktopChatHostProvider.tsx#L107)).
- [x] **4 · The VS Code look.** Done 2026-12-26: on for every chat since [#594](https://github.com/viko-nexus/organon/pull/594) (D-122), installed in install-603. The shared composer takes the look of the VS Code extension's
      chat (screenshot 4), behind a new off flag, so every screen that uses it changes at once:
  - context chips above the input (attached files, the current file or selection);
  - one compact row of controls under the input: attach, mention, `/` commands with skills and
    plugins, mode, model and effort;
  - a quiet status line (model, mode, context use) instead of separate badges.
  - Exact spacing and colours follow the app's own theme; nothing is copied from the extension's
    code or assets.
  - Survey (2026-12-25, main `89df061c20`), under the chat pane's `usePaneRegistry/components`:
    the header is `SessionHeader` (86 lines, rendered by `SessionView`) and `ChatPaneTitle` (768);
    the message rows are `UserMessageRow` (591), `AgentMessageRow` (55), `ReasoningRow` (65),
    `MessageTime` (28) and `ReplyFooter` (127); the tool-call rows are `TurnGroupSection`
    (2,161), `ToolCallRow` (603), `ApprovalRow` (749), `ToolContentList` (343),
    `NestedToolCallRow`, `PlanRow`, `SubagentEventLine` and `NoticeRow`; the composer chrome is
    `Composer` (2,066, with `ContextWindowRing`, `McpServerPicker` and the pickers around
    `ChatComposer`) and `ComposerChips` in `SessionView`.
  - The look is split into four parts, each behind its own switch in one renderer setting
    `chat-look` (`{ header, messages, tools, composer }`, all off, in the persisted-key registry;
    QA turns a part on through localStorage, as with `liveModelOptions`). `ChatLookSync` puts
    `data-chat-look-<part>` on `<html>`, and Tailwind variants (`chat-header:` and so on) carry
    most of the change as classes. With a part off nothing changes; where a component branches on
    a switch, its tests cover both states.
  - [x] **4a · Switch and header.** Done 2026-12-25 ([#564](https://github.com/viko-nexus/organon/pull/564)), in install-554. The `chat-look` store, `ChatLookSync`, the variants, and the
        header as one quiet line: the chat title, then its actions. Based on main; touches no
        picker or composer file.
  - [x] **4b · Message rows.** Done 2026-12-25 ([#585](https://github.com/viko-nexus/organon/pull/585)). The user message as a bordered block, the agent's text plain at
        full width, the time and reply footer shown on hover, reasoning as a collapsed line. After
        3c, on the moved rows. As built: the agent's text, the hover-only time and reply footer
        and the collapsed reasoning line already had this look, so with `messages` on the user
        message becomes a bordered block across the column, left aligned with its attachments,
        sender, actions and send error, and the reasoning line gets a chevron. Every change is a
        `chat-messages:` class, so no component branches on the switch.
  - [x] **4c · Tool-call rows.** One line per call (status, tool, target, running time) that opens
        to its content; a file change opens to its preview; a turn's calls get a compact group
        header; approvals and plans use the same line. After 3c. Split on 2026-12-25:
    - [x] **4c-1 · Classes.** Done 2026-12-25 ([#586](https://github.com/viko-nexus/organon/pull/586)). The one-line call, its running time
          and the file change that opens to its diff were already there. With `tools` on, a
          finished call starts with a status dot in the theme's success or destructive colour,
          its content opens in a bordered box instead of the left rule, the group header is
          tighter, and the plan card takes the same corner. Every change is a `chat-tools:`
          class, so no component branches on the switch.
    - [x] **4c-2 · Approval on one line.** Done 2026-12-25 ([#587](https://github.com/viko-nexus/organon/pull/587)). The approval row reads
          `ChatHost.useChatLook(part)` (desktop: the `chat-look` store; the test host returns
          false), with tests in both states. With `tools` on, a pending approval puts its
          buttons on the question's line and keeps the full command or action text under it; an
          answered or expired one is a plain line with its decision as a quiet word. `PlanRow`
          needed no branch.
  - [x] **4d · Composer chrome.** Done 2026-12-25 ([#588](https://github.com/viko-nexus/organon/pull/588)). Context chips above the input, one compact control row under
        it, and the context ring, model and mode as a quiet status line. After 3d. As built:
        the change is in chat-ui's `ComposerBody`, so the chat pane, the draft chat and the
        new-workspace form get it at once. With `composer` on, the attachment strip and editor
        are tighter, the frame corner is smaller, and the row under the input reads `@`, attach,
        `/` (only when the chat has commands), mode, context ring, model and effort, with the
        pickers as quiet pills without chevrons. Every change is a `chat-composer:` class; the
        attach and `/` buttons are hidden until the part is on. `@` mentions stay inline chips
        in the editor.
  - [x] **4e · Switch.** After QA and the owner check each part in the dev app, the parts default
        to on. Done 2026-12-25: dev-app E2E 5/5 PASS on main `56c736e649` (all parts off, all on,
        a 376 px pane, light and dark; evidence on the laptop in
        `~/.organon/e2e-ui-followup-evidence/phase-23-look-2026-12-25/`, not in the repo); the owner
        chose "all on" after the screenshots (D-122). A part someone saved off stays off.
- [x] **4f · A picker in the draft chat.** Closed 2026-12-25, covered. (Was 4b; renumbered on
      2026-12-25 when step 4 was split.) The draft chat shows only while its agent starts: the pane
      starts it as soon as it opens
      ([AcpChatPane.tsx L376-L379](https://github.com/viko-nexus/organon/blob/5e313d567b/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/%24workspaceId/hooks/usePaneRegistry/components/ChatPane/components/AcpChatPane/AcpChatPane.tsx#L376-L379)),
      and once it runs, the chat's composer shows the shared `ModelPicker`. Holding the start
      until the first message would change when the agent starts, which nobody asked for.
- [x] **5 · `TerminalRichInput` moves onto the shared composer.** Done 2026-12-26 (5a, 5b, 5c), on in install-603. Its toolbar and attachments
      became the package's; the old Tiptap input and the ai-elements prompt-input were removed in 5c.
  - [x] **5a · Terminal composer behind `terminal`.** Done 2026-12-25 ([#599](https://github.com/viko-nexus/organon/pull/599)).
        `TerminalChatInput` on `<ChatComposer>`:
        Enter sends, Shift+Enter is a new line, Esc closes, no mic, one draft per terminal. Files
        are uploaded into the worktree before the text is sent; a failed upload or send keeps the
        draft. A long paste stays text (`pasteAsAttachment={false}`), since a path in its place is
        wrong for a terminal. File mentions serialize as `@path`, or `@"path"` for a path with a
        space or a plugin's name. `PromptInputHandle.clear()` is new: `restoreDraft` appends, so it
        cannot empty the box after a send that returned `false`. The send keeps
        `sanitizePromptForPty`. Limits differ from the old input: they are the upload path's
        ([sendAttachmentsToWorkspace.ts L170-L179](https://github.com/viko-nexus/organon/blob/92a82a6401/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/%24workspaceId/hooks/usePaneRegistry/utils/sendAttachmentsToWorkspace/sendAttachmentsToWorkspace.ts#L170-L179)),
        checked at send time. At most 10 files everywhere. Over relay, 25 MB per file. On the same
        machine, a file with a disk path is copied with no cap, and a file without one, such as
        pasted image bytes, is capped at 200 MB (`MAX_ATTACHMENT_BYTES`). Over a limit shows the
        `AttachmentLimitError` toast and keeps the draft.
  - [x] **5b + module switch A.** Done 2026-12-26 ([#600](https://github.com/viko-nexus/organon/pull/600)).
        `pickers`, `comments`, `transcripts` and `terminal` on by
        default; a part saved off stays off, as in 4e. Text typed while a terminal send runs is
        kept: the box clears only when the draft is unchanged since the send started. Dev-app E2E
        on cbd7b0f38f with the owner's layout and fakes only: 8/8 PASS; the pull request's Code
        tab was skipped because GitHub was unreachable. The evidence is local only
        (`~/.organon/e2e-ui-followup-evidence/phase-23-switch-a-2026-12-25/`).
        `liveModelOptions` and the Rust flag are switch B (1d-4c), later. Open follow-ups:
    - [x] **B** · Closed 2026-12-26 as a CDP artefact: not reproduced in the switch B E2E. One file dropped on the Diff comment box gives two chips and two uploads.
          Not reproduced: one drop counts once in the composer alone, in a React portal and in a
          portal into a shadow-DOM slot like the diff's. QA1's drop was one CDP
          `Input.dispatchDragEvent` sequence (dragEnter, dragOver, drop with one file path) on the
          inline editor; the same script on the terminal composer gave one chip. Ruled out: the
          "Drop to attach" overlay has no drop handler and lets the pointer through; Lexical's
          `DROP_COMMAND` and React's `onDrop` mark and check the same native event; React
          dispatches a portal's event once. Unproven; it waits for a real drag from Finder.
    - [x] **A** · Fixed 2026-12-26 ([#601](https://github.com/viko-nexus/organon/pull/601)). A file dropped on the terminal composer is also pasted into the PTY, and focus
          moves to xterm. The old input does the same.
    - [x] **M1** · Fixed 2026-12-26 ([#601](https://github.com/viko-nexus/organon/pull/601)); the hint moved to the footer. The "⌘I to hide" hint overlaps the first line of a long draft.
    - [x] **M2** · Fixed 2026-12-26 ([#601](https://github.com/viko-nexus/organon/pull/601)); the form no longer clips it. The @ browse menu in the Diff comment box opens upward and is clipped by the
          annotation slot.
    - [x] **M3** · Fixed 2026-12-26 ([#601](https://github.com/viko-nexus/organon/pull/601)); the button hides. The @ button in the DesignMode popover does nothing when there is nothing to
          list.
    - [x] **C** · Fixed 2026-12-26 ([#602](https://github.com/viko-nexus/organon/pull/602)): Claude's `is_error` marks the row failed; Codex has no flag we could check. Output shows in a code block. A subagent tool result with `is_error: true` shows a success dot, and its line
          breaks show as spaces.
  - [x] **5c · Remove the old terminal input.** Done 2026-12-26 ([#605](https://github.com/viko-nexus/organon/pull/605)), after the owner confirmed
        install-603. Deleted `TiptapPromptEditor`, the ai-elements prompt-input and the code only
        they used; the `terminal` part left the chat-module store, and a saved `terminal` value is
        dropped. The `@tiptap/*` packages stay: MarkdownEditor, the mail editor and the Markdown
        renderer still use them.
- [x] **6 · The three textarea composers** (done 2026-12-26, 6a-6c, on in install-603) use a compact `<ChatComposer>` (no picker, the same
      keys, mentions and attachments).
  - Behind `comments`. The keys stay: ⌘/Ctrl+Enter sends in the diff pane and the pull request,
    Enter in DesignMode. No mic. Attachments are written into the worktree before the send.
  - [x] **6a · One comment composer.** Done 2026-12-25 ([#592](https://github.com/viko-nexus/organon/pull/592)).
        `CommentComposer` for the diff pane and the pull request's
        Code tab, which were twins. No visible change: the same keys, markup and behaviour. A
        render dump before and after: the diff pane is byte-identical, the pull request differs only
        in class order.
  - [x] **6b · On `ChatComposer`.** Done 2026-12-25 ([#593](https://github.com/viko-nexus/organon/pull/593)), off.
        Inline, behind `comments`, with a `PromptInput` prop that keeps
        ⌘↩. On the E2E list: Lexical inside the `@pierre/diffs` annotation slot, and a long paste in
        the diff pane. The diff pane has file mentions and attachments, written into the worktree
        before the send; the pull request page has neither, since it has no workspace. In the diff
        pane a long paste now becomes an attachment (a path) instead of inline text, as in the chat
        and the terminal; the textarea kept it inline. Esc in the composer's browse menu closes only
        the menu.
  - [x] **6c · DesignModePopover.** Done 2026-12-25 ([#595](https://github.com/viko-nexus/organon/pull/595)), off.
        Behind `comments`: Enter sends and Shift+Enter is a new line, as before; Esc dismisses; no
        mic and no files. A browse menu with nothing to list no longer takes Escape.
- [x] **7 · The separate pickers** (done 2026-12-26, 7a, on in install-603) (Brain, BackupModels, automation AgentPicker, AgentSelect) use
      the shared picker.
  - Flags for steps 5 to 8: one store, `chat-module`, with one persisted key and four flags, all
    off: `pickers` (7), `comments` (6), `transcripts` (8), `terminal` (5).
    Since install-603 `pickers`, `comments` and `transcripts` are on by default, and `terminal` is
    gone with its old path
    ([store.ts L26-L39](https://github.com/viko-nexus/organon/blob/744c045feb/app/apps/desktop/src/renderer/stores/chat-module/store.ts#L26-L39)).
  - Survey (2026-12-25, main `56c736e649`): the shared picker is `ModelPicker`, with a provider
    list, then models, effort and Fast; an agent with no models shows one "Default" row
    ([ModelPanel L104-L106](https://github.com/viko-nexus/organon/blob/56c736e649/app/packages/chat-ui/src/components/ModelPicker/components/ModelPanel/ModelPanel.tsx#L104-L106)).
  - [x] **7a · Brain.** Done 2026-12-25 ([#591](https://github.com/viko-nexus/organon/pull/591)), off. Behind `pickers`, the Brain group's provider, model and effort dropdowns
        ([AgentPanel.tsx L208-L237](https://github.com/viko-nexus/organon/blob/56c736e649/app/apps/desktop/src/renderer/routes/_authenticated/components/AgentPanel/AgentPanel.tsx#L208-L237))
        become one `ModelPicker`, with the new-workspace picker's catalog names. Catalog only: the
        stored model feeds every launch of the agent, Node's too. The save rules stay: another
        provider starts model, effort and login over, another model starts the effort over, and
        a stored value the list lacks stays shown as not available.
  - [x] **The automation AgentPicker and AgentSelect.** Closed 2026-12-25, no gain. Both pick an
        agent only
        ([AgentPicker.tsx](https://github.com/viko-nexus/organon/blob/56c736e649/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/automations/components/AgentPicker/AgentPicker.tsx),
        [AgentSelect.tsx](https://github.com/viko-nexus/organon/blob/56c736e649/app/apps/desktop/src/renderer/components/AgentSelect/AgentSelect.tsx)):
        an automation has no model, and "Continue with another agent" starts a terminal agent. In
        `ModelPicker` they would be a provider list with one "Default" row, a step more for the
        same pick.
  - [x] **BackupModels.** Closed 2026-12-25, no fit. It edits an ordered list with move, remove
        and "Ask before switching"
        ([BackupModels.tsx](https://github.com/viko-nexus/organon/blob/56c736e649/app/apps/desktop/src/renderer/routes/_authenticated/components/AgentPanel/components/BackupModels/BackupModels.tsx));
        `ModelPicker` has no list mode.
- [x] **8 · The mini transcripts** use `<Transcript>` in a compact mode. Done 2026-12-25, off
      behind `transcripts` (8a, 8b).
  - [x] **8a · EarlierChatMessages.** Done 2026-12-25 ([#597](https://github.com/viko-nexus/organon/pull/597)), off.
        Behind `transcripts`: a read-only `Transcript` in a short box (`max-h-72`), which never takes
        ⌘F from the live chat. Its scroll-to-bottom button stays, since `Transcript` has no prop to
        hide it.
  - [x] **8b · SubagentTranscriptRow.** Done 2026-12-25: 8b-1
        [#596](https://github.com/viko-nexus/organon/pull/596) (the hosts send `callId`), 8b-2
        [#598](https://github.com/viko-nexus/organon/pull/598) (the subagent pane on `Transcript`).
        An adapter from the `terminalAgents.subagentTranscript` entries to `Transcript` rows. A tool
        call and its result pair only when both carry the same `callId`; anything else shows
        unpaired. The pane is a full pane, not a compact box.
- **9 · Not in scope, not a task: a chat panel on every page.** The owner chose one module with the VS
      Code look on the existing screens (D-120). A panel that opens from any page stays out until
      the owner asks for it.

## Notes

- [ ] Open bug (2026-12-25): `brandRenameNotice.test.ts` fails on main. Its test "shows to an
      existing install after the rename until dismissed" passes `name` and `formerName` both as
      `"Organon"` and expects the notice, while `shouldShowBrandRenameNotice` shows it only when
      they differ
      ([brandRenameNotice.test.ts L21-L36](https://github.com/viko-nexus/organon/blob/2ce10dea6c/app/apps/desktop/src/renderer/hooks/useDesktopNotices/utils/brandRenameNotice/brandRenameNotice.test.ts#L21-L36),
      [brandRenameNotice.ts L20](https://github.com/viko-nexus/organon/blob/2ce10dea6c/app/apps/desktop/src/renderer/hooks/useDesktopNotices/utils/brandRenameNotice/brandRenameNotice.ts#L20)).
      Still open on 2026-12-31, by reading the code (the test was not run): neither file changed
      since [ef5fca5b79](https://github.com/viko-nexus/organon/commit/ef5fca5b79)
      ([test L21-L24](https://github.com/viko-nexus/organon/blob/744c045feb/app/apps/desktop/src/renderer/hooks/useDesktopNotices/utils/brandRenameNotice/brandRenameNotice.test.ts#L21-L24),
      [code L20](https://github.com/viko-nexus/organon/blob/744c045feb/app/apps/desktop/src/renderer/hooks/useDesktopNotices/utils/brandRenameNotice/brandRenameNotice.ts#L20)).

## Risks

- Step 5 touches the terminal input that many chats use. It needs its own dev-app E2E with the
  owner's layout.
- Step 1 reads data from running agents. It must not start an agent or spend quota just to fill a
  picker.
- This phase runs beside [phase 13](phase-13-rust-host-cleanup.md) step 7. Step 1's host part is
  written in `app-rs` (hard rule 7).

## Owner decision

2026-12-25, the owner: "satu modul chat dipakai sama di semua layar dan tampilan seperti VSCode"
(one chat module used the same way on every screen, looking like VS Code). Recorded as D-120:
steps 0 to 8 plus the VS Code look (step 4); step 9 is out of scope.
