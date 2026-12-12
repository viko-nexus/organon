# Phase 19 · Agents and provider fallback the OpenBot way

**Status: approved 2026-12-12 ([D-91](../product/decisions.md#d-91--2026-12-12--agents-and-fallback-follow-openbot-in-the-rust-host)). Not started.**
The owner asked on 2026-12-12 to study how [OpenBot](https://github.com/nightly-labs/openbot) sets
up and uses providers and agents (title, description, instructions, skills, memory, provider,
fallback), and to adopt it in Organon. Where the two conflict, OpenBot is the reference.

**License.** OpenBot is PolyForm Noncommercial
([LICENSE](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/LICENSE)).
As in D-61 and [phase 10](phase-10-openbot-ideas.md), we copy behaviour, not code, prompts or text.

`OB` below is `https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0`;
`OR` is `https://github.com/viko-nexus/organon/blob/e58ebd6d4`.

## How OpenBot works (read at commit 74c84ab)

| Concept | OpenBot | Evidence |
|---|---|---|
| Agent profile | `name`, `title`, `description`, `provider`, `model`, `reasoningEffort`, `providerAccountId`, `backupModels`, `usageLimitReturn`, `memory`. | [ipc-agents.ts L232-282](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/packages/contracts/src/ipc-agents.ts#L232-L282) |
| Instructions | A file in the agent's own workspace (`AGENTS.md`), editable in settings or by the agent, injected up to 32,000 chars when the CLI does not read it. | [agents.md L1561-1600](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/docs/architecture/agents.md#L1561-L1600) |
| Backup models | Per agent: `{automatic, order}`, at most 8 entries of provider, model, account and effort. | [ipc-agents.ts L137-146](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/packages/contracts/src/ipc-agents.ts#L137-L146) |
| What moves an agent | A plan usage limit, and provider errors: rate limit, auth, billing, unavailable (5xx), network, timeout. | [turn-lifecycle.ts L211-223](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent/turn-lifecycle.ts#L211-L223) |
| Order and holds | The first backup that is not the current model and not held. A failed model is skipped for 10 minutes; a usage limit is re-checked every 15 minutes. | [agent-service.ts L5366-5380](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent-service.ts#L5366-L5380), [usage-limit-gate.ts L11-17](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent/usage-limit-gate.ts#L11-L17) |
| After work started | The turn continues on the backup with its work so far, for a usage limit and for the error causes above. | [turn-lifecycle.ts L3284-3293](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent/turn-lifecycle.ts#L3284-L3293) |
| Ask first | With `automatic` off, the usage-limit card asks which backup to use. | [agent-service.ts L5366-5369](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent-service.ts#L5366-L5369) |
| Going back | `usageLimitReturn` remembers the model left; the agent returns when the hold ends and the usage read confirms it. A manual pick drops it. | [agent-service.ts L5068-5085](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent-service.ts#L5068-L5085) |
| Skills | Per agent, installed into the agent workspace's `.agents/skills` and `.claude/skills`; "skill learning" can write skills from the memory review. | [skills-and-plugins.md L8-31](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/docs/architecture/skills-and-plugins.md#L8-L31) |
| Memory | Per agent, up to 64 entries; "essential" ones injected every turn, the rest searchable; a `remember` tool; a review every 20 turns by default. | [providers.md L208-260](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/docs/architecture/providers.md#L208-L260) |
| Delegation | `list_agents` and `send_message` tools; an agent hands work outside its profile to a teammate. | [agents.md L1020-1034](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/docs/architecture/agents.md#L1020-L1034) |

## Organon today (commit e58ebd6d4)

- **Fallback moves only on a usage limit**: Claude's `rate_limit_info.status == "rejected"` or the
  CLI's text ([usageLimit.ts L11-34](https://github.com/viko-nexus/organon/blob/e58ebd6d4/app/packages/chat-runtime/src/harness/usageLimit/usageLimit.ts#L11-L34)).
  Auth, 429, 5xx, network and timeout errors stop the chat.
- **The move runs in the renderer**, in a `SessionView` effect
  ([SessionView.tsx L783-848](https://github.com/viko-nexus/organon/blob/e58ebd6d4/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/%24workspaceId/hooks/usePaneRegistry/components/ChatSession/components/SessionView/SessionView.tsx#L783-L848)).
  Unverified: whether a chat whose pane is not on screen moves at all.
- **One global order** for every chat (D-88), with only an on/off switch; no ask-first mode and no
  return to the original provider.
- **A move starts a new provider session** with a transcript handoff of up to 36,000 chars
  ([session-handoff.ts L148-172](https://github.com/viko-nexus/organon/blob/e58ebd6d4/app/packages/shared/src/session-handoff.ts#L148-L172)).
  OpenBot keeps the same agent and chat; Organon pays the handoff tokens on every move.
- **Roles** (phase 4) are Claude-only terminal agents in `~/.claude/agents/<role>.md`, with a
  description and persona but no title, provider or model; chat does not carry them.
- **Memory** is global plus per project, reviewed every 10 prompts (D-86, D-89); no per-agent layer.

## Review of the adoption (my own read)

1. **Fallback first, profile second.** The fallback is the part the owner likes most, and it is
   self-contained. The agent profile depends on roles reaching chat, which they do not today.
2. **The move must leave the renderer.** Per-role orders, background chats and the memory review's
   provider choice (D-90 limit) all need the order and the decision on the host. Hard rule 7 puts
   new host logic in the Rust host; the owner confirmed that (D-91).
3. **Instructions and skills cannot live in the workspace folder.** OpenBot gives each agent its own
   workspace. Organon's workspace is the owner's project folder (D-83), so an agent's `AGENTS.md`
   or `.claude/skills` there would edit the owner's repos. Keep them under
   `~/.organon/agents/<role>/` and inject them, the way memory is injected
   ([inject.ts L5-25](https://github.com/viko-nexus/organon/blob/e58ebd6d4/app/packages/host-service/src/memory/inject.ts#L5-L25)).
4. **Error fallback needs holds, or it bounces.** A 10-minute skip per failed entry, one rerun per
   message per entry, and an auth failure holding the whole login, as OpenBot does.
5. **Going back costs a handoff each time.** It should be a setting, on by default only if the owner
   accepts the token cost.
6. **Continuing after work can repeat a tool step.** The handoff already asks the agent to check git
   and file state first; keep that and show the move line.

## Steps (one PR each, in order)

The owner's answers (D-91) set the order: the per-agent order and the move decision go to the Rust
host first, so every later step builds on one place. Each step gets its tests and one review round.

1. [ ] **Agents in the Rust host.** A store for agent profiles (`name`, `title`, `description`,
   provider, model, effort, account, `backupModels {automatic, order ≤ 8}`) with a default agent
   whose backup order is copied once from today's renderer setting (D-88 list). Chats record their
   agent; a chat without one uses the default. Routes behind the front door (D-58, D-60).
2. [ ] **The move decision in the Rust host.** Holds per entry (usage limit re-checked every
   15 minutes, a failed entry skipped for 10 minutes, a failed login holds the whole login), one
   rerun per message per entry, and the "next ready backup" rule. The renderer only shows the move
   line and starts the handoff the host asks for, so a chat that is not on screen moves too.
3. [ ] **Fallback on provider errors**: the chat runtime classifies rate limit, 5xx/overloaded,
   network, timeout, auth and billing failures and reports them to the host like a usage limit.
4. [ ] **Ask first**: with `automatic` off, the usage-limit card lists the agent's ready backups.
5. [ ] **Continue after work** (D-91 item 3): the handoff carries the last steps and tells the
   agent to check git and file state before repeating anything.
6. [ ] **Go back after the reset** (D-91 item 2): remember `returnTo`; move back when the reset has
   passed, the usage read confirms it and the chat is idle; a manual pick clears it.
7. [ ] **Agent profiles in Settings and in chat**: edit name, title, description, provider, model
   and backups; instructions in `~/.organon/agents/<agent>/instructions.md`, injected for Claude,
   Codex and Antigravity up to a set limit; pick an agent for a chat. Phase 4's Claude roles become
   agents.
8. [ ] **Per-agent skills** under `~/.organon/agents/<agent>/skills`, after phase 15's skill review.
9. [ ] **Delegation**: `list_agents` and `send_message` through the `organon` CLI, after step 7.

Not planned: a per-agent memory layer (D-91 item 4); memory stays global plus per project, reviewed
every 10 prompts.

## Questions for the owner (answered 2026-12-12, D-91)

1. Fallback order per agent, exactly as OpenBot.
2. Go back after the reset: yes.
3. Continue after work: yes.
4. Memory review stays every 10 prompts.
5. The fallback lives in the Rust host.
