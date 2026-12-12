# Phase 19 · Agents and provider fallback the OpenBot way

**Status: draft, 2026-12-12. Waits for the owner's answers to the questions at the end.**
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
   new host logic in the Rust host; that decides where steps 3 and 6 land.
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

## Steps (one PR each, smallest first)

1. [ ] **Fallback on provider errors before any output**: rate limit, 5xx/overloaded, network,
   timeout; auth holds the login. 10-minute skip, one rerun per message per entry. Files:
   `chat-runtime/src/harness/turnFailure`, `acpAdapter.ts`, `SessionView.tsx`,
   `nextFallbackProvider.ts`. Test: classification table tests, `nextFallbackProvider.test.ts`,
   E2E with the fake harness.
2. [ ] **Ask-first mode**: `mode: "auto" | "ask"` replaces `enabled` (old values healed); in Ask mode
   the usage-limit card lists the next entries. Test: schema heal tests, card unit test.
3. [ ] **Move the order and the move decision to the host** (TypeScript or Rust, owner decision 5),
   so background chats move too. One-time copy from the renderer setting. Test: router and
   migration tests, a background-chat E2E.
4. [ ] **Go back after the reset**: remember `returnTo`; move back when the reset passed, quota is
   under 100% and the chat is idle; a manual pick clears it. Behind a setting. Test: unit test of
   the return rule, E2E with a fake limit.
5. [ ] **Continue after work** for the step 1 causes, with the last steps in the handoff. Test:
   `session-handoff.test.ts`, fake-harness E2E.
6. [ ] **Agent profile in chat**: `title` and `description` on roles; instructions in
   `~/.organon/agents/<role>/instructions.md`, injected for Claude, Codex and Antigravity up to a
   set limit; a role can be picked for a chat. Settings › Agents edits them.
7. [ ] **Per-role provider, model and backup order** (needs a D-88 decision): a role overrides the
   global list with its own `{automatic, order ≤ 8}`; chats without a role keep the global list.
8. [ ] **Per-agent memory layer** (needs a D-86/D-89 decision): an agent scope beside global and
   project, an essential/searchable flag, later a `remember` tool.
9. [ ] **Per-agent skills** under `~/.organon/agents/<role>/skills`, after phase 15's skill review.
10. [ ] **Delegation**: `list_agents` and `send_message` through the `organon` CLI, after step 6.

## Questions for the owner

1. Fallback order: per role (OpenBot), one global list (D-88), or both with the global list as the
   default?
2. Go back to the first provider after the reset, at the cost of a handoff per move?
3. Continue on the backup after the agent already did work (a tool step may run twice)?
4. Memory: add a per-agent layer? Review every 10 prompts (D-89) or 20 (OpenBot)?
5. The host-side fallback (step 3): TypeScript host now, or the Rust host (hard rule 7)?
