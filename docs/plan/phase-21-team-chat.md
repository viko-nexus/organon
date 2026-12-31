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

## Steps

1. [ ] **Data:** `channels`, `channel_members`, `channel_tasks` and `channel_messages` in the host
   database (Rust migrations), shaped as OpenBot's contracts. Proposed first scope: one channel per
   Organon workspace, pending the choice below.
2. [ ] **Coordinator in the Rust host:** runs a member agent's turn for a task, records task states,
   passes results to the owner, cancels runs; limits on concurrent agents (this Mac has 16 GB).
3. [ ] **Agent tools:** `channel_assign`, `channel_transfer`, `channel_result`, `channel_reply`,
   `channel_cancel`, `channel_history` with OpenBot's descriptions, offered to agents as an MCP
   server of the Rust host (or `organon` CLI commands, to be decided in step 3).
4. [ ] **Team chat UI:** a chat pane that shows each member's messages under its name and avatar,
   the coordinator's notes, and grouped thinking.
5. [ ] **Waiting for sub-tasks card** above the message box, with per-agent state and Stop.
6. [ ] **Orchestrator agent:** a default agent profile with OpenBot's coordinator instructions,
   and channel members chosen from the Agents page.
7. [ ] **Trial** on real work (the owner's Chronicle TPM flow is the example), then decide what to
   keep. Prove tasks recover after a host restart, Stop does not publish a successful result,
   and replay or retry does not publish a result twice.

## Questions for the owner (before step 1)

1. Is a channel one per workspace, or can a workspace have several team chats?
2. Can people other than the owner be members (OpenBot has members), or agents only?
3. How many agents may run at once on this Mac?

## Not planned

OpenBot's routines inside channels, its marketplace, and billing limits.
