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

## Review fixes · 2026-12-04

The implementation is in [PR #224](https://github.com/viko-nexus/organon/pull/224).
These scenarios were recorded before changing the reviewed implementation:

| Finding | Failure | Expected and implemented behavior | Focused regression |
|---|---|---|---|
| R1 | A saved signed-out or expired login still had a launch; a plain provider could keep its signed-out default despite another valid login. | Keep saved keys, but disable unavailable launches and bind a plain provider to its remaining valid login. | `providerEntries.test.ts`: unavailable-login and remaining-valid-login scenarios. |
| R2 | One readable 9Router upstream collapsed to a plain key and lost its model. | Send its explicit upstream alias even for the plain key. | `providerEntries.test.ts`: sole-upstream scenario. |
| R3 | Model-name guessing could identify the wrong 9Router origin and green tab. | Persist `providerEntryKey` through new chats, provider moves, forks, continuation and rewind. Old panes retain the legacy lookup. | `switchedChatPaneData.test.ts` and `nextFallbackProvider.test.ts`: model-independent entry identity. |
| R4 | A new chat changing the host default could change an existing chat's displayed account. | Prefer its session binding, then its saved entry. Do not infer a running chat's account from the mutable default. | `nextFallbackProvider.test.ts`: recorded-login identity. |
| R5 | Changing the default before closing the old chat could leave it changed after a failed close. | Close first for both provider and account moves; preserve queued prompts before changing the default. A failed close leaves the default unchanged and can retry. | `closeChatForProviderSwitch.test.ts`: ordering, retry and post-close account failure. |
| R6 | A blocked automatic move was marked consumed before the recovery lock released. | Report whether the move was accepted; keep a rejected attempt pending and retry it. | `attemptFallbackSwitch.test.ts`: blocked, failed and accepted moves. |

Each behavioral regression above was observed failing before its fix. The final isolated-worktree
run covered 8 provider-entry tests, 12 fallback-key tests, 5 pane-switch tests, 2 fork-data tests,
3 close-order tests and 1 automatic-attempt test, all passing. The runtime-backed account-switch
test needs the main checkout's installed workspace dependencies; it was not runnable in the isolated
worktree (`Cannot find module '@organon/chat-runtime/testing'`). Parent-session integration checks,
review, typecheck and E2E are tracked separately; these are not claimed here.

Known non-terminal quota statuses remain eligible: `token_stale` can be refreshed by the CLI,
whereas `unavailable` can mean a failed quota endpoint rather than revoked credentials. Evidence:
[Claude status semantics](https://github.com/viko-nexus/organon/blob/5c490d47c8b21197e0a8878da74c9d353678fa5d/app/packages/host-service/src/trpc/router/usage/claude.ts#L6-L10)
and [Codex unavailable readings](https://github.com/viko-nexus/organon/blob/5c490d47c8b21197e0a8878da74c9d353678fa5d/app/packages/host-service/src/trpc/router/usage/codex.ts#L173-L205).
No quota rows is not proof of sign-out; configured providers without Claude/Codex account tokens
remain launchable. When every list entry is exhausted, new chat deliberately keeps its former
default; the shortcut is marked in code.

### Independent-review followups

The single independent review found three additional failure paths. Each has a regression test:

- **Queue retained across provider-switch failure:** capture the runtime queue for manual moves as
  well as automatic ones. After close succeeds, save it in pane state before account selection.
  Reuse the retained queue when retrying; a failed close does not mark the session closed.
- **Retry after a completed close:** retain the closed session ID and queue in one pane-local ref.
  Retry account selection without issuing live-session-only commands against that closed ID.
  The runtime-backed account-switch test now covers one failed selection followed by a successful
  retry on the same session ID and verifies that its queue remains intact.
- **New-chat identity:** account-selection failures reject instead of returning an entry whose
  account was never selected. Both new-chat callers display the failure and create no pane, rather
  than silently launching the previous default under the new entry's identity.

The isolated followup tests failed first for the reported reasons: missing retained queue,
rejected retry on a dead session, and a resolved new-chat entry after failed selection. Their
latest focused run passed **6/0 across two files**. The new runtime-backed retry scenario requires
installed workspace dependencies and remains for the parent checkout to run.

Parent-checkout verification after all three followups passed on 2026-12-04:
**52 tests, 0 failures across 11 focused files**, including the runtime-backed closed-session retry
and fork identity tests; **desktop typecheck PASS**; **Biome PASS across 38 changed files**.
The strict i18n check also passed with no missing translations in the 17 translated locales.
Verified code: [e5db69067](https://github.com/viko-nexus/organon/commit/e5db69067c040f7d24e431c2baa18edc49867566).
No second independent review was run.

Sonnet E2E could not start: both attempts failed before testing with
`OAuth access token has expired` (HTTP 503 wrapping an authentication error). The development app
was stopped after the first attempt; the second attempt did not start it. The installed app was
not replaced. The owner approved using the current working session model instead of Sonnet on
2026-12-04. That E2E attempt is in progress; no application scenario is recorded as passed.

**Still pending:** installed-app E2E with evidence for new 9Router · Codex chat, move to
9Router · Claude, correct active-entry dot and move notice, and restoration of any test data.
Install must wait for the owner to be at the Mac. No live data or credentials were touched by
these isolated-worktree tests.

## Not verified yet

- How each new-chat entry point picks its agent today (composer, New Workspace, CLI).
- Whether a 9Router family alias (`codex`, `claude`) already falls back inside 9Router.
