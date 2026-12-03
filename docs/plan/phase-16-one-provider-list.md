# Phase 16 · One provider list: chat default, picker, rings and fallback

**Status: approved 2026-12-04 (D-88).** The owner's concept: the provider fallback list in
Settings › Providers is the one list that decides which provider and login a chat uses.

## The concept

- The fallback list holds one entry per provider login and per 9Router upstream, for example:
  9Router · Codex, 9Router · Claude, Claude · eko@chronicle.rip, Claude · eksant@gmail.com,
  Antigravity, Codex.
- A **new chat starts on the first entry that still has quota.**
- When the chat hits a usage limit it moves to the next entry with quota (below first, then from
  the top, skipping entries it already left: D-87).
- The sidebar quota rings and the chat picker's provider tabs show **the same entries in the same
  order**; a tab click moves the chat (D-87).
- Every move, automatic or by hand, is shown in the chat as a short line in small text, for
  example "Moved to 9Router · Claude — 9Router · Codex reached its limit".

## 9Router upstreams (checked 2026-12-04)

9Router runs as Claude Code pointed at the 9Router server (`nineRouterProviderConfig`); the model
name picks the upstream. The owner's server (`https://9dev.chronicles.rip`, read with the token
stored in the 9Router agent config, owner's permission) lists 63 models: prefixes `cx/` (OpenAI
Codex), `cc/` (Claude Code), `glm/`, `xmtp/` and `mmf/` (MiMo), `oc/` (OpenCode free), and family
aliases `codex`, `claude`, `glm`, `mimo`. The quota rings already read 9Router accounts per upstream
(`nineRouter.usage`, account `provider` = `codex`, `claude`, `glm` …).

So a 9Router entry is keyed `9router:<provider>` and runs the 9Router config with the model
`<provider>` (the family alias) when the server lists it, else the first `<prefix>/` model.

## Steps

1. **Entries.** One shared list builder: expand the saved order into entries (logins as today,
   `9router` into its upstreams with a readable account), each with a label, an icon, how to
   launch it (preset, config, model, login) and whether it is out of quota. Old saved orders keep
   working.
2. **Fallback and picker on entries.** `nextFallbackProvider` and the picker tabs use the entries;
   moving to a 9Router upstream passes its model; moving to a login sets that login first.
3. **Rings in the same order and keys.**
4. **New chat default.** A new chat starts on the first entry with quota instead of the fixed
   default agent.
5. **Move notice.** A small line in the chat timeline for each move, with the reason.
6. **Events.** `agent_switch` records the entry keys moved from and to.

## Not verified yet

- How each new-chat entry point picks its agent today (composer, New Workspace, CLI).
- Whether a 9Router family alias (`codex`, `claude`) already falls back inside 9Router.
