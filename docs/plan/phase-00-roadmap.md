# Roadmap

Organon is for our own use. Each phase must leave a working app, and it is built and installed as
one package (D-129). A merged or installed build is not the same as live acceptance. Moved work is
tracked in its destination phase.

How to read this page:

- A top-level box is a phase: `[x]` done, moved, superseded or archived; `[ ]` still open.
- The boxes under a phase are its steps, or the live checks still open.
- The phase file, linked from each title, has the details and evidence. One home per item:
  [D-100](../product/decisions.md#d-100--2026-12-12--one-active-home-for-each-roadmap-item).

Since install-688 (2026-12-31, phase 13) the Rust host in `app-rs/` runs alone: host-service is
retired (D-130) and every chat runs in Rust (D-128).

## Active

- [ ] **34 · [Bug follow-ups from phases 32 and 33](phase-34-bug-follow-ups.md)** — started 2027-01-02, bugs only.
  - [x] 34-1 Toast covers the New Workspace buttons ([#758](https://github.com/viko-nexus/organon/pull/758))
  - [x] 34-2 Hosts page says "No hosts yet." ([#759](https://github.com/viko-nexus/organon/pull/759))
  - [x] 34-3 `plugins.test.ts` fails on main ([#760](https://github.com/viko-nexus/organon/pull/760))
  - [x] 34-4 `health.check` answered outside Rust after reopen ([#757](https://github.com/viko-nexus/organon/pull/757))
  - [x] 34-5 Old chat ID empty after a resume ([#761](https://github.com/viko-nexus/organon/pull/761))
  - [x] 34-6 Stale terminal-host comment ([#758](https://github.com/viko-nexus/organon/pull/758))
  - [x] E2E in the dev app: 6/6 PASS (2027-01-02)
  - [ ] Install
- [ ] **31 · [Codex through `codex app-server`](phase-31-rust-codex.md)** — planned (D-132), after
      the Codex quota returns on 2027-01-21.

## Built, live checks open

Built and installed; what stays open are checks with real accounts or devices.

- [ ] **03 · [Remote access](phase-03-remote-access.md)** — built 2026-11-18 ([#8](https://github.com/viko-nexus/organon/pull/8)).
  - [ ] A Screen Sharing session from a second device
- [ ] **14 · [Owner review findings, 2026-12-01](phase-14-owner-review-2026-12-01.md)** — all
      findings fixed; provider resume done in phase 20.
  - [ ] The cache guard seen live
- [ ] **15 · [Self-learning memory, after Hermes Agent](phase-15-self-learning-memory.md)** — stage 1,
      the quota pre-check and the in-chat revision installed ([#305](https://github.com/viko-nexus/organon/pull/305), [#306](https://github.com/viko-nexus/organon/pull/306)); review and
      injection run in the Rust host.
  - [ ] Fresh-chat recall with real Claude, Codex and Antigravity
- [ ] **17 · [Chat provider dropdown and active provider identity](phase-17-chat-provider-dropdown.md)** —
      [#228](https://github.com/viko-nexus/organon/pull/228), [#306](https://github.com/viko-nexus/organon/pull/306); the dropdown is in `chat-ui` since phase 23.
  - [ ] A move to a Claude model on 9Router
  - [ ] A rejected move
- [ ] **19 · [Agents and provider fallback the OpenBot way](phase-19-openbot-agents-and-fallback.md)** —
      agent store, Providers and Agents pages, backup models ([#274](https://github.com/viko-nexus/organon/pull/274)), skill store ([#376](https://github.com/viko-nexus/organon/pull/376)),
      skills dialog ([#378](https://github.com/viko-nexus/organon/pull/378)), versions ([#380](https://github.com/viko-nexus/organon/pull/380)), learned skills ([#381](https://github.com/viko-nexus/organon/pull/381)) and account pools
      ([#383](https://github.com/viko-nexus/organon/pull/383)) installed.
  - [ ] A skill used by Claude, Codex and Antigravity in the installed app
  - [ ] A pool move between two real accounts
- [ ] **20 · [The agent runtime moves to the Rust host](phase-20-rust-agent-runtime.md)** — D-95,
      D-128: every chat runs in Rust; Node's chat runtime deleted in 7-r7 ([#673](https://github.com/viko-nexus/organon/pull/673), install-674),
      the hand-off code in 7-r8 ([#677](https://github.com/viko-nexus/organon/pull/677)–[#679](https://github.com/viko-nexus/organon/pull/679), install-680). Pi and Gemini CLI run only in a
      terminal (D-107).
  - [ ] Real Codex move and way back (Codex quota until 2027-01-21)
  - [ ] An OpenCode chat (`opencode` is not on this Mac's `PATH`)
  - [ ] CLI `sessions create`
  - [ ] CLI `sessions resume`
  - [ ] An import from history
  - [ ] The changes card and Undo
  - [ ] A memory review
  - [ ] The sidebar status
  - [ ] Notifications

## Deferred or blocked

- [ ] **05 · [Servers monitor](phase-05-servers-monitor.md)** — MVP, containers and alerts built
      2026-11-21 to 11-22 in Electron main.
  - [ ] Step 3: security checks and actions (not started)
- [ ] **11 · [Selling Organon](phase-11-commercial-release.md)** — deferred proposal; no go decision.
- [ ] **21 · [Team chat: an orchestrator agent hands work to other agents](phase-21-team-chat.md)** —
      approved 2026-12-12 (D-97); not started. A revised plan is in [#309](https://github.com/viko-nexus/organon/pull/309), not merged.
  - [ ] The owner's three answers

## Done, archived, or superseded

Newest first.

- [x] **33 · [v1 command terminals to the Rust host](phase-33-v1-terminals-to-rust.md)** — done 2027-01-02, install-754 (D-138, D-139).
  - [x] 33-1 Rust command sessions ([#746](https://github.com/viko-nexus/organon/pull/746))
  - [x] 33-2 `<CommandTerminal>` on the Rust host ([#750](https://github.com/viko-nexus/organon/pull/750))
  - [x] 33-3 Stop leftover v1 daemons at boot ([#745](https://github.com/viko-nexus/organon/pull/745))
  - [x] 33-4 Delete the v1 terminal host ([#751](https://github.com/viko-nexus/organon/pull/751))
  - [x] 33-5 Drop `node-pty`, `@xterm/headless`, `tree-kill` ([#752](https://github.com/viko-nexus/organon/pull/752))
  - [x] 33-6 `stop-pty-daemons` in Rust ([#748](https://github.com/viko-nexus/organon/pull/748))
  - [x] 33-7 Remove the Node pty daemon source ([#747](https://github.com/viko-nexus/organon/pull/747))
  - [x] E2E in the dev app: 9/9 PASS (2027-01-02)
  - [x] Bug: chat.db growth from resume copies fixed, cleanup at install ([#753](https://github.com/viko-nexus/organon/pull/753), D-139)
  - [x] Install: install-754, chat.db 10.14 GB to 4.26 GB ([#754](https://github.com/viko-nexus/organon/pull/754))
- [x] **32 · [Follow-ups from phases 28 to 30](phase-32-follow-ups.md)** — done 2027-01-02 (D-137).
  - [x] 32-1 DB file permissions 0600 ([#735](https://github.com/viko-nexus/organon/pull/735))
  - [x] 32-2 `organon start` from the packaged app ([#737](https://github.com/viko-nexus/organon/pull/737))
  - [x] 32-3 Pty daemon polish ([#739](https://github.com/viko-nexus/organon/pull/739))
  - [x] 32-4 Host small fixes ([#740](https://github.com/viko-nexus/organon/pull/740))
  - [x] 32-5 Hard rules 1 and 2 sweep ([#736](https://github.com/viko-nexus/organon/pull/736))
  - [x] 32-6 Desktop UI fixes ([#738](https://github.com/viko-nexus/organon/pull/738))
  - [x] 32-7 Dev, CI and test upkeep ([#741](https://github.com/viko-nexus/organon/pull/741))
  - [x] E2E in the dev app: 8 of 8 cases PASS on `4e081ad3c4`
  - [x] Installed as install-742 (merge `599688b2f5`): `host.db`/`chat.db` now 0600 on the owner's Mac; 227 Rust calls, 0 fallback
- [x] **30 · [The `organon` CLI in Rust](phase-30-rust-cli.md)** — done 2027-01-02 (D-135, D-136).
      Cloud-only commands and self-update are dropped; the CLI ships only with the app.
  - [x] 30-1 Drop dead cloud commands and self-update from the TS CLI ([#721](https://github.com/viko-nexus/organon/pull/721))
  - [x] 30-2 Golden fixtures of the TS CLI ([#723](https://github.com/viko-nexus/organon/pull/723))
  - [x] 30-3 Rust crates `organon-cli` and the shared host client ([#720](https://github.com/viko-nexus/organon/pull/720))
  - [x] 30-4 `status`, `start`, `stop` ([#722](https://github.com/viko-nexus/organon/pull/722))
  - [x] 30-5 Host read commands ([#724](https://github.com/viko-nexus/organon/pull/724))
  - [x] 30-6 Host mutations ([#726](https://github.com/viko-nexus/organon/pull/726))
  - [x] 30-7 Local-api commands ([#727](https://github.com/viko-nexus/organon/pull/727))
  - [x] 30-8 Settings, scripts, config, completion ([#729](https://github.com/viko-nexus/organon/pull/729))
  - [x] 30-9 Terminal attach, `browser cdp` proxy ([#728](https://github.com/viko-nexus/organon/pull/728))
  - [x] 30-10 Plugins: authoring in Rust, machine commands through the desktop, D-136 ([#730](https://github.com/viko-nexus/organon/pull/730))
  - [x] 30-11 Switch the bundle to the Rust binary, remove `@organon/cli` ([#731](https://github.com/viko-nexus/organon/pull/731))
  - [x] E2E in the dev app: 8 of 8 cases PASS on `2b002da9a2`
  - [x] Installed as install-732 (merge `ecab4663e2`): the bundled `organon` is the Rust binary (2.0.9); 121 Rust calls, 0 fallback
- [x] **29 · [Electron main logic in the Rust host](phase-29-rust-main-logic.md)** — done 2027-01-01 (D-134).
  - [x] 29-1 to 29-5: viewer-github, system detection, attachments, automations in the host ([#711](https://github.com/viko-nexus/organon/pull/711)–[#715](https://github.com/viko-nexus/organon/pull/715))
  - [x] Dev-app E2E PASS (real PR data unverified)
  - [x] Installed as install-716 (merge `78dd2b486e`): 140 Rust calls, 0 fallback; the owner's 4 automations and 56 runs moved to `host.db`
- [x] **28 · [The pty daemon in Rust](phase-28-rust-pty-daemon.md)** — done 2027-01-01 (D-133).
  - [x] The host starts a Rust pty daemon from its own binary; no Node daemon ([#704](https://github.com/viko-nexus/organon/pull/704)–[#708](https://github.com/viko-nexus/organon/pull/708))
  - [x] Dev-app E2E 10/10 PASS
  - [x] Installed as install-708
- [x] **27 · [Repo cleanup: remove dead code and stale docs](phase-27-repo-cleanup.md)** — done 2026-12-31.
  - [x] Upstream docs, host-service down to a types package, hidden cloud-only settings, third-party plugins ([#697](https://github.com/viko-nexus/organon/pull/697)–[#700](https://github.com/viko-nexus/organon/pull/700))
  - [x] Dev-app E2E 8/9 (the Organon Anywhere button never renders; predates the phase)
  - [x] Installed as install-700 (merge `57d5f79f0a`): 117 Rust calls, 0 fallback
- [x] **26 · [Follow-up bugs from phases 13, 24 and 25](phase-26-follow-up-bugs.md)** — done 2026-12-27.
  - [x] 26-1 launch prompt on a fresh restart ([#640](https://github.com/viko-nexus/organon/pull/640))
  - [x] 26-2, 26-3 not reproduced, closed with E2E evidence
  - [x] 26-4 lost incognito tab F7 ([#641](https://github.com/viko-nexus/organon/pull/641))
  - [x] 26-5a Keychain test seam ([#638](https://github.com/viko-nexus/organon/pull/638)), 26-5b browser-bridge tests ([#639](https://github.com/viko-nexus/organon/pull/639))
  - [x] Installed as install-641
- [x] **25 · [New Workspace uses the chat panel's provider list](phase-25-new-workspace-provider-list.md)** — done 2026-12-27 (D-126).
  - [x] 25-1 to 25-3 behind a flag ([#633](https://github.com/viko-nexus/organon/pull/633))
  - [x] 25-4 on by default, with the G1/G2 fix ([#634](https://github.com/viko-nexus/organon/pull/634))
  - [x] Installed as install-634
- [x] **24 · [Browser tabs over CDP](phase-24-browser-cdp-tabs.md)** — done 2026-12-26 (D-125).
  - [x] 24-1 to 24-3 tabs over a pane's CDP endpoint ([#629](https://github.com/viko-nexus/organon/pull/629)); dev-app E2E 11/11 with real Playwright
  - [x] 24-4 on by default, incognito close fix F6 ([#630](https://github.com/viko-nexus/organon/pull/630))
  - [x] Installed as install-630
- [x] **23 · [One shared chat module](phase-23-shared-chat-module.md)** — done 2026-12-26 (D-120, D-122).
  - [x] One composer, model picker and provider list, VS Code look on every chat ([#585](https://github.com/viko-nexus/organon/pull/585)–[#603](https://github.com/viko-nexus/organon/pull/603))
  - [x] 5c removed the old terminal input ([#605](https://github.com/viko-nexus/organon/pull/605))
  - [x] Installed as install-603
- [x] **22 · [Sidebar pages open as a resizable layer](phase-22-overlay-pages-layout.md)** — done 2026-12-24 (D-115).
  - [x] The six sidebar pages open as a layer ([#486](https://github.com/viko-nexus/organon/pull/486)–[#499](https://github.com/viko-nexus/organon/pull/499)); installed as install-499
  - [x] Step 9: chat pane keys under the drawer ([#503](https://github.com/viko-nexus/organon/pull/503)); installed as install-503; owner accepted
- [x] **18 · [One persistent Files view per local workspace](phase-18-single-files-view.md)** — accepted 2026-12-13 ([#304](https://github.com/viko-nexus/organon/pull/304)).
- [x] **16 · [One provider list](phase-16-one-provider-list.md)** — superseded 2026-12-12 by [17](phase-17-chat-provider-dropdown.md#acceptance) and [20.5](phase-20-rust-agent-runtime.md#how).
- [x] **13 · [Rust host: finish the port and retire host-service](phase-13-rust-host-cleanup.md)** — done 2026-12-31 (D-78, D-130).
  - [x] Waves 3 to 6 moved every host call to Rust
  - [x] Retirement R0 to R6 ([#682](https://github.com/viko-nexus/organon/pull/682)–[#688](https://github.com/viko-nexus/organon/pull/688), E2E fixes [#690](https://github.com/viko-nexus/organon/pull/690))
  - [x] Installed as install-688: no host-service process or file; `organon start` runs the Rust host
- [x] **12 · [Plain folders with files and chat](phase-12-plain-folder-workspaces.md)** — done 2026-11-26 ([#144](https://github.com/viko-nexus/organon/pull/144)–[#148](https://github.com/viko-nexus/organon/pull/148), D-77).
- [x] **10 · [OpenBot ideas](phase-10-openbot-ideas.md)** — archived 2026-12-12; adopted work lives in [15](phase-15-self-learning-memory.md), [19](phase-19-openbot-agents-and-fallback.md) and [21](phase-21-team-chat.md).
- [x] **09 · [Token methodology](phase-09-token-methodology.md)** — done 2026-12-29.
  - [x] Targets re-measured ([#643](https://github.com/viko-nexus/organon/pull/643))
  - [x] Usage splits sub-agent steps ([#644](https://github.com/viko-nexus/organon/pull/644), install-644)
  - [x] Output trimming dropped (D-127); live cache guard tracked in [14](phase-14-owner-review-2026-12-01.md#item-7-local-handoff-and-cache-guard-2026-12-02)
- [x] **08 · [Role prompts, version 2](phase-08-role-prompts-v2.md)** — archived 2026-12-12; defaults shipped in [#167](https://github.com/viko-nexus/organon/pull/167).
- [x] **07 · [Resource guard](phase-07-resource-guard.md)** — built 2026-11-22 ([#77](https://github.com/viko-nexus/organon/pull/77), D-47).
  - [ ] Whether it still pauses chat agents' tools under the Rust host (not verified)
- [x] **06 · [QA findings 2026-11-22](phase-06-qa-findings-2026-11-22.md)** — fixed in [#74](https://github.com/viko-nexus/organon/pull/74)–[#81](https://github.com/viko-nexus/organon/pull/81); F-14 fixed 2026-11-26.
- [x] **04 · [Role agents](phase-04-role-agents.md)** — archived 2026-12-12. Terminal roles shipped in [#9](https://github.com/viko-nexus/organon/pull/9);
      they became agents in [phase 20 step 6a](phase-20-rust-agent-runtime.md#how). The pipeline and board remain separate ideas.
- [x] **02 · [Local automations](phase-02-local-automations.md)** — done 2026-11-18 ([#4](https://github.com/viko-nexus/organon/pull/4)); moved to the Rust host in phase 29.
- [x] **01 · [Rename and disconnect](phase-01-rename-and-disconnect.md)** — done 2026-11-18 ([#1](https://github.com/viko-nexus/organon/pull/1)).
  - [x] Own name and identity; runs beside the official app; no request to any upstream server
  - [x] Project folders: sidebar groups by parent folder (D-16); importing a folder of repositories (D-17)
- [x] **00 · Repository and this roadmap** — done 2026-11-17.
  - [x] Repo [viko-nexus/organon](https://github.com/viko-nexus/organon), public since 2026-12-24 (D-113)
  - [x] Upstream `main` copied with full history (head `0f39bae`), code moved into `app/`
  - [x] `AGENTS.md`, `CLAUDE.md`, docs with the plan, decisions, naming and research

## Not planned

- A separate Rust rebuild app. Organon moves to Rust in place under [D-78](../product/decisions.md)
  and [D-95](../product/decisions.md); UI and shell stay React and Electron.
- Our own iPhone app. For a phone, use Claude Code Remote Control.
- Upstream cloud workspaces, pages, channels, billing, and leaderboard. Local Team Chat is phase 21.
- Selling or publishing Organon. If that ever changes, rename first (decision D-05). A plan for it,
  not decided, is [phase 11](phase-11-commercial-release.md).
