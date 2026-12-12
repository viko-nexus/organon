# Phase 16 · One provider list: chat default, picker, rings and fallback

**Status: merged 2026-12-04 ([#224](https://github.com/viko-nexus/organon/pull/224), D-88).**
This records the original shared provider-list design. The [Providers redesign](phase-19-openbot-agents-and-fallback.md#steps-one-pr-each-in-order)
and per-agent backups supersede parts of the settings UI. Live verification gaps below are not
closed by the redesign. The owner's original concept: the provider fallback list in
Settings › Providers is the one list that decides which provider and login a chat uses.

**Current disposition:** superseded on 2026-12-12. This is the historical global-list implementation.
[D-91](../product/decisions.md#d-91--2026-12-12--agents-and-fallback-follow-openbot-in-the-rust-host)
replaces global fallback as the target with per-agent fallback. Track shared installed provider UI
checks in [phase 17](phase-17-chat-provider-dropdown.md#acceptance), and runtime fallback in
[phase 20 step 5](phase-20-rust-agent-runtime.md#how).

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
2026-12-04. The development-app run then verified these UI journeys on
[e5db69067](https://github.com/viko-nexus/organon/commit/e5db69067c040f7d24e431c2baa18edc49867566):

- A new chat skipped exhausted native accounts and selected `9router:codex`, model `codex`.
- Clicking the 9Router Claude tab created a different session, stored `9router:claude`, moved the
  active-entry indicator and displayed the move notice.
- Moving back to 9Router Codex created another session and produced a live response containing
  the requested fixed word `phase16-ok`.

The Claude response remains blocked by an expired upstream OAuth token. The dashboard SSO login
worked, but does not renew the upstream provider's credentials. Its model-selection command also
reported `session/set_config_option: Internal error`; that cause remains unverified.

The run found **E2E-16-01**: a gateway using `ANTHROPIC_AUTH_TOKEN` was recorded as the local Claude
subscription because ACP launch only checked `ANTHROPIC_API_KEY`. The fix recognizes either
credential as API billing; its assertion failed before the change, then **24 focused host tests**
and **host-service typecheck** passed. Live verification of this fix remains pending.

Local screenshots and numeric evidence are under `~/.organon/phase16-evidence/`; they contain
private sidebar/account labels and were not published. Preference/workspace state was restored:
before and after SHA-256 both
`e6ca05ca3ed58a7ec91c3fdae6e6e29fa14652d68590891e147473dac8f28833`.
The copied dev provider environment/settings were also restored, with 23 agent configurations
before and after. The dev app was stopped; the installed app was not replaced. Scratch session
history and the owner's dev SSO login remain; consumed provider quota cannot be restored.

### Developer-journey followups · 2026-12-04

The owner delegated hands-on developer-journey testing and evidence-backed improvements while
resting. Scope stayed within the existing provider/chat workflow; no speculative feature was added.

- **E2E-16-01 verified live:** gateway bearer credentials now produce API billing identity instead
  of the local Claude subscription. The account-limit notice count on the test gateway chat was
  **0** after restart. Fix: [31c9b3719](https://github.com/viko-nexus/organon/commit/31c9b3719).
- **E2E-16-02 verified live:** duplicate short provider names now show their full distinct labels;
  the tab strip scrolls horizontally instead of clipping longer labels. The two upstream tabs
  visibly read `9Router · OpenAI Codex` and `9Router · Claude Code`.
  Fix: [b7ca972f4](https://github.com/viko-nexus/organon/commit/b7ca972f4).
- **E2E-16-03 verified live:** ACP error details are retained. A no-prompt probe of the real adapter
  proved its model-selection error contains `data.details` with the upstream OAuth failure and
  `model not changed`; Organon had discarded this field. The final UI now displays that cause.
  Fix: [6a29b5920](https://github.com/viko-nexus/organon/commit/6a29b5920).

All three regression assertions failed before the fixes and passed afterwards. Final focused
checks passed **53 desktop tests across 11 files** and **27 host/runtime tests across three files**;
desktop, host-service and chat-runtime typechecks passed sequentially. Biome checked **43 files**
with no fixes needed. The additional label/error changes introduce no new translatable text.

Final local UI evidence: `final-codex-tabs-quota.png` and `final-actionable-auth-error.png` in the
private evidence directory above. The owned scratch runtime session was explicitly closed
(HTTP 200), preference/workspace hash restored to the baseline above, copied dev configuration
restored, and the dev app stopped. Agent configuration count remains 23. Existing scratch history
and the owner's SSO login remain for evidence; these are not represented as a full database reset.

**Candidate build:** completed on 2026-12-04 from
[12cf65215](https://github.com/viko-nexus/organon/commit/12cf65215), without installing, at
`app/apps/desktop/release-phase16/mac-arm64/Organon.app` (version 2.0.9).
`codesign --verify --deep --strict` passed; the designated requirement uses the local signing
certificate and identifier `com.vikonexus.organon`. A recursive binary scan found **0 home-path
matches**. The bundle contains the provider identity, queued-switch, gateway-token, move-notice
and actionable-error markers. These are packaging checks, not installed-app E2E.

**Candidate verification limit:** Claude upstream OAuth renewal and a real automatic-limit fallback
journey were blocked when this candidate was checked. The later merge in
[#224](https://github.com/viko-nexus/organon/pull/224) does not establish either live result.

**Open in [phase 17](phase-17-chat-provider-dropdown.md#acceptance), not tracked twice here:**
installed-app E2E with evidence for new 9Router · Codex chat, move to
9Router · Claude, correct active-entry dot and move notice, and restoration of any test data.
Install must wait for the owner to be at the Mac. No live data or credentials were touched by
these isolated-worktree tests.

### Responsive chat regression · 2026-12-04

The owner reported that narrowing the chat/right pane clipped the transcript and composer.
A real development-app measurement reproduced a **428 px pane with a 583 px chat wrapper**.
The wrapper introduced for the move notice was a flex child without `w-full min-w-0`;
its minimum content width prevented the existing footer's responsive behavior from activating.

The fix adds only those two classes to the shared chat wrapper. A structural regression assertion
failed before the change and passed afterwards; actual CSS layout was verified over CDP rather
than claimed from the DOM test environment. Six focused layout/provider-switch tests passed,
desktop typecheck passed, and the one independent review found no verified regression.

Repeated viewport changes exercised actual panel widths **428, 445, 728 and 980 px**. Chat and
footer `scrollWidth` equalled their available width, and the send button stayed inside the pane
on every pass. Private before/after screenshots and numeric evidence live at
`~/.organon/responsive-chat-evidence/`. This run exercised the main chat with the right file pane
open; a separate right-side chat and an expanded earlier-history drawer remain unverified.
No provider/default-account changes or test prompts were made for the layout check.

### Independent folder focus for open chats · 2026-12-04

The owner clarified that chat panes are open in both a Doa SAS project and Organon under Viko
Nexus, but only the latter folder hides its siblings. Host metadata confirmed both workspaces
have open chats. The existing focus derived from expanded project rows, not open chat panes.

The fix gives a folder's projects with an open chat pane priority over unrelated expanded rows.
Both main and right-side pane layouts count; hidden workspace placements do not. A folder with
two chat projects keeps all projects visible rather than choosing arbitrarily. Existing manual
folder focus remains authoritative. The one independent review found that manually closing a
chat project would immediately restore automatic focus; the followup suppresses automatic focus
until a project is reopened.

Nine focused folder-focus/reveal tests and desktop typecheck passed. The two priority regressions
and the manual-close regression failed before their fixes. A controlled development-only pane
fixture verified the rendered Doa SAS sidebar hides its sibling project independently, a real
collapse click restores the sibling, and reopening restores focus. This is fixture-backed UI
verification, not a live agent test: no agent or provider request was started.

The fixture was deleted and sidebar/workspace data restored. Before/after SHA-256 both equal
`eb257f9ead71551c5283a10245db09e8fb5f3cd04ba255f07607a9556833a3db`.
Private screenshots and restore proof remain in `~/.organon/sidebar-focus-evidence/`. The dev app
was stopped. Installed-app verification and a restart with the owner's two projects remain pending.

### Live chat focus followup · 2026-12-04

The owner's screenshot after installing [#226](https://github.com/viko-nexus/organon/pull/226)
showed the Doa SAS focus still missing. The prior fixture had omitted the owner's many historical
chat panes. Read-only host metadata showed 17 Doa SAS projects with open historical session rows;
School and Organon had active runtime bindings, while the sampled historical project had none.
The previous implementation counted every persisted chat pane, making the folder ambiguous.

The followup matches pane session IDs to the existing terminal-agent binding cache and only uses
non-idle lifecycle states from the shared `agentRunState` helper. No new requests or polling were
added. The one independent review caught restart-paused bindings carrying `Stop`; their regression
failed before the lifecycle filter and then passed. Working, starting and permission-waiting chats
count; historical, paused, completed and failed turns do not compete for automatic focus.

Ten focused helper/cache tests passed. A metadata-only replay of the owner's actual open sessions
and current bindings selected `sekolah-perizinan` under Doa SAS and `organon` under Viko Nexus.
A real dev sidebar with a working fixture plus historical/paused sibling panes showed only the
working project; ending its binding restored siblings. These are metadata replay and controlled
UI checks, not proof of the installed sidebar.

All fixtures/cache entries were removed. Before/after sidebar/workspace SHA-256 both equal
`a5fa7d70b2b979dba604f72831fcf865237dec9a3ec0c2be1e19ee8dd56cfc96`.
No real chats were closed, moved, or read; only identity/lifecycle metadata was inspected. The dev
app was stopped. Installed-app verification must use the owner's existing two-project layout.

## Historical verification limits

- How each new-chat entry point picks its agent today (composer, New Workspace, CLI).
- Whether a 9Router family alias (`codex`, `claude`) already falls back inside 9Router.
