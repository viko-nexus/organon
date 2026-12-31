# Phase 14 · Owner review findings, 2026-12-01

The owner's original findings were addressed in [the UI fixes](https://github.com/viko-nexus/organon/pull/181)
and follow-ups, through [the idle-agent check](https://github.com/viko-nexus/organon/pull/187).
The live cache-guard check remains open. Decision for item 1:
[D-83](../product/decisions.md).

**Remaining acceptance:** verify the installed cache-guard behavior here (also referenced by
[phase 9](phase-09-token-methodology.md)). Left open 2026-12-31: no record of a live run. Provider-by-provider
resume is closed: Claude and OpenCode passed by 2026-12-17, Codex on 2026-12-24 and Antigravity
on 2026-12-30, all in [phase 20](phase-20-rust-agent-runtime.md#how).

## Findings

| # | Area | Finding | Status |
|---|---|---|---|
| 1 | Workspaces | New workspaces open as a git worktree in `~/.organon/worktrees`; the owner wants the project folder (Local). | Fixed, see below |
| 2 | Sidebar | Opening a folder that is already a project says "Project imported" and shows nothing (case: perizinan-bekasi). No way to refresh the project list now. | Fixed |
| 3 | Mail, Messages | The address bar of a link tab is read-only: the URL cannot be copied or edited. | Fixed |
| 4 | Sidebar | A collapsed project or folder hides whether an agent inside is working, waiting or done. | Fixed |
| 5 | Files tab | Names are 12px and "modified" is a dark amber, unlike VS Code's explorer. | Fixed |
| 5b | Sidebar | PROJECTS "Sort by" has no Name order (added to this build on 2026-12-01). | Fixed |
| 6 | Chat | A chat that hits its usage limit stops; switch provider (Claude, Codex, 9Router, Antigravity) with a local transcript handoff, and a "copy summary" button for terminal agents. Owner decision 2026-12-01: the composer picker becomes the provider + model picker, a switch continues the same chat, the presets bar is hidden by default. | Fixed |
| 7 | Chat | "Continue in a new chat" uses the same local handoff, then the phase 9 cache guard. | Fixed (owner chose both buttons, 2026-12-02) |
| 8 | Memory | Label each webview in `resources.jsonl`. | Fixed |
| 9 | Memory | Sleep hidden webviews after 10 minutes, with an "Always on" option. | Fixed |
| 10 | Memory | Sleep idle chat agents after 30 minutes, after resume is checked per provider. | Already in place, no change |
| 11 | MCP | MCP servers per project. | Done 2026-12-01 by another session (global: playwright, rea) |

## What changed (items 1 to 5)

1. A new draft always starts on Local; Worktree is a choice for that draft only, and the
   remembered default (`checkout` in `v2-workspace-create-defaults`) is gone.
2. `project.create` and the import flow already returned `created: false` for a folder that is a
   project (both hosts: TypeScript `persistExistingFolder`, Rust `project_create.rs`). The desktop
   now reads it on every Open project path (PROJECTS header menu, Add project menu, File > Open
   Project, command palette, project picker): it says "already in Organon", unhides the project,
   opens the folders that hold it, clears the sidebar filter, scrolls to its row and flashes it
   for 3 s. The PROJECTS header has a Refresh button that refetches every host's project list at
   once (it refreshes every 30 s otherwise).
3. Idle, the bar shows title and address as before. A click turns it into a field with the full
   URL selected; Enter loads, Esc cancels. The laptop panel keeps its always-editable field.
4. A collapsed project row, a collapsed project in the icon rail, and a collapsed folder show
   the most urgent agent status of the workspaces inside (needs input, failed, working,
   review), drawn as a workspace row draws it. Nothing extra when expanded.
5. Git tints use VS Code's `gitDecoration.*` defaults from
   [extensions/git/package.json](https://github.com/microsoft/vscode/blob/402dec23e446728dc448fb49ed93c542a4b4edae/extensions/git/package.json),
   Dark+ and Light+, switched by the app theme. VS Code's "added" is `#81b88b` on dark, not
   `#73C991` (that is untracked and renamed); the source value was used. Files tab text is 13px.

5b. Sort by gains Name: projects A-Z ignoring case with numbers in natural order
   (`perizinan-2` before `perizinan-10`), workspaces inside them the same way; folders sort A-Z
   with natural numbers in every mode, sub-folders before projects as before. Dragging a project
   is off while sorted by name.

Review (one round, independent reviewer) found one real problem: the reveal effect re-ran on
every render, re-scrolling and undoing collapses during the flash. Fixed; status dots also gave
way to `:focus` after a mouse click and now only to `:focus-visible` or an open menu.

## Worktree audit (item 1)

The six worktrees under `~/.organon/worktrees` on 2026-12-01, none deleted (the owner decides):

| Worktree | Branch | Uncommitted | Unpushed | Size |
|---|---|---|---|---|
| chronicle-labs/kemaren-rilis-prod-sprint-a7ffeb39 | audit-prod-sprints-21-23-a7ffeb39 | 1 (`utilities/access/.gitignore`) | 0, no upstream | 529 MB |
| chronicle-labs/kirim-link-timeline-epic-64f9d789 | epic-timeline-blockers-64f9d789 | 5 (2 scripts, sprint-21..23) | 0, no upstream | 550 MB |
| chronicle-labs/kirim-total-data-user-e4512084 | signup-users-nov-2026-e4512084 | 2 (`chronicle/mcp/dist`, `node_modules`) | 0, no upstream | 527 MB |
| chronicle-labs/kpi-cek-cron-fe1826bd | fix/dev-kpi-on-time-ready-for-release | 0 | 0 | 527 MB |
| chronicle-labs/release-notes-b9752a78 | dynamic-release-notes-b9752a78 | 7 (README, RUNBOOK, scripts, sprint-21..23) | 0, no upstream | 527 MB |
| perizinan-bandung/update-2-contoh-design-25898adb | update-sample-designs-25898adb | 1 (`check3.mjs`) | 0, no upstream | 2.5 MB |

"0, no upstream" means no commit that is not already on a remote.

## Scenarios run (E2E on the dev app over CDP, 2026-12-01)

| Item | Scenario | Result |
|---|---|---|
| 1 | Open New Workspace with a stored `checkout: "worktree"`; the pill shows Local | Pass |
| 2 | Import a fixture folder twice through `importFolderFirst` and the dev host: first `created: true`, second `created: false`, same id, 6 → 7 projects (no duplicate) | Pass |
| 2 | Refresh button shows the new project; collapse its folders, then highlight: folders open, row ringed and on screen, ring gone after 3 s | Pass |
| 3 | Mail link tab: idle shows "Example Domain \| example.com"; click selects the whole URL (0..20); typed URL + Enter loads example.org; typed text + Esc keeps example.org | Pass |
| 4 | Workspace marked unread: collapsed project shows `review`; expanded shows none; collapsed folder shows `review` | Pass |
| 5b | Sort by → Name: doa-sas lists perizinan-demo before siprodev-demo; back to Manual order restores the original order | Pass |
| 5 | Files tab rows: modified `#e2c08d`, untracked `#73c991`, ignored `#8c8c8c`, 13px; with the light class `#895503`, `#007100`, `#8e8e90` | Pass |

Not run: the native folder dialog (macOS UI scripting is not allowed here), so the toast text of
item 2 was not seen on screen; the "working" spinner of item 4 (no live agent in the dev app);
hiding a project before re-adding it (covered by `sidebarMutations.test.ts`).

Data: the fixture project was removed and purged (6 projects, 0 deleted, as before), its folder
rows deleted from the dev `local.db`, the unread mark cleared and the folders reopened. Three
dev-profile localStorage keys still name the purged fixture ids.

## Item 6: provider switch (2026-12-02)

What changed:

- The top presets bar is hidden by default. A profile that already stored the setting keeps it,
  so the owner's own profile may need View > Toggle Scripts Bar once.
- Picking another provider in the composer picker no longer asks to fork into a new tab. The
  same pane moves to the new provider; its first prompt carries the local transcript handoff
  (user and agent messages, the last 36,000 characters) as a hidden part under a short visible
  note, and prompts still queued in the old chat follow it. A "Continued from the Claude chat"
  bar opens the earlier conversation read-only (up to 10 earlier chats per pane).
- The picker pill names the provider first ("Claude · Default (recommended)").
- At a usage limit that arrives while a chat is open, the chat moves by itself to the next
  provider in the order (Claude, Codex, 9Router, Antigravity by default), skipping providers that
  are not set up or whose every login is at its limit; it never wraps back. Settings > Behavior
  turns it off and reorders the providers.
- Codex states its limit as a reply and then fails the turn with "Internal error"; the chat
  runtime now counts that as a usage limit too. Hidden prompt parts are kept out of chat titles.
- Continue with agent (terminal agents) gains Copy summary: the same handoff prompt, copied.

Review (one round): queued prompts were lost on a switch, the automatic switch could fire twice,
and a purged earlier chat showed nothing. All fixed.

Scenarios run (dev app over CDP, real Claude and Codex logins, 2026-12-02):

| Scenario | Result |
|---|---|
| Profile without a stored presets bar setting: the bar is hidden | Pass |
| Picker pill reads "Claude · Default (recommended) · Xhigh" | Pass |
| Chat with history, switch to Codex in the picker: same pane, no dialog, bar "Continued from the Claude chat", only the note is visible, Codex answers | Pass |
| Show earlier messages lists the Claude conversation read-only | Pass |
| Pane data survives a reload (still Codex, bar still there) | Pass |
| Codex at its real usage limit: the chat moves by itself to 9Router with "Codex reached its usage limit, so this chat continues here." | Pass |
| Session titles after a switch carry no hidden text | Pass |

Open points:

- From a 9Router chat the picker shows 9Router, not plain Claude: both are the Claude agent, and
  the picker lists one entry per agent. Switching between them needs a picker per config.
  Closed 2026-12-31: the [phase 17](phase-17-chat-provider-dropdown.md#installed-ui-follow-up--2026-12-13)
  dropdown lists native logins and each 9Router entry apart
  ([#228](https://github.com/viko-nexus/organon/pull/228), [#306](https://github.com/viko-nexus/organon/pull/306)).
- In this dev setup 9Router refused the Claude default model (claude-opus-5-5); "Change model"
  recovers. An automatic switch to 9Router starts on the default model.
- Codex's quota reads `token_expired` on this host, so Codex is not known to be out of quota in
  advance; the chain finds out when Codex refuses.
- After a dev restart a closed Codex chat was once reopened as an extra tab; the cause is not
  established (chat recovery after restart), not seen in the installed app yet.
- Copy summary was not run end to end (it needs a terminal agent session).

## Item 7: local handoff and cache guard (2026-12-02)

The owner chose to keep both (2026-12-02): "Continue in a new chat" still has the agent write a
summary (one model call), and a second button "Continue without a summary" starts the new chat
from this chat's own messages (the last 36,000 characters), with no model call. On a large chat
the start of the conversation can be cut, and the new chat reads more text than a summary.

Cache guard: Claude Code writes its prompt cache with a 1-hour lifetime (owner's transcripts,
last 2 days to 2026-12-02: 70.7M tokens of 1-hour cache writes, none of 5-minute). A Claude chat
of 100k tokens or more, idle since its last turn, shows a notice in the last 10 minutes of that
hour: the next message after expiry re-reads the context at full price. It offers Compact now and
Continue without a summary, and can be dismissed. Not shown for 9Router or other agents, whose
cache lifetime is not known.

Review (one round): the notice could send /compact twice or open two chats, the 30-second clock
ran for every idle Claude chat, and the notice could show while the chat was held. All fixed.

Checks: unit tests (cacheGuard), chat session suites 558/558, `tsc` clean, `check:i18n` clean.
Not run live: the dev-app E2E of both buttons was stopped (the Mac was under heavy load and
restarted), and the cache guard needs a 100k-token chat idle for 50 minutes.

## Item 8: label each web page process (2026-12-02)

Each webview renderer in `~/.organon/resources.jsonl` now carries a `label` such as
`messages · web.whatsapp.com` or `link · example.com`: the feature comes from its session's
storage folder (Messages, link tabs and the laptop panel, browser panes), the site from its URL.
Only the host is logged; a local file or data URL logs its scheme. Settings > Usage > Resources
lists the web pages with their memory, heaviest first.

Review (one round): the snapshot normalizer dropped the list (the page would never have shown
it), a page without a host logged its whole URL, and two rows could share a React key. Fixed.
Checked live after install: the journal lines carry the labels.

## Item 9: sleep hidden web pages (2026-12-02)

Web pages out of sight for 10 minutes unload and reload when shown: workspace browser panes
(through the existing hidden-pane eviction, whose idle limit was infinite), link tabs opened from
Mail and Messages, and browser tabs in the laptop panel. Browser panes that play audio, hold
unsaved input, are in use by an agent or are incognito stay loaded. Settings > Behavior > Keep
hidden pages loaded turns it off ("Always on"). Messages services already sleep on their own
(Saver mode, 5 minutes by default) and keep their own setting; Mail has no web page.

Review (one round): a page could unload as soon as it hid (its clock started from an old tick),
and a slept link or laptop tab reopened on the first link instead of the page shown. Fixed.
Known limit: link and laptop tabs have no audio or unsaved-input check (browser panes do); a
slept tab loses its back and forward history. Not run live (unit test, typecheck).

## Item 10: sleep idle chat agents (2026-12-02)

Already in place before this round; no code was changed.

- The chat runtime stops the agent of an open chat that is resting (idle, nothing queued, no
  background task) and that no chat pane shows, after 10 minutes, shorter than the 30 the item
  asked for. The chat stays open; when its pane is shown again it starts the agent again on the
  same agent session (`createUnwatchedAgentReaper` in
  `app/packages/chat-runtime/src/sessions/unwatchedAgents/unwatchedAgents.ts`, swept every
  minute by `scheduleUnwatchedAgentStop` in `app/packages/host-service/src/app.ts`).
- A chat in a background tab, or in another workspace, counts as not shown: chat panes are not
  kept mounted when their tab is hidden.
- Live evidence: the installed host's log (`~/.organon/host/<org>/host-service.log`) has 62 lines
  "stopped 1 unwatched chat agent(s)" on 2026-12-02.
- Stopping the agent of a chat that is on screen was not added: an open pane restarts a stopped
  agent at once (AcpChatPane recovery), so it would save nothing without a change to that path.
- Not verified per provider in this round: resuming each provider's agent session after a stop.
  The restart path is the same for every agent (it resumes by the stored agent session id).
- Since 2026-12-30 ([D-128](../product/decisions.md#d-128--2026-12-30--chat-v3-retires-chats-never-go-to-node))
  the Rust host does this, with the same 10 minutes
  ([stopped.rs L19](https://github.com/viko-nexus/organon/blob/744c045feb/app-rs/crates/host/src/native_chat/stopped.rs#L19),
  [L77](https://github.com/viko-nexus/organon/blob/744c045feb/app-rs/crates/host/src/native_chat/stopped.rs#L77)). The Node files named above are deleted.

## Follow-up: Sort by Name mixes folders and projects (2026-12-02)

After the install the owner found a folder made with New Folder (`perizinan-semarang`) listed with
the folders, above the `perizinan-*` projects. That matched the agreed VS Code order (folders
first), but the owner chose one mixed A-Z order instead. By Name, folders and projects now sort
together at each level (a folder first on a tie), and the ⌘1-9 shortcuts follow the same order.

## Follow-up: presets bar, Providers page, mail sign-in (2026-12-02)

After the 14:34 install the owner found three things.

- **The presets bar still showed.** Item 6 made it hidden by default, but a profile that had stored
  `showPresetsBar: true` kept it. The stored field is now `presetsBarShown` (default false), so the
  old value is ignored once; the bar can still be turned on from its menu.
- **Where the provider switch lives.** The owner chose a new Settings page, Providers (D-84): the
  "Switch provider at a usage limit" setting moved there from General, with the account controls of
  each provider (add, switch sign-in, remove, make default, 9Router sign-in and server). The Usage
  page now only shows usage and links each provider to Providers.
- **Mail showed "No saved password".** Not a lost password: the keychain item "Organon Safe
  Storage" is unchanged since 2026-11-21. macOS asks again for the keychain after an install (the
  build is signed with our own certificate, which has no Apple team id; why the permission does
  not carry over is not verified), and the 14:35 prompt was not answered: the app started about
  5½ minutes later without keychain access, so mail could not decrypt its passwords. The 02:17
  install showed the same gap. Fix in the install routine, not the app: the installer now waits
  until the owner is at the Mac and shows a notification before it restarts Organon.

## Follow-up: the Mac slept while Organon started (2026-12-02)

With "Keep the screen on" on, the owner still saw the Mac sleep. The power log has one idle sleep
since the morning: the display turned off at 14:39:59 and the Mac slept at 14:40:21, while
Organon was starting after the 14:34 install. Its startup waited about 5½ minutes (local API at
14:40:22), and "Keep the screen on" and "Keep awake on power" were only switched on after that
wait, so nothing held the Mac awake meanwhile. Since then Organon holds its
`NoDisplaySleepAssertion` and the log shows no idle sleep. Both are now switched on right after
the app's settings load, before any step that can wait. The installer also keeps the Mac awake
(`caffeinate`) from the moment it quits Organon until the new app answers.

## Follow-up: unreadable HTML mail body (2026-12-04)

**MAIL-1 · P2 · Fixed and installed; owner accepted, 2026-12-04.** The owner
reported almost-white text on a white email body. The processor retained descendant HTML and
sender stylesheets but reconstructed a bare body, dropping the sender's body class, inline colors
and legacy attributes. A synthetic dark-body message reproduced the same contrast failure.

The [source fix](https://github.com/viko-nexus/organon/commit/2540fc7f4) preserves the already-sanitized
body element. Light default colors use zero-specificity selectors and do not override native
`bgcolor`/`text` attributes. Sender stylesheet priority stays intact. CSP, disabled scripts, remote
image consent and the sandbox are unchanged. Mail reader and quoted-message preview both consume
the same helper.

- Two initial regression assertions failed before the body-preservation fix.
- One independent review found that promoting legacy colors to inline CSS would override sender
  stylesheets. A third regression failed on that case; the conversion was removed before commit.
  No second review round is claimed.
- Seven focused tests passed with 25 assertions; desktop typecheck and Biome passed. The sanitizer
  test's external iframe URL was replaced with `about:blank` to prevent a synthetic network load
  and Happy DOM teardown error; the final test log is clean.
- An Organon browser fixture rendered the exact old processor beside the new helper in sandboxed
  iframes. For inline-dark and legacy-background examples, light text `rgb(229, 231, 235)` changed
  from a white background `rgb(255, 255, 255)` to the sender's `rgb(23, 23, 23)`. Body-class CSS also
  retained the dark theme. A light email remained dark text `rgb(34, 34, 34)` on white. Eight frames
  loaded; measured colors and the visual before/after were captured in private local screenshots.
- No mailbox, message-read state, credentials or real message content was accessed. The fixture
  pane was closed, its server stopped, and exact original pane-layout restoration proved.

Private evidence remains local; no public screenshot URL exists. The reported real email's exact
HTML has not been inspected, so this does not prove every cause of its low contrast is resolved.
No email-fix build or installation is claimed. The earlier Files installer remains a separate
idle/owner-gated operation, not silently replaced by this task.

**Installed, 2026-12-04:** [#232](https://github.com/viko-nexus/organon/pull/232) merged as
[d5aac97e8](https://github.com/viko-nexus/organon/commit/d5aac97e864a5280c15587ee949b368fe15400da)
and was built, signed, privacy-scanned (404 files, no home paths) and installed as 2.0.9 after
the Files installer finished. The installer ended before writing its result; a read-only check then
found the installed bundle hash equal to the candidate, a valid signature, and HTTP 200 from the
local API and host. No reinstall; the previous bundle is kept for rollback.

- [x] Owner confirmed with a screenshot of the installed app that a real email now reads clearly:
  text, table and links visible, 2026-12-04. It was a different message than the original
  invitation, so the exact original message and every sender format remain unverified.

## Follow-up: MAIL-1 reopened, dark-mode CSS in the mail frame (2026-12-06)

**MAIL-1b · P2 · Fixed and installed 2026-12-09.** After #232 the owner opened the original Google
Calendar invitation in the installed app: guest names and the reply buttons were still near-white on
the white page. Inside an iframe, `prefers-color-scheme` follows the `color-scheme` of the `<iframe>`
element in the parent page, not the mail document's own `html { color-scheme: light }`. The app is
dark, so the mail's `@media (prefers-color-scheme: dark)` rules applied. A fixture in Organon's own
browser pane measured text `rgb(232, 234, 237)` in a frame without the fix and `rgb(0, 0, 0)` with
`color-scheme: light` on the frame; the fixture pane was closed, its server stopped and the original
layout restored exactly. [#240](https://github.com/viko-nexus/organon/pull/240) sets
`color-scheme: light` on the mail frame. CSP, sandbox and sanitizing are unchanged.

Installed 2026-12-09 18:35: the installer checked the bundle hash (`030d23da…`), the signature, the
local API and host projects (`~/.organon/install-240/result.json`). The owner reports that most mails
now read well; one mail was unreadable before the install and was deleted, so its cause is not known.
If another mail shows light text on white, keep it and report it.

## Follow-up: small text in one Messages account (2026-12-06)

**MSG-1 · P3 · Fixed, installed and owner-confirmed, 2026-12-06.** The owner reported that one WhatsApp account in
Messages showed smaller text than the other accounts. That account's partition had saved
`web.whatsapp.com` at zoom level −2 (about 69%) in its Chromium preferences, while the app window and
the other Messages partitions were at 0. A Messages partition keeps a zoom per site, so a page that
missed an app zoom change keeps loading at the old zoom. How the −2 was set is not proven.

[#235](https://github.com/viko-nexus/organon/pull/235) makes every Messages page take its host window's
zoom when it navigates, so the stale value is replaced on the next load. No user data was edited by
hand. Two new tests failed before the change; the Messages main tests pass.

**Installed, 2026-12-06:** #235 merged as
[8f59353e8](https://github.com/viko-nexus/organon/commit/8f59353e87ec5ee4b4d46d169387f4d6da84c887), then built,
signed, privacy-scanned (404 files, no home paths) and installed as 2.0.9. The installed bundle hash
matched the candidate, the signature was valid, and the local API and host answered HTTP 200. After the
restart, the account's saved `web.whatsapp.com` zoom was gone (default zoom), the same as the other
WhatsApp accounts. The owner then confirmed the account shows normal-size text, 2026-12-06.
