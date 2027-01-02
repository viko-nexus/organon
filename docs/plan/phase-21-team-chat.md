# Phase 21 · Team chat: an orchestrator agent hands work to other agents

**Status: approved 2026-12-12 ([D-97](../product/decisions.md#d-97--2026-12-12--team-chat-is-its-own-phase-after-the-rust-runtime)). Not started.**
The owner showed OpenBot's team chat on 2026-12-12: an orchestrator agent (VI-KO) splits a request,
two agents (VI-PRO, VI-QA) work on their parts in the same chat under their own name and avatar, and
a "Waiting for sub-tasks 0/2" card above the message box shows each one Working, with Stop. The owner
asked for the same in Organon. It is the "one orchestrator agent that delegates" goal of D-94.

`OB` below is `https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd`
(OpenBot `main`, read 2026-12-12). Copying OpenBot code and prompts is allowed by D-92, with its
license notice.

## How OpenBot does it

| Part | What it does | Evidence |
|---|---|---|
| Channel | A shared chat with members (people and agents). Each message has an author `member`, `agent` or `coordinator`, and the task it belongs to. | [ipc-chat-channels.ts L105-L140](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/packages/contracts/src/ipc-chat-channels.ts#L105-L140) |
| Task | One unit of work: owner agent, parent and root task, instruction, expected result, dependencies, and the state `queued`, `running`, `waiting`, `paused`, `completed`, `failed` or `cancelled`. | same file, L105-L125 |
| Tools the agents get | `channel_assign` gives a subtask and keeps ownership. `channel_transfer` hands the whole task over. `channel_result` publishes the result once. `channel_reply` asks another member a short question (2 replies per request). `channel_cancel` stops a run. Plus memory, members, instructions and routines. | [channel-tools.ts L28-L134](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/src/backend/channel-tools.ts#L28-L134), [channel-replies.ts L5](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/src/backend/channel-replies.ts#L5) |
| Waiting card | Above the message box: "Waiting for sub-tasks", `done/total`, one row per agent with its task and Asked, Working, Replied, Failed or Stopped, and Stop. | [ConversationComposer.tsx L528-L540](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/src/renderer/src/features/conversation/ConversationComposer.tsx#L528-L540), [awaiting-replies.ts](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/src/renderer/src/awaiting-replies.ts), `chat.awaiting.*` in [chat.ts L97-L108](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/packages/i18n/src/messages/en/chat.ts#L97-L108) |
| Conversation | Each agent's messages under its name and avatar; agents thinking together show as "VI-PRO and VI-QA · Checking the details…". | [channel-conversation.tsx](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/src/renderer/src/features/channels/channel-conversation.tsx), [channel-conversation-rows.ts](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/src/renderer/src/features/channels/channel-conversation-rows.ts) |

## What Organon has and lacks (2026-12-12)

- **Has:** agent profiles in the `agent_profiles` table (phase 19 step 1, D-94); chats that run one
  agent each through ACP (`chat-runtime`, host-service `chat-v3`); the `organon` CLI, which agents
  can call; provider settings and the Agents page, including backup-model settings
  ([phase 19 steps 7 and 8](phase-19-openbot-agents-and-fallback.md#steps-one-pr-each-in-order)).
- **Added by 2026-12-17:** the Rust host runs Claude, 9Router and OpenCode chats, on screen or not, and
  holds each agent's Instructions and Rules ([phase 20](phase-20-rust-agent-runtime.md#how)).
- **Since 2026-12-31:** every chat runs in the Rust host and Node's chat runtime is deleted
  ([D-128](../product/decisions.md#d-128--2026-12-30--chat-v3-retires-chats-never-go-to-node)); host-service
  is retired ([phase 13](phase-13-rust-host-cleanup.md), D-130). The `chat-runtime` and `chat-v3` named
  above are gone.
- **Lacks:** a chat with several agents; a host that runs several agents at once and moves tasks
  and results between them while no window shows the chat; delegation tools, channel member
  selection, and coordinator instructions.

## Order (why it comes after phase 20)

Hand-offs must go on while the chat is not on screen and after a restart, so the coordinator lives
in the host. The agent runtime moves to the Rust host in phase 20 (D-95). Building the coordinator
in TypeScript first would mean writing it twice. The Agents page is shipped. Implementation
starts after [phase 20](phase-20-rust-agent-runtime.md) under [D-97](../product/decisions.md#d-97--2026-12-12--team-chat-is-its-own-phase-after-the-rust-runtime).
Phase 20 is done (D-128), so step 1 can start once the owner answers the questions below.

## Design reference: the agent map (owner, 2026-12-24)

The owner asked that the team chat show its agents the way Claude Code's agent map does, in the
chat and, if it can be done, in the CLI as well. Screenshot taken from Claude Code's VS Code
extension during phase 13 work on 2026-12-24, cropped to the two parts:

![Agent map panel](../media/team-chat/agent-map-panel.png)

![Agent count badge in the composer](../media/team-chat/agent-map-badge.png)

What it shows, to copy:

- **A badge in the composer bar**, "1 agent", that counts the agents still running and opens the map.
- **A panel "Agent map"** with the total ("3 agents") and a tree: the main (orchestrator) agent on
  top, its model and context size, and one indented row per member agent under it.
- **Each row:** the agent's name and its task ("Dev A: 6-3a usage local reads"); a status dot
  (orange while working, green when finished); a second line with what it is doing now ("Bash ·
  Commit and push QA fixes") or "Finished"; on the right its elapsed time and tokens; a chevron
  that opens that agent's own transcript.
- **CLI, if feasible:** the same tree as text from an `organon` command (name to be decided in
  step 3), with status, current activity, elapsed time and tokens per agent.

Steps 4 and 5 below build this panel and badge next to OpenBot's waiting card.

### Keep: watching a member agent work (owner, 2026-12-24)

The owner showed a second screenshot (not stored: it shows a client project's code). An agent runs
in an Organon terminal pane, and next to it the workspace shows what that agent is changing live:
the changed-files list with line counts, and the diff of each file, while the agent keeps working.
The owner likes this and asked to keep it: when the orchestrator gives a task to a member agent,
the person must be able to see, transparently, what that agent is doing.

- Each member agent's row in the agent map opens that agent's own live view: its terminal or chat
  transcript, plus the files it has changed so far and their diffs (the existing Changes view of
  its workspace or worktree).
- Removals in other phases must not take this away: the terminal pane, the Changes view and its
  ⌘⇧G shortcut stay.

### Runtime readiness review · 2026-12-13

| Required by Phase 21 | Organon on merged `main` | Readiness |
|---|---|---|
| Start member turns from Rust without a renderer | The [production entry point](https://github.com/viko-nexus/organon/blob/8638f16698c87a9c62c703c9174debd402dd5c38/app-rs/crates/host/src/main.rs#L85-L95) uses the regular front door. The [native router](https://github.com/viko-nexus/organon/blob/8638f16698c87a9c62c703c9174debd402dd5c38/app-rs/crates/host/src/front_door.rs#L150-L180) is an isolated acceptance harness. | Blocked on Phase 20 production execution. Do not ship a second coordinator in Node. |
| Enforce each member's profile and permissions | [Profile binding](https://github.com/viko-nexus/organon/pull/307) persists the selected profile separately from the provider account. It is not execution of that profile's Instructions or Rules. | Blocked on [Phase 20 step 6a](phase-20-rust-agent-runtime.md#how). A lead must not grant its own permissions to a delegate. |
| Recover member sessions and task results after restart | OpenBot keeps a [separate execution thread per channel/member](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/docs/architecture/channels-and-messaging.md#L323-L326), and [reconciles provider acceptance before retry](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/docs/architecture/channels-and-messaging.md#L722-L743). Organon's [native acceptance host](https://github.com/viko-nexus/organon/blob/8638f16698c87a9c62c703c9174debd402dd5c38/app-rs/crates/host/src/native_chat.rs#L21-L34) keeps its live process registry in memory. | A live registry and readable chat journal are not a restart-safe task scheduler. Keep E2E acceptance open until both the runtime and the channel coordinator are wired. |

Keep all implementation and installed acceptance boxes open. A fixture-only prototype before Phase 20 would require an explicit sequencing decision and would not satisfy the live acceptance gate.

## Settings and orchestration review · 2026-12-13

Reference: [OpenBot `004a4d0`](https://github.com/nightly-labs/openbot/commit/004a4d0e91b32b230aaeae9b50267fc8bdd515ff) and the owner's screenshots. The screenshots show a configured coordinator and team; their names, role instructions, access choices, and provider accounts are examples, not OpenBot defaults. The proposed Organon scope below is not a new approved decision.

### Layout and ownership

| Surface | OpenBot evidence | Proposed Organon scope |
|---|---|---|
| Team chat | A channel in the chat list, with member identity in the transcript and an inline waiting card. The card is derived from task state, not from parsing chat text. [Channel view](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/src/renderer/src/features/channels/channel-conversation.tsx#L273-L305), [waiting states](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/src/renderer/src/awaiting-replies.ts#L122-L169) | One shared transcript, member avatar and name, quoted request on handoffs, grouped activity, progress above the composer, and a Settings side panel. Keep the first version inside the workspace. |
| Channel Settings | Identity and instructions save on blur; a Browser selector, isolated-memory switch, Memories/Routines/Folders rows, context actions, then Members. A crown sets the lead on an existing member. [Editor](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/src/renderer/src/features/channels/ChannelEditor.tsx#L305-L492) | Ship channel name, instructions, member picker, lead crown, and routing explanation first. Preserve the grouped row layout. Show Browser, Memory, Folders, or context actions only when the corresponding host policy or operation is implemented. |
| Agent Settings | Identity/description, Brain (model, account, effort, backups), voice and color, then Knows, Does, and Rules. Instructions opens a read view with explicit Edit/Save and conflict feedback. [Shared panel](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/packages/ui/src/features/conversation/AgentSettingsPanel.tsx#L1274-L1413), [Knows/Does](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/src/renderer/src/features/conversation/AgentSettingsPanel.tsx#L510-L615), [Instructions](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/packages/ui/src/features/conversation/AgentInstructionsView.tsx#L92-L263) | Reuse [phase 19 Agent Settings](phase-19-openbot-agents-and-fallback.md#steps-one-pr-each-in-order) and [phase 20 Instructions and Rules](phase-20-rust-agent-runtime.md#how). The coordinator is an ordinary profile selected as lead per channel, not a separate provider or duplicated settings page. Backups and skills keep their existing phase owners. |

Keep the screenshot's stable visual pattern: a narrow side panel, grouped rows with values or counts on the right, drill-down pages with Back, and destructive controls separated from routine settings. [Backup models](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/packages/ui/src/features/conversation/BackupModels.tsx#L255-L403) uses Ask before switching and a numbered order. [Permissions, Folders, and Advanced](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/packages/ui/src/features/conversation/AgentSettingsPanel.tsx#L1432-L1668) are agent-level pages, not grants from the coordinator. The screenshots show memory source selection separate from saved memories, and a skills dialog separate from the channel member picker. Do not copy a screenshot's Full access, computer-use toggle state, memory provider, or backup accounts as defaults.

OpenBot's isolated memory keeps writes from the channel within the channel; existing agent memories can still enter it. It is not full isolation. OpenBot also lets channel folder grants affect a member's own chats, not just the channel. Do not copy that access expansion by default: use the workspace boundary, and scope any later grant to the channel turn. Browser permissions must be enforced by the host and fail closed on invalid or removed members, not just hidden in the UI. See [memory, folders, and browser rules](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/docs/architecture/channels-and-messaging.md#L674-L711). The screenshot's **New conversation**, **Compact context**, and **Delete history** are distinct actions, not one reset; defer them until session lifecycle and data-retention semantics are specified.

### How the orchestrator issues work

1. **Host chooses the initial owner.** OpenBot resolves explicit recipients, replies, and certain follow-ups without a model. For other messages, a separate tool-free routing session uses the lead's model and can select one or several members. An unclear request falls back to the lead. An explicit request for one member to coordinate goes to that member alone. The screenshot's profile instructions say to route unnamed requests to the coordinator; that text does not by itself guarantee that the platform router does so. [Routing and mentions](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/docs/architecture/channels-and-messaging.md#L323-L376).
2. **Lead delegates a bounded brief.** `channel_assign` sends `recipientAgentId`, `task`, `expectedResult`, and `sourceMessageIds`, with optional dependencies and resources. The host validates membership, source messages, duplicate ownership, and dependency cycles. The parent retains ownership and waits; the handoff appears in the shared chat. `channel_transfer` changes the owner of the same task and ends the sender's turn. [Validation, persistence, handoff](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/src/backend/channel-service.ts#L3623-L3776).
3. **Specialist works in its own channel session.** OpenBot keeps a separate execution thread per channel/member. The turn receives the assignment, expected result, channel rules, referenced messages, dependency results, and bounded history. It does not reuse the member's direct chat or treat peer output and memory as user instructions. `channel_reply` is a short clarification, not a substitute for assigning work. [Threads](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/docs/architecture/channels-and-messaging.md#L323-L326), [packet](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/src/backend/channel-history.ts#L635-L707), [replies](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/docs/architecture/channels-and-messaging.md#L485-L512).
4. **Host delivers results and resumes the owner.** `channel_result` posts result text as an attributed message with a stable assignment-derived ID; the owner integrates child results and answers the user. OpenBot refuses a final result while required replies or results have not been delivered. [Result handler](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/src/backend/channel-service.ts#L3470-L3504). OpenBot limits automatic assignments to eight per root request and active assignments to two per channel. Stop pauses the task and its descendants; Continue resumes, Reassign changes the worker after the prior turn stops, and Cancel ends eligible runs. Operation IDs and task revisions prevent duplicate visible results; they do not make external side effects exactly-once. [Limits](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/docs/architecture/channels-and-messaging.md#L378-L383), [recovery and stop](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/docs/architecture/channels-and-messaging.md#L722-L743), [tool contracts](https://github.com/nightly-labs/openbot/blob/004a4d0e91b32b230aaeae9b50267fc8bdd515ff/src/backend/channel-tools.ts#L10-L78).

**Recommended first slice:** deterministic lead-first routing for unnamed requests, with explicit recipient/reply as overrides, if the goal is the owner's coordinator-led team. This matches the configured workflow, not every OpenBot default. If parity means OpenBot's general automatic role selection, add the separate router after the lead-first flow is proven. Make the distinction visible in acceptance. Give the lead editable profile instructions for role boundaries and task briefs; put shared rules in Channel Instructions. The host enforces membership, worktree and tool access, and approval checks. A delegate must not inherit the lead's privileges or bypass a human approval. This phase supplies the coordination mechanism, not an automated security-audit workflow.

## Steps

1. [ ] **Data in Rust:** persist workspace-scoped channel, instructions, member and lead IDs,
   messages, tasks, attempts, revisions, and idempotency receipts. A lead must be a member. Keep
   standalone chats independent from per-channel member sessions.
2. [ ] **Initial routing and coordinator:** route named recipients and replies deterministically;
   agree on the unnamed-message rule below. Schedule work without an open renderer, record
   dependencies, and resume an owner after results settle. Apply a host-wide concurrency limit;
   serialize overlapping writes or give writing members distinct worktrees.
3. [ ] **Agent tools:** implement `channel_assign`, `channel_transfer`, `channel_result`, and
   `channel_history`; add bounded replies and cancellation after the core round trip. Decide on
   MCP or CLI transport at this step. Derive caller identity and scope from the host session, not
   from model-provided IDs. Reject cross-channel reads, nonmember assignments, and dependency cycles.
4. [ ] **Workspace team chat and Channel Settings:** reuse Organon settings components. Add
   channel name and instructions, member selection from existing profiles, and lead crown. Show
   author/avatar, quoted handoffs, and grouped activity in one conversation. Keep Agent Settings
   separate; do not duplicate the profile editor.
5. [ ] **Progress and recovery:** show Waiting for sub-tasks above the composer with per-task
   status and Stop. Distinguish paused, failed and cancelled; none counts as a successful result.
   On restart, reconcile recorded turns and do not automatically replay an unknown write outcome.
6. [ ] **Coordinator setup:** document a reusable lead profile and member roster. The safe trial
   uses a neutral read-only task: lead assigns two independent parts, both members return under
   their own names, and the lead reports one combined result. No real account or work data is needed.
7. [ ] **Acceptance:** verify role edits affect subsequent dispatches; an explicit address goes to
   the correct member; closing the pane does not stop progress; Stop blocks late success; retry
   does not publish twice; restart after a result does not redispatch that task; and a member cannot
   read another workspace or act outside its permissions. Verify settings and status in a narrow pane.

## Questions for the owner (before step 1)

1. Is a channel one per workspace, or can a workspace have several team chats? Start with one in the UI if the trial needs only one.
2. Can people other than the owner be members, or is the first version local owner plus agent profiles?
3. How many workers may run at once on this Mac? Use OpenBot's two active assignments per channel as a trial reference, not an approved Organon default.
4. For unnamed requests, should the lead always receive the request (the submitted team pattern), or should a routing model be allowed to send it directly to specialists (OpenBot's general behavior)?

## Not planned in the first slice

Channel routines, external memory providers, OpenBot marketplace and billing, channel-wide folder
permission expansion, cross-channel delegation, and remote team membership before the local loop is proven.
