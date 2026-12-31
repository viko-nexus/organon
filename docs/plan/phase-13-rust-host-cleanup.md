# Phase 13 · Rust host: finish the port and retire the Node host-service

The [phase 20 plan](phase-20-rust-agent-runtime.md) is authoritative for chat and agent execution
(D-95). Since phase 20 (install-680) every chat runs in the Rust host, and since this phase
(install-688) the Rust host runs alone.

Status: **approved 2026-11-26** ("setuju semua, lanjut wave 3"), with the four open points below
as recommended ([D-78](../product/decisions.md)). Wave 3 survey done, and the owner
answered its two questions the same day ([host-port-plan.md](../app-rs/host-port-plan.md#wave-3-git-writes-projects-and-workspaces)).
Progress: 3-0, the bridge, done 2026-11-26 in [#151](https://github.com/viko-nexus/organon/pull/151); 3a, first part (project reads), done 2026-11-26 in [#152](https://github.com/viko-nexus/organon/pull/152). 3a, second part (worktree and branch reads), done 2026-11-26 in [#153](https://github.com/viko-nexus/organon/pull/153). 3a, third part (find by path, other tools' worktrees), done 2026-11-26 in [#154](https://github.com/viko-nexus/organon/pull/154). 3b (project settings), done 2026-11-27 in [#155](https://github.com/viko-nexus/organon/pull/155). 3c, first part (git index writes), done 2026-11-27 in [#156](https://github.com/viko-nexus/organon/pull/156). 3c, second part (commit), done 2026-11-27 in [#157](https://github.com/viko-nexus/organon/pull/157). 3d, first part (git's environment, push, fetch), done 2026-11-27 in [#158](https://github.com/viko-nexus/organon/pull/158). 3d, second part (branch checkout and rename), done 2026-11-27 in [#159](https://github.com/viko-nexus/organon/pull/159). 3e, first part (projects from a folder, git started in one), done 2026-11-27 in [#160](https://github.com/viko-nexus/organon/pull/160); `project.remove` moves after wave 4. 3e, second part (projects cloned or made from a template, and set up from another host), done 2026-11-27 in [#161](https://github.com/viko-nexus/organon/pull/161). 3e, third part (projects restored), done 2026-11-27 in [#169](https://github.com/viko-nexus/organon/pull/169); `project.purge` moves to wave 4c and `workspaceCreation.adopt` goes with the v1 migration.

**Done 2026-12-31:** host-service is retired. The retirement package R0 to R6 is merged ([#682](https://github.com/viko-nexus/organon/pull/682) to [#688](https://github.com/viko-nexus/organon/pull/688), E2E fixes [#690](https://github.com/viko-nexus/organon/pull/690)) and installed as install-688; the Rust host runs alone. The next-phase follow-ups are listed under the retirement package.

History: on 2026-12-30, after phase 20 (install-680), host-service retirement became one package, steps R0 to R6 in the [retirement package](#retirement-package-d-129-survey-2026-12-30), and Milestone B was dropped ([D-130](../product/decisions.md#d-130--2026-12-30--host-service-retires-in-one-install)). [D-80](../product/decisions.md#d-80--2026-11-27--telemetry-code-is-removed-in-three-steps)
records legacy Channels/Devs and Tasks removal ([#250](https://github.com/viko-nexus/organon/pull/250),
[#251](https://github.com/viko-nexus/organon/pull/251)). The earlier wave estimates are historical.

## Goal

The owner asked when Organon fully switches to Rust and the old code is cleaned up (2026-11-26,
after the Milestone A trial passed). This phase finishes moving host-service to the Rust host,
proves it in a second trial, then removes the Node host-service and its ported code.

## What "fully on Rust" means here

Not every line becomes Rust. The shape was set by D-56 and D-57:

- **Rust:** the host, which covers workspaces, git, files, terminals, the database, process
  control and the local API.
- **TypeScript, kept:**
  - the React + Vite UI;
  - the thin Electron shell, which holds windows, web views, the browser pane and extensions;
  - the ACP translators of Claude and Codex, Node programs that the Rust host starts. The agent
    runtime itself moves to Rust too (D-95, which replaces "`chat-runtime` stays TypeScript" here).

"Retired" means the Node host-service no longer runs. Only those translators stay Node
processes.

## Where it stands (checked 2026-11-26)

- **Milestone A passed** ([milestone-a.md](../app-rs/milestone-a.md#verdict-passed-2026-11-26)).
  - The front door answered 685 of 2,947 calls since its last start. The other 76.8% went to
    host-service.
  - Memory: the front door uses 12 MB, host-service 85 MB with a peak of 289 MB.
- **Port map** ([MAP.md](../../app-rs/MAP.md)): 19 of 35 rows done, 16 open.
  - Waves 0 and 1 are done, and so is wave 2 (2-0 to 2d, 2026-11-23 to 11-24).
  - Waves 3 to 6 are open.
- **Size:**
  - host-service has 85,399 lines of TypeScript in 537 files, tests left out.
  - `chat-runtime` has 14,535 lines.
  - The Rust host has 16,488 lines.
- **Who depends on host-service's TypeScript:** the desktop imports `@organon/host-service` in 64
  files, mostly for the tRPC router's types. The CLI and `workspace-client` depend on it too.

## Steps

The steps and wave sections below are the record of the port, with dates. Every
`ORGANON_NEXT_*` flag they name, apart from `HOST_PORT`, `NODE` and `NODE_MODULES`, and every off
file (`next-front-door-off`, `next-terminals-off`, `next-host-only`) is gone since R4 and R5
([#687](https://github.com/viko-nexus/organon/pull/687), [#686](https://github.com/viko-nexus/organon/pull/686)). Text there that says "behind a flag", "off" or "still in Node" gives the
state on its date.

Each wave follows the [host-port-plan](../app-rs/host-port-plan.md) rules:
- record the original, then replay against Rust;
- `Answer::Original` on anything not yet proved;
- a report to the owner and the owner's go-ahead before the next wave (D-58);
- one heavy build at a time.

1. **Wave 3: git writes and workspaces.** `git` writes, `workspaceCreation`, `workspaceCleanup`,
   `project`, `workspaces` writes, `workspace.delete`. Phase 12 has just changed these. The port
   must keep plain folders, null branches and `initializeGit`. Recorded against scratch
   repositories and plain folders.
2. **Wave 4: live parts**, the largest wave, split in three:
   - 4a: the event bus `/events`;
   - 4b: terminals and the pty daemon, the `ports` subscription, `/fwd` (removed 2026-12-24, D-114) and the browser bridge;
   - with the pane bridge: `panes.newTab`, also for chats (moved here from phase 20, [D-108](../product/decisions.md#d-108--2026-12-17--panesnewtab-moves-to-rust-in-phase-13));
   - 4c: what waited for events: `git.getStatus`, `git.getDiffStatsByWorkspaces`, `tagFolders`
     writes, `workspace.update`, `panes`, `notifications`, `system.updateStatus`.
3. **Wave 5: GitHub and pull requests.**
   - `pullRequests`, `github` and the PR runtime;
   - `host.info` and `issues.getContent`;
   - `attachments.importFromCloud`, `materializeIntoWorkspace` and
     `settings.branchPrefix.gitInfo`. For these three, first check which server each reaches
     (hard rule 1). The first two are removed, not ported: `materializeIntoWorkspace` under D-80
     step 3, `importFromCloud` on 2026-12-22 (D-112).
4. **Wave 6: agents.**
   - [Phase 20](phase-20-rust-agent-runtime.md) moves `chat-runtime` into Rust. Packaged ACP
     translators stay as Node child processes.
   - Track the other agent-facing routes (`agents`, `agentJobs`, `terminalAgents`, `agentTooling`,
     `usage`, `linkPreview`, `sessions`) independently in the [coverage map](../../app-rs/MAP.md).
5. **Cloud-only code.** `sandbox`, `teleport`, `mobile` and `/desktop` are checked for whether
   Organon's UI reaches them. Each is listed with evidence and left out only with the owner's yes
   (D-58). Checked 2026-12-22: all four were already removed under D-80 step 3 (#200, #203,
   #208, #209). Left from waves 4 and 5: `pageWatch` (reached by the UI and CLI; which server it
   calls is to be checked), `/fwd`, `attachments.importFromCloud` and `searchRemoteBranches`
   (no local caller found; dropped once proven unused, [D-112](../product/decisions.md#d-112--2026-12-22--test-base-urls-for-the-usage-readers-and-the-last-cloud-leftovers-go)). Removed 2026-12-22 (D-112):
   `attachments.importFromCloud` with the CLI's unreachable cloud upload branch, and
   `workspaceCreation.searchRemoteBranches` (no caller since [bffc6658e0](https://github.com/viko-nexus/organon/commit/bffc6658e0)). Removed 2026-12-24 by the
   owner's decision ([D-114](../product/decisions.md#d-114--2026-12-24--remote-port-forward-and-pages-go-an-exited-agent-stays-ended)):
   `/fwd` ([#476](https://github.com/viko-nexus/organon/pull/476)), `pageWatch`
   ([#477](https://github.com/viko-nexus/organon/pull/477)) and the rest of Pages
   ([#479](https://github.com/viko-nexus/organon/pull/479)). Step 5 is done. The same day an agent whose shell exits by itself is no
   longer resumed ([#478](https://github.com/viko-nexus/organon/pull/478)). Installed 2026-12-24 13:12
   (install-483, merge `ef414f2f`, which also carries the signing fixes
   [#481](https://github.com/viko-nexus/organon/pull/481) and [#483](https://github.com/viko-nexus/organon/pull/483)).
   After the install, `~/.claude/settings.json` no longer has Organon's `artifact-guard` entry,
   the official app's entry is still there, and `~/.organon/hooks` has no guard script.
6. **Milestone B: a second trial.** Superseded 2026-12-30: dropped by [D-130](../product/decisions.md#d-130--2026-12-30--host-service-retires-in-one-install), replaced by the
   [retirement package](#retirement-package-d-129-survey-2026-12-30). Start after the Rust agent runtime no longer needs the
   TypeScript chat runtime ([what still needs it](phase-20-rust-agent-runtime.md#what-still-needs-chat-v3)). Three working days, with Milestone A's criteria:
   - no 5xx or panic;
   - no freeze;
   - memory measured;
   - a fallback rate near 0%.
7. **Retire host-service.** Done 2026-12-31: retirement package R0 to R6 ([#682](https://github.com/viko-nexus/organon/pull/682) to [#688](https://github.com/viko-nexus/organon/pull/688)),
   installed as install-688.
   - The desktop starts the Rust host, which owns the agent runtime.
   - The ported TypeScript code is deleted from `app/packages/host-service`.
   - The tRPC router types stay as the contract the UI, the CLI and `workspace-client` compile
     against (open point A).

## Rough estimate (not verified)

Waves 0 to 2 took about 3 days (2026-11-22 to 11-24) and closed 19 of the 35 map rows, most of
them reads. The 16 rows left are heavier: streams, child processes, GitHub calls and agents.

Assumptions behind the estimate:
- wave 4 takes 3 to 5 working days;
- waves 3, 5 and 6 take 2 to 3 working days each;
- the trial takes 3 days;
- retirement takes 1 to 2 days.

That comes to about **3 to 4 weeks of working days**. The owner's checkpoint after each wave adds
calendar time. The estimate is redone after wave 3 with its real duration.

## Wave 3 done, estimate redone (2026-11-27)

- **Wave 3 took 2 working days** (2026-11-26 to 11-27), against 2 to 3 estimated: 12 pull
  requests, [#151](https://github.com/viko-nexus/organon/pull/151) to
  [#161](https://github.com/viko-nexus/organon/pull/161) and
  [#169](https://github.com/viko-nexus/organon/pull/169).
- **Proof:** every wave replayed, 930 of 930 calls against both hosts (26 waves). The installed
  app (since 22:00) answered 835 of 2,927 calls in Rust, a fallback of 71.5%.
- **Moved out of wave 3**, with the reason in
  [host-port-plan.md](../app-rs/host-port-plan.md#3e-the-parts):
  - workspace create, restore and destroy go after waves 4 and 6 (the owner's choice,
    2026-11-26);
  - `project.remove` and `project.purge` go to wave 4: they stop terminals, and broadcast tag
    folders;
  - `searchRemoteBranches` goes to wave 5, with the `gh` calls (removed 2026-12-22, D-112);
  - `workspaceCreation.adopt` goes with the v1 migration, its only caller.
- **Estimate for the rest** (not verified; it assumes wave 3's pace holds and counts the moved
  work in the wave it went to):

  | Step | Working days |
  |---|---|
  | Wave 4: `/events`, terminals and the pty daemon, ports, `/fwd`, browser bridge, plus what moved in | 4 to 6 |
  | Wave 5: GitHub and pull requests | 2 to 3 |
  | Wave 6: the chat runtime in its own process, then agents | 3 to 5 |
  | Cloud-only code check | 0.5 |
  | Milestone B trial | 3 |
  | Retire host-service | 1 to 2 |
  | **Total** | **about 13.5 to 19.5, so 3 to 4 weeks**, as before |

- **Wave 4 started 2026-11-27** after the owner's go-ahead (D-58). Its survey moved the event bus to the end (see [host-port-plan.md](../app-rs/host-port-plan.md#wave-4-live-parts)); 4-1, tag folder writes, done in [#171](https://github.com/viko-nexus/organon/pull/171). 4-2, `workspace.update`, done in [#173](https://github.com/viko-nexus/organon/pull/173). Wave 4 stopped there (2026-11-28, the owner agreed): `notifications.show`, `project.remove`, `project.purge` and the daemon client join the terminal and event bus step after wave 6, as they depend on host-service's terminals, teardown and browser bridge. Wave 5 is next. The terminal step stays the riskiest: a mistake
  in the pty daemon ends running terminals and agents, so it gets its own E2E with
  long-running terminals.
- **Wave 5 started 2026-11-28.** 5-1, the pull request links that need no GitHub call
  (`historyByWorkspaces`, `getLinkedWorkspace`, `unlinkFromWorkspace`), done in [#176](https://github.com/viko-nexus/organon/pull/176).
  5-2, `issues.getContent` and `settings.branchPrefix.gitInfo` through a stand-in `gh`, done
  2026-12-01 in [#178](https://github.com/viko-nexus/organon/pull/178). The survey of the rest
  (2026-12-01, [host-port-plan.md](../app-rs/host-port-plan.md#wave-5-survey-2026-12-01)): 24
  procedures nothing calls are not ported (D-82), nor `searchRemoteBranches`, which only cloud
  workspaces call (removed from host-service 2026-12-22, D-112). 5-4a, the fake GitHub API both hosts reach through a test-only
  `ORGANON_GITHUB_API_URL` (the owner agreed on 2026-12-01) and `github.getWorkItem`, done
  2026-12-01 in [#180](https://github.com/viko-nexus/organon/pull/180). 5-4b first part,
  `getRepoContributors`, done 2026-12-02 in [#188](https://github.com/viko-nexus/organon/pull/188).
  5-4b second part, `getPullRequestRowDetails`, done 2026-12-02 in [#190](https://github.com/viko-nexus/organon/pull/190). 5-4b third
  part, `searchGitHubIssues`, done 2026-12-02 in [#191](https://github.com/viko-nexus/organon/pull/191). 5-4b fourth
  part, `searchPullRequests`, done 2026-12-02 in [#193](https://github.com/viko-nexus/organon/pull/193). That ends what wave 5 can move now; the
  pull request runtime moves after wave 6.

- **Wave 6 started 2026-12-18**, with what needs nothing from host-service's live parts:
  - [x] 6-1: `git.getPullRequest`, `git.getCheckJobLogs`, `agentTooling.listMcpServers` and
    `project.listGitHubRepositories`, 2026-12-18 ([#385](https://github.com/viko-nexus/organon/pull/385),
    [results](../app-rs/host-port-plan.md#wave-6-agents-and-the-reads-left)). `/next/stats` now also
    names the calls Node still answers, so the next parts follow real use.
  - [x] 6-2: `linkPreview.get`, the hover card of a link in a chat, 2026-12-18 ([#386](https://github.com/viko-nexus/organon/pull/386),
    [results](../app-rs/host-port-plan.md#6-2-link-previews)).
  - [x] 6-3: `usage` (account quota, history and switching), the largest part that stands alone.
    Split 2026-12-22 (survey), each off behind `ORGANON_NEXT_USAGE=1`:
    - [x] 6-3a: `usage.logins` and `usage.sessionAccount`, local reads, 2026-12-22
      ([results](../app-rs/host-port-plan.md#6-3a-results)).
    - [x] 6-3b: the quota readers (Claude, Codex, Grok, Antigravity, OpenCode), the shared
      five-minute cache and the Antigravity last-good file; tests against a local fake server
      through test-only base URLs (D-112). Ported, not wired yet, 2026-12-22
      ([results](../app-rs/host-port-plan.md#6-3b-results)).
    - [x] 6-3c: the usage writes Rust can do alone, 2026-12-22
      ([results](../app-rs/host-port-plan.md#6-3c-results)): `setDefaultAccount` back to the
      system login, and the `prepareAccount` refusal.
    - [x] 6-3c-2: the rest of the writes, after 6-3b, since Node decides them from its quota
      cache: `setDefaultAccount` and `prepareAccount` of a profile (session share and
      provisioning: ledger, managed hooks, bundled plugin), `removeAccount` (Keychain deletes,
      folder removal), on scratch homes only.
      Split 2026-12-23, all behind `ORGANON_NEXT_USAGE=1` (on only in 6-3e-c):
      - [x] 6-3c-2a: `removeAccount`, 2026-12-24
        ([results](../app-rs/host-port-plan.md#6-3c-2a-results)).
      - [x] 6-3c-2b: the session share (`session-share.ts`), no caller yet, 2026-12-24
        ([results](../app-rs/host-port-plan.md#6-3c-2b-results)).
      - [x] 6-3c-2c-1: agent-setup's profile provisioning (ledger, shared files, JSON key merge,
        managed hooks), not wired yet, 2026-12-24
        ([results](../app-rs/host-port-plan.md#6-3c-2c-1-results)).
      - [x] 6-3c-2c-2: `setDefaultAccount` and `prepareAccount` of a profile, 2026-12-24
        ([results](../app-rs/host-port-plan.md#6-3c-2c-2-results)).
    - [x] 6-3d: `history` and `leaderboardPayload` (transcript readers, bounded memory). Split
      2026-12-22; no procedure answers until 6-3d-5, since both calls read every agent's store:
      - [x] 6-3d-1: the Claude and Codex transcript readers, 2026-12-23
        ([results](../app-rs/host-port-plan.md#6-3d-1-results)).
      - [x] 6-3d-2: pricing and aggregation (`computeUsageHistory`), local-day buckets,
        2026-12-23 ([results](../app-rs/host-port-plan.md#6-3d-2-results)).
      - [x] 6-3d-3: the other collectors (Antigravity, Grok, OpenCode, Pi/OMP, fx, Muse, Copilot,
        Devin, Hermes) and `costUsd`, 2026-12-23
        ([results](../app-rs/host-port-plan.md#6-3d-3-results)).
      - [x] 6-3d-4: Cursor over its API (test-only base URL, D-112), 2026-12-23
        ([results](../app-rs/host-port-plan.md#6-3d-4-results)).
      - [x] 6-3d-5: leaderboard days, factory days, agent PRs, and the `usage.history` and
        `usage.leaderboardPayload` lookup arms (host.db read-only), 2026-12-23, off until 6-3e
        ([results](../app-rs/host-port-plan.md#6-3d-5-results)).
    - [x] 6-3e: the switch (all at once: one host polls Anthropic, which answers fast pollers with
      429), `provisionSelectedAccounts` at boot, `defaultAccountAtLimit`, E2E and install. From
      the 6-3b review: a call handed to Node must not leave two caches and two read gates polling
      (make the choice sticky per host run, or skip reading until Node's cache has expired); the
      Rust chat pools' bridge calls to Node's `usage.quota` move to the Rust cache; a failed HTTP
      client build answers `Unsupported` instead of a default client that would use a system
      proxy. Split 2026-12-23, all behind the one `ORGANON_NEXT_USAGE` flag, which switches on
      only in 6-3e-c, once the rest of the writes (6-3c-2) have landed, so Node's quota cache is
      never the reader beside a Rust one:
      - [x] 6-3e-prep: one quota cache per host run, a hand-back window that keeps the reads
        after a hand-back in Node until its readings lapse, `usage.quota`'s accounts for the chat
        pools and `defaultAccountAtLimit`, coalesced history reads with Node's 110-second worker
        timeout, 2026-12-23 ([results](../app-rs/host-port-plan.md#6-3e-prep-results)).
      - [x] 6-3e-a: the `usage.quota` arm, the pools reading the Rust cache, 2026-12-23
        ([results](../app-rs/host-port-plan.md#6-3e-a-results)).
      - [x] 6-3e-b: `provisionSelectedAccounts` at boot in Rust; Node skips its own under the flag,
        2026-12-24 ([results](../app-rs/host-port-plan.md#6-3e-b-results)).
      - [x] 6-3e-c: the switch (desktop flag), dev-app E2E, build and install, 2026-12-24
        ([#474](https://github.com/viko-nexus/organon/pull/474),
        [results](../app-rs/host-port-plan.md#6-3e-c-results)); installed 2026-12-24 09:17
        (install-474).
  - [x] 6-4: the live parts, in this order. Read in the installed app on 2026-12-18 (ten minutes
    after a start): Node answered 570 of 1,015 calls, the most for terminal agents (157), the
    terminal daemon's state (97), git status (51), hooks (50) and pull requests (43). With #387
    installed: 276 of 750 (37%), led by terminal agents (137) and hooks (72).
    - [x] 6-4a: `git.getStatus` and `git.getDiffStatsByWorkspaces`, 2026-12-18 ([#387](https://github.com/viko-nexus/organon/pull/387),
      [results](../app-rs/host-port-plan.md#6-4a-git-status)).
    - [x] 6-4b: the git watcher with the status cache, 2026-12-18 ([#388](https://github.com/viko-nexus/organon/pull/388),
      [results](../app-rs/host-port-plan.md#6-4b-the-git-watcher)). Rust watches and tells Node, which
      still sends `git:changed` until the event bus moves. A fault found on the built candidate (a
      status read counted as a change) fixed in [#389](https://github.com/viko-nexus/organon/pull/389);
      both installed 2026-12-18 09:26 WITA.
    - [x] 6-4c: the pull request runtime (`getByWorkspaces`, `refreshByWorkspaces`), which follows
      the git watcher. It moves as one switch ([plan](../app-rs/host-port-plan.md#6-4c-the-pull-request-runtime-plan)):
      - [x] 6-4c-1: the runtime in Rust with its tests and a recording against host-service's, not
        switched on. Done 2026-12-18 in [#391](https://github.com/viko-nexus/organon/pull/391): 42 tests, and a 9-step recording of host-service's
        runtime that the Rust one matches step by step.
      - [x] 6-4c-2: the switch, checked on the built candidate before it is installed. Done
        2026-12-18 in [#393](https://github.com/viko-nexus/organon/pull/393): Rust runs the runtime
        and answers both procedures; host-service starts none behind the front door. A sweep on a
        copy of the real database kept all 4 links of 42 workspaces.
    - [x] 6-4d: the terminal layer: the pty daemon's client and supervisor, the sessions and their
      WebSocket, the port scanner, the terminal agent store and `notifications.hook`. They share
      state in memory, so they move in one switch, with an E2E on long-running terminals
      ([plan](../app-rs/host-port-plan.md#6-4d-the-terminal-layer-plan), read 2026-12-18: about
      16,000 lines of host-service, its routers and the port scanner, none of it in Rust yet):
      - [x] 6-4d-1: the daemon client and supervisor, tested on a real pty daemon in the scratch folder.
        Done 2026-12-19, not switched on ([results](../app-rs/host-port-plan.md#6-4d-1-results)).
      - [x] 6-4d-2a: the sessions, their REST routes and WebSocket, and the reaper.
        Done 2026-12-19, not switched on ([results](../app-rs/host-port-plan.md#6-4d-2a-results)).
      - [x] 6-4d-2b: the launch environment, shell-ready detection, the initial command, the screen
        mirror, snapshot and transcript, with a recording against host-service's terminal. Split
        in two on 2026-12-19, since the mirror needs a terminal emulator of its own:
        - [x] 6-4d-2b-1: the launch environment, shell-ready detection and its evidence file, and
          the initial command. Done 2026-12-19, not switched on
          ([results](../app-rs/host-port-plan.md#6-4d-2b-1-results)).
        - [x] 6-4d-2b-2: the screen mirror (modes, preamble, cursor, snapshot, transcript), with a
          recording against host-service's `@xterm/headless`. Done 2026-12-19 with `vt100`
          (D-111), not switched on ([results](../app-rs/host-port-plan.md#6-4d-2b-2-results)).
      - [x] 6-4d-3: the agent store, `notifications.hook` and the port scanner. Split in three on
        2026-12-19, since together they are about 6,400 lines of host-service and 310 tests:
        - [x] 6-4d-3a: the port scanner, its labels and `ports.kill`. Done 2026-12-19, not
          switched on ([results](../app-rs/host-port-plan.md#6-4d-3a-results)).
        - [x] 6-4d-3b: the agent store and `terminal_agent_bindings`, the `terminalAgents`
          router's reads and seed, and the daemon-loss sweep. Done 2026-12-19, not switched on
          ([results](../app-rs/host-port-plan.md#6-4d-3b-results)). `resume`, `getOrCreate`,
          `accountRestartCandidates` and `restartAccountSessions` launch agents, so they moved
          to 6-4e with `agents.create`.
        - [x] 6-4d-3c: the agent CLIs' session readers and the harness transcript
          (`terminalAgents.transcript` and `subagentTranscript`), the Codex subagent rules, and
          `notifications.hook`. Done 2026-12-19, not switched on
          ([results](../app-rs/host-port-plan.md#6-4d-3c-results)).
      - [x] 6-4d-4: the switch, with the E2E on long-running terminals, checked on the built
        candidate before it is installed. Split in three on 2026-12-19: host-service calls the
        terminal layer from about 40 files, so its side needs a step of its own:
        - [x] 6-4d-4a: the layer joined in Rust behind `ORGANON_NEXT_TERMINALS=1`, which nothing
          sets yet: the supervisor, sessions, reaper, port scanner and agent store started
          together, `/terminal/*` behind `wsAuth`, and the `terminal`, `terminalAgents` reads,
          `notifications.hook` and `ports` procedures. Done 2026-12-19, not switched on
          ([results](../app-rs/host-port-plan.md#6-4d-4a-results)).
        - [x] 6-4d-4b: host-service's side, in two PRs.
          - [x] 6-4d-4b-1: the bridge gains `agentLifecycle` (host-service runs
            `fanOutAgentLifecycle`: the event, workspace activity and naming, the linked task),
            `agentBindingsChanged`, `agentBindings` (host-service's copy of the bindings Rust
            writes), `terminalLifecycle` and `portChanged`; the hook's account capture calls
            `/front-door/session-account`. Done 2026-12-19, not switched on
            ([results](../app-rs/host-port-plan.md#6-4d-4b-1-results)).
          - [x] 6-4d-4b-2: host-service's callers reach Rust, in two PRs.
            - [x] 6-4d-4b-2a: `POST /next/terminals/{action}` on the Rust host for those
              callers, each action answering what host-service's function of that name returns,
              and its host-service client (`rust-terminals.ts`, not wired yet). Done 2026-12-19,
              not switched on ([results](../app-rs/host-port-plan.md#6-4d-4b-2a-results)).
            - [x] 6-4d-4b-2b: with the flag (`ORGANON_NEXT_TERMINALS=1` and the front door)
              host-service hands its terminals to Rust: no reaper or scanner of its own, the
              store's terminal writes go there, the chats it runs are copied there, and workspace
              setup, teardown (a new `run` action), cleanup, project deletion, `agents.create`,
              the resume paths, panes and page watch use the client. Done 2026-12-19, not
              switched on ([results](../app-rs/host-port-plan.md#6-4d-4b-2b-results)).
        - [x] 6-4d-4c: the desktop sets the flag and `ORGANON_PTY_DAEMON_SCRIPT_PATH`; the E2E
          on the dev app with long-running terminals, then the built candidate before install.
          - [x] The switch: with the front door, the desktop gives host-service and the front
            door `ORGANON_NEXT_TERMINALS=1` and the daemon script next to `host-service.js`;
            `next-terminals-off` in the app home keeps terminals on host-service. Written
            2026-12-19 ([PR #407](https://github.com/viko-nexus/organon/pull/407)), held
            unmerged until the E2E passes.
          - [x] E2E on the dev app with long-running terminals, 2026-12-19
            ([results](../app-rs/host-port-plan.md#6-4d-4c-results)). It found that every
            terminal attach through the front door failed with 500; fixed in the same PR.
          - [x] Signed candidate, install with the gates, installed-app check: PR 408 build installed
            2026-12-19 20:04 and verified (signature, bundle hashes, local API, chat read, host-service
            has the flag, the pty daemon's parent is the Rust host). Installed UI not exercised.
            First install 2026-12-19 failed the terminal check (daemon script inside `app.asar`)
            (rollback deferred: a chat was active); fix in [PR #408](https://github.com/viko-nexus/organon/pull/408).
    - [x] 6-4e: `agents`, `panes`, `project.remove`, workspace create and destroy, and the event bus.
      Split on 2026-12-19, smallest first; each part lands switched off, then a switch PR turns
      it on with a dev-app E2E, a build and an install:
      - [x] 6-4e-1: `panes` (the desktop's pane layout over its browser bridge, with each
        terminal pane's title and agent state). Rust part done 2026-12-19
        ([#411](https://github.com/viko-nexus/organon/pull/411),
        [results](../app-rs/host-port-plan.md#6-4e-1-results)). Switched on with the terminals
        (`ORGANON_NEXT_PANES=1`, same off file) and passed the dev-app E2E on 2026-12-19
        ([PR #412](https://github.com/viko-nexus/organon/pull/412)). Installed 2026-12-19 20:34
        and verified (both flags on host-service, the pty daemon started by the Rust host).
      - [x] 6-4e-2: `agents.create` and the rest of `terminalAgents` (`resume`, `getOrCreate`,
        the account restarts). Split in three on 2026-12-19:
        - [x] 6-4e-2a: the launch command builder (model, effort and mode catalogs, prompt as
          argv or heredoc, resume and fork args, account env, attachments, Claude instructions),
          checked against vectors the TypeScript original writes. Done 2026-12-19
          ([#414](https://github.com/viko-nexus/organon/pull/414)); nothing calls it yet, so
          there is nothing to switch on ([results](../app-rs/host-port-plan.md#6-4e-2a-results)).
        - [x] 6-4e-2b: `agents.run` for terminal agents behind `ORGANON_NEXT_AGENTS_RUN=1`; chat
          launches stay the original's until phase 20. Rust part done 2026-12-19
          ([#415](https://github.com/viko-nexus/organon/pull/415)) ([results](../app-rs/host-port-plan.md#6-4e-2b-results)). Switched on with the terminals
          (`ORGANON_NEXT_AGENTS_RUN=1`, same off file) and passed the dev-app E2E on
          2026-12-19 ([#416](https://github.com/viko-nexus/organon/pull/416)). Installed
          2026-12-19 23:01 and verified (all three flags on host-service).
        - [x] 6-4e-2c: `resume`, `getOrCreate` and the account restarts behind
          `ORGANON_NEXT_AGENT_RESUME=1`. Rust part done 2026-12-19
          ([#418](https://github.com/viko-nexus/organon/pull/418))
          ([results](../app-rs/host-port-plan.md#6-4e-2c-results)). Switched on with the
          terminals (same off file) and passed the dev-app E2E on 2026-12-19
          ([#419](https://github.com/viko-nexus/organon/pull/419)). Installed 2026-12-20 00:41
          and verified (all four flags on host-service).
      - [x] 6-4e-3: workspace destroy and `project.remove`, proved on scratch copies only (D-59).
        Split 2026-12-20, each sub-step off at first behind `ORGANON_NEXT_WORKSPACE_CLEANUP=1`:
        - [x] 6-4e-3a: `workspaceCleanup.inspect`, and the teardown runner `destroy` will use,
          2026-12-20 ([#422](https://github.com/viko-nexus/organon/pull/422))
          ([results](../app-rs/host-port-plan.md#6-4e-3a-results)).
        - [x] 6-4e-3b: `workspaceCleanup.destroy` and `workspace.delete`: archive first, git
          preflight, teardown, terminals and chats, worktree removal under the root guard,
          branch delete, caches, and the un-archive on every failure. Split 2026-12-20:
          - [x] 6-4e-3b-1: the bridge pieces the destroy needs from the original: the shared
            delete/restore lock, the archive side effects (`workspace`/`deleted`), and closing
            the workspace's chats, 2026-12-20
            ([#423](https://github.com/viko-nexus/organon/pull/423))
            ([results](../app-rs/host-port-plan.md#6-4e-3b-1-results)).
          - [x] 6-4e-3b-2: the disk and git operations in Rust (worktree removal, branch delete,
            guarded folder removal, dev app profile), proved on scratch repositories,
            2026-12-20 ([#424](https://github.com/viko-nexus/organon/pull/424))
            ([results](../app-rs/host-port-plan.md#6-4e-3b-2-results)).
          - [x] 6-4e-3b-3: the destroy saga itself behind the flag, 2026-12-20
            ([results](../app-rs/host-port-plan.md#6-4e-3b-3-results)).
        - [x] 6-4e-3c: `project.remove`, `purge`, the six-hourly purge sweep, and the startup
          reconcile of archived workspaces whose delete did not finish. Split 2026-12-20:
          - [x] 6-4e-3c-1: `project.remove`, `project.purge` and the purge sweep, 2026-12-20
            ([#425](https://github.com/viko-nexus/organon/pull/425))
            ([results](../app-rs/host-port-plan.md#6-4e-3c-1-results)).
          - [x] 6-4e-3c-2: the startup reconcile, on the Rust destroy, 2026-12-20
            ([results](../app-rs/host-port-plan.md#6-4e-3c-2-results)).
        - [x] 6-4e-3d: switch on, dev-app E2E on scratch repositories, build and install.
          - [x] The switch: the desktop gives `ORGANON_NEXT_WORKSPACE_CLEANUP=1` with the other
            next-host flags; host-service skips its purge sweep and startup reconcile, 2026-12-20
            ([#428](https://github.com/viko-nexus/organon/pull/428)).
          - [x] E2E on the dev app with scratch repositories, 2026-12-20
            ([results](../app-rs/host-port-plan.md#6-4e-3d-results)).
          - [x] Signed candidate, install with the gates, installed-app check: PR 428 build
            (merge `8c22359f`, with #429's custom provider picker) installed 2026-12-20 15:37 and
            verified by the installer (signature, bundle hashes, local API, chat sessions, and
            `ORGANON_NEXT_WORKSPACE_CLEANUP=1` with the other flags on host-service). Installed UI
            not exercised.
      - [x] 6-4e-4: workspace create (worktree, branch, setup, first agents). Split 2026-12-22,
        each off behind `ORGANON_NEXT_WORKSPACE_CREATE=1`:
        - [x] 6-4e-4a: branch names, worktree paths and the setup command (no writes), 2026-12-22
          ([results](../app-rs/host-port-plan.md#6-4e-4a-results)).
        - [x] 6-4e-4b: git and disk work on scratch repositories (D-59): prune, ref planning,
          base-ref fetch, worktree add with sparse checkout, rollback bound to our own path,
          `shareClaudeContext`, 2026-12-22 ([results](../app-rs/host-port-plan.md#6-4e-4b-results)).
        - [x] 6-4e-4c: bridge actions: settled event, naming start, and chat launches run by
          Node's chat runtime, 2026-12-22 ([results](../app-rs/host-port-plan.md#6-4e-4c-results)).
        - [x] 6-4e-4d: the `create`/`createLocal` saga. Creates with a `taskId` go to the
          original (its cloud calls are not checked against hard rule 1). Ported, off,
          2026-12-23 ([results](../app-rs/host-port-plan.md#6-4e-4d-results)).
        - [x] 6-4e-4e: `createEnqueued`/`createLocalEnqueued` and the PR path. Ported, off,
          2026-12-23 ([results](../app-rs/host-port-plan.md#6-4e-4e-results)).
        - [x] 6-4e-4f: switch, dev-app E2E, build and install, 2026-12-23
          ([results](../app-rs/host-port-plan.md#6-4e-4f-results)); installed 2026-12-23 22:55
          (install-451).
        - [x] 6-4e-4g: `createSession` (project-less session workspaces), behind its own
          `ORGANON_NEXT_WORKSPACE_SESSION=1`. Ported, off, 2026-12-23
          ([results](../app-rs/host-port-plan.md#6-4e-4g-results)). Switch and dev-app E2E done
          2026-12-23 ([#460](https://github.com/viko-nexus/organon/pull/460),
          [#461](https://github.com/viko-nexus/organon/pull/461)); installed 2026-12-24 00:34
          (install-461).
        - `restore` follows as 6-4e-6. `adopt` stays in Node with the v1 migration, its only
          caller. `aiRename` and `generateBranchName` have no caller and are not ported (D-82).
      - [x] 6-4e-6: `workspaces.restore` (an archived workspace made live again, its worktree
        checked out again on its branch). Split 2026-12-23, behind
        `ORGANON_NEXT_WORKSPACE_RESTORE=1`:
        - [x] 6-4e-6a: the restore claim through the front-door bridge, 2026-12-23
          ([results](../app-rs/host-port-plan.md#6-4e-6a-results)).
        - [x] 6-4e-6b: the worker task that restores the worktree (no caller yet), 2026-12-24
          ([results](../app-rs/host-port-plan.md#6-4e-6b-results)).
        - [x] 6-4e-6c: the procedure, off, 2026-12-24
          ([results](../app-rs/host-port-plan.md#6-4e-6c-results)).
        - [x] 6-4e-6d: switch, dev-app E2E, build and install, 2026-12-24
          ([#466](https://github.com/viko-nexus/organon/pull/466),
          [results](../app-rs/host-port-plan.md#6-4e-6d-results)); installed 2026-12-24 01:17
          (install-466).
      - [x] 6-4e-5: the event bus, done 2026-12-23. Moved before 6-4e-4 on 2026-12-22: with a Rust bus Node is one
        more publisher, so workspace create needs no extra bridge kinds. Behind
        `ORGANON_NEXT_EVENTS=1`:
        - [x] 6-4e-5a: Node's broadcasts relayed through a Rust queue, 2026-12-22
          ([results](../app-rs/host-port-plan.md#6-4e-5a-results)).
        - [x] 6-4e-5b: Rust-origin events (git watcher, terminals, ports, bindings, chat listing)
          straight to the Rust bus, 2026-12-22 ([results](../app-rs/host-port-plan.md#6-4e-5b-results)).
        - [x] 6-4e-5c: snapshot events read by Rust (workspace, project, tag folders), 2026-12-22
          ([results](../app-rs/host-port-plan.md#6-4e-5c-results)).
        - [x] 6-4e-5d: switch, dev-app E2E, build and install, 2026-12-23
          ([results](../app-rs/host-port-plan.md#6-4e-5d-results)); installed 2026-12-23 01:15
          (install-443).
      - [x] 6-4f: file watching (`fs:watch`, `fs:watch-file`, `fs:events`) in Rust. Added
        2026-12-22: until then Node's `/events` stays the upstream for file events, and
        host-service cannot retire. Split 2026-12-23, behind `ORGANON_NEXT_FILE_EVENTS=1`:
        - [x] 6-4f-a: the watcher core (workspace-fs's `FsWatcherManager`), not on `/events`
          yet, 2026-12-23 ([results](../app-rs/host-port-plan.md#6-4f-a-results)).
        - [x] 6-4f-a-2: recovery of a deleted watch folder and overflow rescan pacing,
          2026-12-23 ([results](../app-rs/host-port-plan.md#6-4f-a-2-results)).
        - [x] 6-4f-b: the `fs:` frames of `/events` answered by Rust, per client, 2026-12-23
          ([results](../app-rs/host-port-plan.md#6-4f-b-results)).
        - [x] 6-4f-c: switch, dev-app E2E, build and install, 2026-12-23
          ([#455](https://github.com/viko-nexus/organon/pull/455),
          [results](../app-rs/host-port-plan.md#6-4f-c-results)); installed 2026-12-23 23:20
          (install-455).
      - [x] 6-5: the last `/trpc/` calls that reach Node, before Milestone B (survey 2026-12-25 at
        [`04f035c370`](https://github.com/viko-nexus/organon/tree/04f035c370)). On the installed
        app, `/next/stats` showed 18 of 567 calls (3.2%) going to Node about an hour after a restart:
        `sessions.installedAgents` 8, `git.getStatus` 2, `health.check` 2, `host.info` 2,
        `agentTooling.listMcpServers` 1, `promptSuggestions.next` 1, `sessions.closedMidTurn` 1 and
        `system.updateStatus` 1. b to e are built behind one flag, `ORGANON_NEXT_HOST_REST=1`, off
        until f.
        Closed 2026-12-31: R1, R2 and R4 answer or refuse every call; `/next/stats` after install-688 shows 0 Node calls (no Node runs).
        - [x] 6-5a, 2026-12-25 ([#507](https://github.com/viko-nexus/organon/pull/507)): `/next/stats` counts the desktop's plain `health.check` probes apart, as `probeCalls`, left out of `fallbackRate`. A plain
          `health.check` goes to Node by design
          ([front_door.rs L1539-L1540](https://github.com/viko-nexus/organon/blob/04f035c370/app-rs/crates/host/src/front_door.rs#L1539-L1540))
          until step 7.
        - [x] 6-5b, 2026-12-25 ([#509](https://github.com/viko-nexus/organon/pull/509), behind `ORGANON_NEXT_HOST_REST=1`, off until 6-5f): `git.getStatus` answers a plain folder or a missing workspace with Node's
          errors instead of handing it back
          ([git_status.rs L763-L773](https://github.com/viko-nexus/organon/blob/04f035c370/app-rs/crates/host/src/procedures/git_status.rs#L763-L773)),
          and `listMcpServers` waits on the login shell instead of giving up after 2 s
          ([mcp_servers.rs L364-L368](https://github.com/viko-nexus/organon/blob/04f035c370/app-rs/crates/host/src/procedures/mcp_servers.rs#L364-L368)).
        - [x] 6-5c: `sessions.installedAgents` in Rust
          ([installedChatAgents.ts L11-L35](https://github.com/viko-nexus/organon/blob/04f035c370/app/packages/host-service/src/chat-v3/installedChatAgents.ts#L11-L35)),
          2026-12-25 ([#508](https://github.com/viko-nexus/organon/pull/508)); recorded and replayed
          against Node on a scratch home, 1/1 on both hosts.
        - [x] 6-5d: `host.info`, `system.updateStatus` (a desktop-started host is never
          updatable), `system.update` refused, and `host.apiToken` in Rust. `host.info` reads the
          organization from the desktop's own local API, as Node does. 2026-12-25
          ([#510](https://github.com/viko-nexus/organon/pull/510)); recorded and replayed against
          Node with a stand-in local API, 8/8 on both hosts, flag on and off; the tray's plain GET
          of `host.info` is answered by Rust with the flag on.
        - [x] 6-5e: `promptSuggestions.next` in Rust, on the memory review's one-shot runner; tests
          use a fake agent and spend no quota. 2026-12-25
          ([#511](https://github.com/viko-nexus/organon/pull/511)); recorded and replayed against
          Node with a fake `opencode` on a scratch home, 4/4 on both hosts, flag on and off.
        - [x] 6-5g: the desktop host's session token in Rust, read as its host-service's
          `loadToken` reads it, fresh on every mint so a re-login needs no restart: `auth-token.enc`
          in `ORGANON_HOME_DIR`, AES-256-GCM under a key from `scryptSync(getMachineId(), salt, 32)`
          ([auth-token-crypto.ts](https://github.com/viko-nexus/organon/blob/a478463e4c/app/packages/shared/src/auth-token-crypto.ts)),
          else the boot `AUTH_TOKEN`; a file the original would move aside is its to answer. Without
          it the desktop's `ORGANON_AUTH_CONFIG_PATH` kept `host.info`, `host.apiToken` and
          `system.update` on Node. 2026-12-25 ([#513](https://github.com/viko-nexus/organon/pull/513),
          behind `ORGANON_NEXT_HOST_REST=1`); a file made by the original's own `encrypt` decrypts
          to the same token.
        - [x] 6-5f: switch b to e and g on, dev-app E2E, build and install, 2026-12-25. Switch in
          [#512](https://github.com/viko-nexus/organon/pull/512): the desktop's
          `nextTerminalsEnv` adds `ORGANON_NEXT_HOST_REST=1`; dev-app E2E 9 pass, re-login not run
          ([results](../app-rs/host-port-plan.md#6-5f-results)); installed 2026-12-25 03:00
          (install-512).
        - [x] 6-5h: `workspaceCreation.searchBranches`, `workspaceCreation.searchPullRequests` and
          `settings.agentConfigs.list` (at boot), found on Node in the 6-5f E2E; behind a new flag
          `ORGANON_NEXT_HOST_REST_2=1`, off until its switch. 2026-12-25
          ([#515](https://github.com/viko-nexus/organon/pull/515)). All three were ported and handed
          back: the desktop asks every first page of branches with `refresh: true`, which Rust left
          to Node; a project that does not resolve (a plain folder, a repository without a GitHub
          remote, a project not set up) Rust left to Node to refuse; and an empty agent table Rust
          left to Node to seed. With the flag Rust fetches (`--prune --quiet --no-tags`, once per
          project per 30 s, errors ignored), words the three refusals as Node does, and seeds the
          defaults under the write lock; Node's last two unlocked seeds (`sessions.capabilities`
          and chat creation) now hold the lock too. Tests on scratch databases and local git
          remotes; not recorded against Node.
        - [x] 6-5h and 7-2 switch: the desktop's `nextTerminalsEnv` adds
          `ORGANON_NEXT_HOST_REST_2=1` and `ORGANON_NEXT_PANES_CHAT=1`, and the coordinator deletes
          inherited values, so `next-terminals-off` turns them off with the rest. Switch in
          [#519](https://github.com/viko-nexus/organon/pull/519)
          ([results](../app-rs/host-port-plan.md#6-5h-and-7-2-switch-results)). 2026-12-25: dev-app
          E2E 8/8 PASS; installed and verified as install-519 (10:19).
        - [x] 7-1: remove the tRPC procedures that have no caller (D-82 and a new decision).
          2026-12-25 ([#516](https://github.com/viko-nexus/organon/pull/516), D-118): 40 removed, the
          11 `pullRequests` ones of D-82 included;
          `notifications.show` (CLI) and `sessions.capabilities` (automations) kept, they have
          callers.
        - [x] 7-2: `panes.newTab` with a `sessionId` and the `panes.close` that ends a terminal
          (D-108), behind a new flag `ORGANON_NEXT_PANES_CHAT=1`, off until its switch. Rust
          answers a Rust chat's tab (`chatTabTarget` with the terminal from this layer's agent
          store) and a close whose terminal runs no Node chat (`killSession`, then the Rust chat
          bound to it closes as the user's). A Node-owned chat, such as Antigravity's, and a close
          when Node's live chats cannot be read stay Node's. 2026-12-25, switched on in #519 (install-519). PR: [#518](https://github.com/viko-nexus/organon/pull/518).
        - [x] 7-3: Rust-chat calls that still enter host-service, behind a new flag
          `ORGANON_NEXT_CHAT_DIRECT=1`, off until its switch. Survey 2026-12-25: `sessions.get`,
          `read` and `skillLearning.save` are answered in Rust already; `sessions.create` always
          went to Node, which only resolves the agent and checks the input before it asks the front
          door (`/next/chats/create`) and prompts the chat; `sessions.resume` of a Rust chat with no
          agent session went to Node only to be refused; `panes.newTab` is 7-2. With the flag Rust
          answers `sessions.create` for an agent it runs (no attachments, start mode, continued or
          resumed chat, session workspace or empty agent table; those and every refusal stay
          Node's) and refuses that resume itself
          ([#521](https://github.com/viko-nexus/organon/pull/521)).
        - [x] 7-4: the eight-chat cap (`MAX_SESSIONS`) stays at 8 (D-119), behind a new flag
          `ORGANON_NEXT_CHAT_EVICT=1`, off until its switch. 2026-12-25 ([#522](https://github.com/viko-nexus/organon/pull/522)): a new or
          resumed Rust chat at the cap stops the agent of the chat no pane shows whose row changed
          longest ago (`updated_at`) among those that rest (no turn, queue, limit, move or
          approval); the chat stays open and its next message starts it again. A chat a pane shows
          is never stopped (QA, 2026-12-25: its pane restarts it at once, which stopped the next
          one). With none of those resting the start is refused ("Too many chats are open. Close
          one and try again.", `CONFLICT`) and not sent to Node. With the flag every start takes a
          slot, so the cap holds without `ORGANON_NEXT_PARALLEL_START`. A chat one start is stopping
          is not picked by another start, nor by the unwatched reaper. Fork, import, rewind
          and move take a slot (7-5) but stop no other chat: fork and import at the cap are refused
          or left to Node as before, rewind and move keep their one over the cap. Tests with the
          fake agent only.
          - [x] Race fix: a start at the cap no longer stops one resting chat too many, when two
            starts pass the cap check at once. Merged 2026-12-25
            ([#563](https://github.com/viko-nexus/organon/pull/563), merge
            [4654e3938e](https://github.com/viko-nexus/organon/commit/4654e3938e)), in install-554.
          - [ ] (moved) Follow-up: fork and import evict at the cap too. Today they take a slot but stop no
            chat, so an import at the cap has nowhere to go after retirement. A fork must never
            stop its own source chat, whose agent it needs ([branch.rs L55](https://github.com/viko-nexus/organon/blob/57c67672e2/app-rs/crates/host/src/native_chat/branch.rs#L55)).
            Behind a new flag `ORGANON_NEXT_FORK_IMPORT_EVICT=1`, off until its switch, because
            `ORGANON_NEXT_CHAT_EVICT` is already on in the installed app: with both, a fork or an
            import at the cap stops a resting chat as a new chat does, and a fork never picks its
            own source. Without a resting chat a fork is still refused and an import still goes to
            Node. Rewind and move are unchanged. PR: [#552](https://github.com/viko-nexus/organon/pull/552).
            Moved 2026-12-31 to the next phase's follow-ups (D-129 rule 2).
        - [x] 7-5: Rust chats start side by side, behind a new flag `ORGANON_NEXT_PARALLEL_START=1`,
          off until its switch. The `creates` lock is held only for the receipt, a slot of the cap
          and the pool pick, not while the agent starts; a resume takes a slot the same way, which
          closes the race where a create and a resume both passed at seven. A slot goes once the
          chat is live or its start fails. PR: [#520](https://github.com/viko-nexus/organon/pull/520).
        - [x] 7-3 to 7-6 and 7-15 switch: the desktop's `nextTerminalsEnv` adds
          `ORGANON_NEXT_CHAT_DIRECT=1` (7-3), `ORGANON_NEXT_CHAT_EVICT=1` (7-4),
          `ORGANON_NEXT_PARALLEL_START=1` (7-5), `ORGANON_NEXT_BROWSER=1` (7-6) and
          `ORGANON_NEXT_AUTH_QUARANTINE=1` (7-15), and the coordinator deletes inherited values, so
          `next-terminals-off` turns them off with the rest. Switch in
          [#526](https://github.com/viko-nexus/organon/pull/526)
          ([results](../app-rs/host-port-plan.md#7-3-to-7-6-and-7-15-switch-results)). 2026-12-25:
          dev-app E2E 7/8 PASS (7-15's own Rust path not reachable from the app, unit tests only);
          installed and verified as install-526 (11:59).
        - [x] Switch 3: the desktop's `nextTerminalsEnv` adds `ORGANON_NEXT_EVENTS_DIRECT=1`
          (7-7a), `ORGANON_NEXT_PR_CREATED=1` (7-7c), `ORGANON_NEXT_ATTACHMENT_SWEEP=1` (7-14) and
          `ORGANON_NEXT_FIRST_AGENTS=1` (7-13, 7-13b), `ORGANON_NEXT_DESTROY_LOCK=1` (7-12),
          `ORGANON_NEXT_ACTIVITY=1` (7-11a) and `ORGANON_NEXT_CHAT_BINDINGS=1` (7-11b), and the
          coordinator deletes inherited values,
          so `next-terminals-off` turns them off with the rest. Switch in [#554](https://github.com/viko-nexus/organon/pull/554)
          (merge [b6c89ad120](https://github.com/viko-nexus/organon/commit/b6c89ad120),
          [results](../app-rs/host-port-plan.md#switch-3-results)). 2026-12-25: dev-app E2E 7/8 PASS
          (line 4 passes for a CLI-shaped create only; evidence on the laptop in
          `~/.organon/e2e-ui-followup-evidence/switch-3-2026-12-25/`, not in the repo); installed and
          verified as install-554 (14:03 WITA): signature, bundle hash, local API, chat sessions and
          profile migration PASS, installed UI not verified; the installer asserted the seven flags
          on host-service; `/next/stats` after the install: 114 Rust calls, 1 original call.
          Rollback: `~/.organon/install-554/Organon-prev.app`. Open from the E2E:
          - [x] F1: a create from the UI (`workspaces.createLocalEnqueued` with agents) still goes to
            Node, so 7-13 and 7-13b do not reach the UI yet: `object_with_records` walks a superjson
            `undefined` path through an array (`agents.0.attachmentIds`) and gives up
            ([input.rs L70](https://github.com/viko-nexus/organon/blob/b6c89ad120/app-rs/crates/host/src/procedures/input.rs#L70)).
            Older than switch 3. Fixed 2026-12-25 in [#571](https://github.com/viko-nexus/organon/pull/571)
            (with F2, the first create seeding `host_settings`); dev-app E2E PASS on main
            `f904dfb87c`; installed as install-574 (20:40 WITA, 107 Rust calls, 1 original call).
          - [x] O1: while a Node chat holds a terminal, a Rust chat's turn there overwrites the
            Closed 2026-12-30: overtaken, Antigravity runs in Rust since phase 20 ([retirement package](#retirement-package-d-129-survey-2026-12-30)).
            binding in Rust's layer, where Node kept its newer chat shown (the shortcut noted at
            `show_chat`, [bridge.rs L804](https://github.com/viko-nexus/organon/blob/b6c89ad120/app-rs/crates/host/src/bridge.rs#L804)).
            Goes away with Antigravity's move to Rust.
          - [x] O2: the Pull requests page shows "Failed to inspect git repository" for a
            plain-folder project. Fixed 2026-12-25 in [#575](https://github.com/viko-nexus/organon/pull/575):
            both hosts mark only "not a git repository" as a calm state; other git failures stay
            red. Dev-app E2E PASS on main `9ca6a003eb`; installed as install-583 (21:02 WITA,
            123 Rust calls, 1 original call). Rollback: `~/.organon/install-583/Organon-prev.app`.
          - [x] O3: on a fresh data directory, the first chat started from the new-workspace form
            makes the workspace but starts no chat and shows no error; the front door logged
            "could not open …/chat.db for writing" before `chat.db` existed. Seen twice in dev-app
            E2E (2026-12-25); the second create works. Cause found 2026-12-26 (7-8c-5 N3): in
            normal mode only host-service made `chat.db`, on its first chat, so the Rust host's
            first create had no journal to own it in. Fixed with N3 ([#626](https://github.com/viko-nexus/organon/pull/626)).
            Closed 2026-12-31: fixed in [#626](https://github.com/viko-nexus/organon/pull/626) (the Rust host makes `chat.db` at start); retirement E2E run 1 check 1 passed on a fresh data folder.
          - [ ] (moved) O4: after a reload the Right pane comes back on its Terminal tab, not the last
            selected chat tab. Not compared with older builds.
            Moved 2026-12-31 to the next phase's follow-ups (renderer nits O4 to O6).
          - [ ] (moved) O5: after a reload, a workspace with no chat and an unused Claude pane shows a red
            dot in the sidebar. Cause unknown.
            Moved 2026-12-31 to the next phase's follow-ups (renderer nits O4 to O6).
          - [ ] (moved) O6: right after a create opens the workspace, focus is on the page body, not the
            composer. Not compared with older builds.
            Moved 2026-12-31 to the next phase's follow-ups (renderer nits O4 to O6).
          - The first `workspaces.create` on a fresh database goes to Node (no `host_settings` row
            yet); nit, left as is.
        - [x] 7-6: the browser. Survey 2026-12-25 at 57c67672e2: the 13 `browser.*` procedures
          ([browser.ts L46-L141](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/trpc/router/browser/browser.ts#L46-L141)) are
          thin calls to the desktop's browser bridge
          ([browser-bridge-client.ts L32-L163](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/runtime/browser-bridge/browser-bridge-client.ts#L32-L163));
          only `browser.open` reads the host database (the workspace's project). Their only caller
          is the CLI (`organon browser ...`, [commands/browser](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/cli/src/commands/browser));
          the desktop's own `browser.*` calls go over Electron IPC, not to host-service, and
          `browser.reload` has no caller. `/browser/:paneId/cdp`
          ([browser-cdp-route.ts](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/runtime/browser-bridge/browser-cdp-route.ts))
          is a WebSocket relay to the bridge's `/panes/:id/cdp`, with a pending buffer (64 frames
          or 4 MiB) and its own close codes. Split, each behind `ORGANON_NEXT_BROWSER=1`, off
          until its switch:
          - [x] 7-6a: the `browser.*` procedures in Rust, with the bridge's error codes and
            messages. Done 2026-12-25, PR: [#523](https://github.com/viko-nexus/organon/pull/523).
          - [x] 7-6b: the `/browser/:paneId/cdp` relay in Rust: `wsAuth` (bearer or `?token=`),
            the bridge's `/panes/:id/cdp?workspaceId&token`, up to 64 frames or 4 MiB buffered
            while it opens (then 1009), 1011 without a bridge or when it fails, 1008 without a
            `workspaceId`. Done 2026-12-25, PR: [#524](https://github.com/viko-nexus/organon/pull/524).
          - [x] 7-6c: switch on, with a dev-app E2E of `organon browser` and `organon browser cdp`.
            The switch is in [#526](https://github.com/viko-nexus/organon/pull/526); E2E open.
        - Survey of 7-7 and 7-8, 2026-12-25, on main `57c67672e2`. Each box is behind its own flag,
          off until its switch.
        - [x] 7-7a: Rust serves `/events` with no upstream, behind `ORGANON_NEXT_EVENTS_DIRECT=1`
          (only with `ORGANON_NEXT_EVENTS` and `ORGANON_NEXT_FILE_EVENTS` on; else it proxies as
          today). Node already sends no event itself: with the relay every broadcast goes to Rust
          ([event-bus.ts L226](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/events/event-bus.ts#L226), [app.ts L211](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/app.ts#L211)), and Rust takes `git:*` and `fs:*` ([front_door.rs L1878](https://github.com/viko-nexus/organon/blob/57c67672e2/app-rs/crates/host/src/front_door.rs#L1878)). Node's
          socket only checks the auth (Bearer or `?token=`, [app.ts L413](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/app.ts#L413)) and stays open. Rust checks
          the same secret itself, keeps the takers and the broadcasts, and drops what no taker
          takes. No replay: the client sends its watches again on each open
          ([eventBus.ts L398](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/workspace-client/src/lib/eventBus.ts#L398)). Size S; risk low to
          medium (auth on the public port, reconnects if close codes differ). 2026-12-25
          ([#530](https://github.com/viko-nexus/organon/pull/530)), off until its switch: the front
          door checks the secret, `pump` runs with no upstream, and the takers and broadcasts are
          as before. Tested with no original listening; no E2E yet.
        - [x] 7-7b (2026-12-26, survey; no code left, [#613](https://github.com/viko-nexus/organon/pull/613)): the event producers still in Node move with their owners: `workspace:naming-failed`
          and the naming rename (7-10), `agent:lifecycle` side effects (7-11),
          `chat:sessions-changed` of Node chats ([app.ts L308](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/app.ts#L308)), `notifications.ts`, the project
          backfill, and `git.ts`'s `git:changed` for refs the watcher cannot see. Size M; risk
          medium (a missing event leaves the UI stale, no data loss).
          Checked 2026-12-26 on `7d19e31880`. Each one has a Rust producer already, or serves only
          Node's own chats:
          - `workspace:naming-failed` and the naming rename: moved with 7-10 (on since switch 4).
          - `agent:lifecycle` side effects: 7-11.
          - `chat:sessions-changed` ([app.ts L318](https://github.com/viko-nexus/organon/blob/7d19e31880/app/packages/host-service/src/app.ts#L318))
            fires for chat-v3's chats only, which are Antigravity's now (D-117). It stays in Node
            until Antigravity moves in [phase 20](phase-20-rust-agent-runtime.md). A Rust chat's
            listing change is told by this host already
            ([bridge.rs L1119](https://github.com/viko-nexus/organon/blob/7d19e31880/app-rs/crates/host/src/bridge.rs#L1119)).
          - `notifications.ts`'s `agent:bindings-changed` for a subagent's hook
            ([notifications.ts L137](https://github.com/viko-nexus/organon/blob/7d19e31880/app/packages/host-service/src/trpc/router/notifications/notifications.ts#L137)):
            `notifications.hook` runs in Rust with the terminals (6-4d-3c), and sends the same event
            ([hook.rs L127](https://github.com/viko-nexus/organon/blob/7d19e31880/app-rs/crates/host/src/terminal_agents/hook.rs#L127)).
          - The project backfill's `project:changed`: in Rust with 7-8b-1
            ([boot_backfill.rs L24](https://github.com/viko-nexus/organon/blob/7d19e31880/app-rs/crates/host/src/procedures/boot_backfill.rs#L24)).
          - `git.ts`'s `git:changed` after a base-ref fetch moved a ref the watcher cannot see
            ([git.ts L211](https://github.com/viko-nexus/organon/blob/7d19e31880/app/packages/host-service/src/trpc/router/git/git.ts#L211)): Rust's
            `git.getStatus` fetches the base ref and sends the same event
            ([git_status.rs L657](https://github.com/viko-nexus/organon/blob/7d19e31880/app-rs/crates/host/src/procedures/git_status.rs#L657)). Node's
            runs only for a call handed back to it.
          - The other producers (`local-workspace-store.ts`, `local-project-store.ts`,
            `tag-folder-store.ts`, `project-deletion.ts`, `workspaces.ts`' create-settled,
            `terminal-agents.ts`) fire only inside Node's own procedures. These run only for a
            call that is handed back, and `/next/stats` showed none of those on install-609.
        - [x] 7-7c: Node's own listeners of the bus: the PR runtime's first sync of a new workspace
          ([app.ts L224](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/app.ts#L224)) and the terminal lifecycle listeners ([event-bus.ts L115](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/events/event-bus.ts#L115)). Not checked yet
          whether Rust has both. Size S; risk low. Checked 2026-12-25 on `7004b63de7`:
          - The PR runtime's listener only hands a `created` workspace to Rust's `created`
            ([pull-requests.ts L371-L390](https://github.com/viko-nexus/organon/blob/7004b63de7/app/packages/host-service/src/runtime/pull-requests/pull-requests.ts#L371-L390),
            [front_door.rs L977](https://github.com/viko-nexus/organon/blob/7004b63de7/app-rs/crates/host/src/front_door.rs#L977)), so Rust needs
            Node to hear the event first. With a new flag `ORGANON_NEXT_PR_CREATED=1` (and
            `ORGANON_NEXT_EVENTS`) Rust follows `workspace:changed` `created` in its own clients'
            queue and Node stops subscribing. PR: [#542](https://github.com/viko-nexus/organon/pull/542). On since 2026-12-25 with switch 3 ([#554](https://github.com/viko-nexus/organon/pull/554), install-554).
          - The terminal lifecycle listeners have no listener outside tests
            ([event-bus.ts L299](https://github.com/viko-nexus/organon/blob/7004b63de7/app/packages/host-service/src/events/event-bus.ts#L299) is the
            only `onTerminalLifecycle` outside `*.test.ts`): nothing to port; they go with 7-7d.
        - [x] 7-7d: delete Node's `EventBus` and the relay, with 7-8d.
          Closed 2026-12-31: `EventBus` and the relay left every build in R5 and R6 ([#686](https://github.com/viko-nexus/organon/pull/686), [#688](https://github.com/viko-nexus/organon/pull/688)).
        - [x] 7-8a: Rust stops waiting for Node, behind `ORGANON_NEXT_SELF_START=1`. The PR runtime
          Closed 2026-12-30: built; it becomes the only mode with host-only in R3 ([retirement package](#retirement-package-d-129-survey-2026-12-30)).
          ([front_door.rs L151](https://github.com/viko-nexus/organon/blob/57c67672e2/app-rs/crates/host/src/front_door.rs#L151)), the terminals ([front_door.rs L166](https://github.com/viko-nexus/organon/blob/57c67672e2/app-rs/crates/host/src/front_door.rs#L166)), account provisioning, the project purge and
          the delete reconcile wait for Node's `health.check` version
          ([front_door.rs L227](https://github.com/viko-nexus/organon/blob/57c67672e2/app-rs/crates/host/src/front_door.rs#L227), [mod.rs L554](https://github.com/viko-nexus/organon/blob/57c67672e2/app-rs/crates/host/src/procedures/mod.rs#L554)); they wait for Rust's
          own migrations instead ([main.rs L203](https://github.com/viko-nexus/organon/blob/57c67672e2/app-rs/crates/host/src/main.rs#L203)), and `health.check`
          answers the version the desktop expects (not checked yet which). Size S to M; risk
          medium (a wrong version makes the desktop restart the host).
          Checked 2026-12-25 at `2325eb5b70`: the desktop's main process only checks `res.ok` of a
          plain GET `/trpc/health.check` ([host-service-utils.ts L70-L98](https://github.com/viko-nexus/organon/blob/2325eb5b70/app/apps/desktop/src/main/lib/host-service-utils.ts#L70-L98)),
          and the renderer compares `health.version` with the app's version
          ([useHostServiceUpdate.utils.ts L17](https://github.com/viko-nexus/organon/blob/2325eb5b70/app/apps/desktop/src/renderer/hooks/host-service/useHostServiceUpdate/useHostServiceUpdate.utils.ts#L17)),
          which is host-service's package.json version. So with the flag, `health.check` and
          `host.info` give that package.json version (built in) once this host's migrations
          succeed, and a plain `health.check` is answered here, not proxied as a probe. The
          reconcile and the purge sweep also wait for these migrations. A first PR sync needs no
          Node: `bridge.rs` calls the Rust runtime for each created workspace. If this host's
          migrations fail or cannot run, it logs one line, `/next/stats` gives
          `migrationFailed: true`, and everything goes back to the original's version path, as
          with the flag off. Flag off until 7-8c.
          PR: [#531](https://github.com/viko-nexus/organon/pull/531).
          Re-checked 2026-12-26 on `bdd106cb80`: no wait on the original's `health.check` was added
          after #531. Every start part that reads the database waits in `database_ready()`, which
          follows the flag ([mod.rs L410](https://github.com/viko-nexus/organon/blob/bdd106cb80/app-rs/crates/host/src/procedures/mod.rs#L410)):
          the PR runtime, the terminals, the reconcile, the purge sweep and the account
          provisioning. The attachment sweep and the naming job do not wait for the original.
          `main.rs` has not changed since #531.
        - [x] 7-8b: Node's boot work in Rust, or dropped by decision: the attachment sweep
          Closed 2026-12-30: 7-8b-1, 7-8b-2 and their switch were installed as install-614 ([retirement package](#retirement-package-d-129-survey-2026-12-30)).
          (7-14, [app.ts L362](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/app.ts#L362), no Rust match), the worktrees' Claude context backfill ([app.ts L401](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/app.ts#L401)), the
          project backfill ([app.ts L372](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/app.ts#L372)), the pty-daemon bootstrap and reaper ([serve.ts L53](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/serve.ts#L53),
          [serve.ts L131](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/serve.ts#L131)), the terminal base env ([serve.ts L39](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/serve.ts#L39)). To drop: the vitals log, the cloud
          relay tunnel ([serve.ts L135](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/serve.ts#L135)) and the self-updater ([serve.ts L152](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/serve.ts#L152)). Size M; risk low to
          medium. At retirement the auth mint's `Undecided` cases (7-15: an `expiresAt` that
          `parse_iso` refuses, or a decrypt failure with the fallback machine id) have no Node to
          go to: they need a real `Date.parse` equivalent in Rust, or a decision on how to treat
          them.
          Surveyed 2026-12-26 on `bdd106cb80`: the desktop runs its own entry,
          [host-service/index.ts](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/apps/desktop/src/main/host-service/index.ts), not
          `serve.ts`.
          - Already in Rust since 6-4c: the pty-daemon bootstrap and the reaper
            ([terminal_layer.rs L447](https://github.com/viko-nexus/organon/blob/bdd106cb80/app-rs/crates/host/src/terminal_layer.rs#L447),
            [reaper.rs L16](https://github.com/viko-nexus/organon/blob/bdd106cb80/app-rs/crates/host/src/terminal/reaper.rs#L16)) and the terminal base
            env ([launch.rs L174](https://github.com/viko-nexus/organon/blob/bdd106cb80/app-rs/crates/host/src/terminal/launch.rs#L174)), which in Node
            are [index.ts L90](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/apps/desktop/src/main/host-service/index.ts#L90) and
            [index.ts L142](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/apps/desktop/src/main/host-service/index.ts#L142).
          - Dropped by decision (D-123): the vitals log
            ([index.ts L143](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/apps/desktop/src/main/host-service/index.ts#L143)), the cloud relay tunnel
            ([index.ts L170](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/apps/desktop/src/main/host-service/index.ts#L170)) and the self-updater,
            which only the standalone `serve.ts` has
            ([serve.ts L152](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/packages/host-service/src/serve.ts#L152)).
          - [x] 7-8b-1 (2026-12-26, off): the project name backfill and the worktrees' Claude context backfill
            ([app.ts L395](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/packages/host-service/src/app.ts#L395),
            [app.ts L424](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/packages/host-service/src/app.ts#L424)) run in Rust
            (`procedures/boot_backfill.rs`) behind `ORGANON_NEXT_BOOT_BACKFILL=1`, off until its
            switch. Node skips both when the flag is set. They run once after `database_ready()`.
            A named row sends `project:changed` `updated` through the bridge. Each worktree uses
            the create's `share_claude_context`. PR: [#611](https://github.com/viko-nexus/organon/pull/611).
          - [x] 7-8b-2 (2026-12-26, off): the auth mint's `Undecided` cases count as no stored
            token, as after a failed read: the file stays in place, the host mints with its boot
            token, and only when the desktop's own read fails too does it show sign-in, as in 7-16's
            respawn path
            (`session_token::load_undecided_as_none`). Behind `ORGANON_NEXT_AUTH_UNDECIDED=1`
            with `ORGANON_NEXT_AUTH_QUARANTINE=1`, off until its switch. PR: [#612](https://github.com/viko-nexus/organon/pull/612).
          - [x] 7-8b switch (2026-12-26, [#614](https://github.com/viko-nexus/organon/pull/614)): `ORGANON_NEXT_BOOT_BACKFILL=1` and `ORGANON_NEXT_AUTH_UNDECIDED=1`
            go into `nextTerminalsEnv` and the coordinator's delete list together, after a
            dev-app E2E. Dev-app E2E 3/3 PASS: a blanked project name is backfilled by Rust and
            reaches the sidebar without reload, Node skips its own; a token file with an
            `expiresAt` only `Date.parse` takes stays in place and the app stays signed in;
            chat and terminal smoke, 175 Rust calls and 0 to Node. Not exercised: sign-in when
            the desktop's own read fails too (local mode signs in again at start). Installed and
            verified as install-614 (signature, bundle hash, local API, chat sessions and profile
            migration PASS; installed UI not checked; `/next/stats` 115 Rust, 1 original).
        - [x] 7-8c: the desktop starts Rust only, behind an off-by-default `next-host-only` file. It
          skips the host-service spawn ([host-service-coordinator.ts L1044](https://github.com/viko-nexus/organon/blob/57c67672e2/app/apps/desktop/src/main/lib/host-service-coordinator.ts#L1044)) and its health poll ([host-service-coordinator.ts L1105](https://github.com/viko-nexus/organon/blob/57c67672e2/app/apps/desktop/src/main/lib/host-service-coordinator.ts#L1105)); without an
          upstream Rust's `fallback` ([front_door.rs L1772](https://github.com/viko-nexus/organon/blob/57c67672e2/app-rs/crates/host/src/front_door.rs#L1772)) answers 503. First list the calls still sent to
          Node with `/next/stats` ([front_door.rs L291](https://github.com/viko-nexus/organon/blob/57c67672e2/app-rs/crates/host/src/front_door.rs#L291)) on the installed app. Full dev-app E2E. Size M; risk
          high (the app may not start; rollback is deleting the file).
          **Owner decision at 7-8c:** after retirement `next-front-door-off` and
          `next-terminals-off` ([next-front-door.ts L7](https://github.com/viko-nexus/organon/blob/57c67672e2/app/apps/desktop/src/main/lib/next-front-door/next-front-door.ts#L7), [next-front-door.ts L10](https://github.com/viko-nexus/organon/blob/57c67672e2/app/apps/desktop/src/main/lib/next-front-door/next-front-door.ts#L10)) have no Node to fall back to; the proposed
          rollback is installing the previous bundle.
          Decided 2026-12-26 (D-124): rollback after retirement is installing the previous bundle.
          Closed 2026-12-31: host-only is the only mode since R3 ([#684](https://github.com/viko-nexus/organon/pull/684)); the file is no longer read.
          - [x] 7-8c-0 (2026-12-26; [#620](https://github.com/viko-nexus/organon/pull/620), [#621](https://github.com/viko-nexus/organon/pull/621); precondition for `next-host-only` outside E2E): what only Node runs for
            a bridge message must be run by this host itself. Under `ORGANON_NEXT_HOST_ONLY=1`
            the bridge fails such a message by its kind (`original_only` in `bridge.rs`) instead
            of dropping it. In this order, checkpoint first because losing one loses data:
            - [x] `checkpoint` (2026-12-26, off; [#620](https://github.com/viko-nexus/organon/pull/620)): Node's `applyCheckpoint`
              ([front-door-bridge.ts L463-L480](https://github.com/viko-nexus/organon/blob/2ce7ad72ae/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L463-L480)).
              Nothing to port: this host takes and settles its own turns' snapshots, and tells
              Node of a turn with `before: null`
              ([checkpoints.rs L217](https://github.com/viko-nexus/organon/blob/0b0db44902/app-rs/crates/host/src/checkpoints.rs#L217)), so Node
              only records the turn's span to see an overlap with its own chats
              ([gitCheckpoints.ts L146-L160](https://github.com/viko-nexus/organon/blob/0b0db44902/app/packages/host-service/src/chat-v3/gitCheckpoints.ts#L146-L160)).
              With no original no chat of its runs, so the message is not failed. The gap was the
              other way: `any_runs` asked Node which of its chats run
              ([checkpoints.rs L110-L121](https://github.com/viko-nexus/organon/blob/0b0db44902/app-rs/crates/host/src/checkpoints.rs#L110-L121)),
              and with no answer counted a row Node left running as running, so every turn beside
              it was shared and its Undo refused. With `ORGANON_NEXT_HOST_ONLY` the bridge
              answers that none of the original's chats runs.
            - [x] `chat` with a terminal (2026-12-26, off; [#621](https://github.com/viko-nexus/organon/pull/621)): Node's `showChat` and its account capture
              ([front-door-bridge.ts L447-L454](https://github.com/viko-nexus/organon/blob/2ce7ad72ae/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L447-L454)).
              With `ORGANON_NEXT_CHAT_BINDINGS` this host writes the binding and ports itself
              (`show_chat`). What was Node's alone are the client events of `showChat`
              ([front-door-bridge.ts L641-L711](https://github.com/viko-nexus/organon/blob/0b0db44902/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L641-L711)): the chat's
              lifecycle as `agent:lifecycle`, or else `agent:bindings-changed`, and
              `agent:bindings-changed` again for a captured account. With host only they are told
              here (`shown_chat_events`), and the `agent:lifecycle` continues the naming job here.
              Without the chat bindings the message still fails by its kind.
              **What is lost:** when `chat_account` finds no account (a home path it does not
              take, a profile list or directory it cannot read, a login file it cannot parse),
              the original captured it instead. With host only the binding has no account, so
              that chat's usage shows "Login unverified" (`getAccountUsageState`,
              [getAccountUsageState.ts L56-L57](https://github.com/viko-nexus/organon/blob/0b0db44902/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/%24workspaceId/hooks/usePaneRegistry/hooks/useAccountUsage/utils/getAccountUsageState/getAccountUsageState.ts#L56-L57)) in its status
              dot, limit notice and session status, and its limit warning cannot match a quota.
              Node reads the same files, so it most likely finds no account either. Not a
              blocker for host only outside E2E: no data is lost and only the usage label is
              wrong.
            - [x] `agentBindings` (2026-12-26, off; [#621](https://github.com/viko-nexus/organon/pull/621)): Node's `terminalAgentStore`
              ([front-door-bridge.ts L504-L510](https://github.com/viko-nexus/organon/blob/2ce7ad72ae/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L504-L510)).
              Nothing to port: the message is this host's bindings copied for Node's own readers
              of its store. With no original no reader runs, so it is not failed.
            - [x] `agentLifecycle` (2026-12-26, off; [#621](https://github.com/viko-nexus/organon/pull/621)): Node's `fanOutAgentLifecycle` (activity, naming, the linked
              task's start; [front-door-bridge.ts L482-L494](https://github.com/viko-nexus/organon/blob/2ce7ad72ae/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L482-L494)).
              `fanOutAgentLifecycle`
              ([fan-out-agent-lifecycle.ts L7-L46](https://github.com/viko-nexus/organon/blob/0b0db44902/app/packages/host-service/src/trpc/router/notifications/fan-out-agent-lifecycle.ts#L7-L46))
              broadcasts the event (told here), stamps the activity (here with
              `ORGANON_NEXT_ACTIVITY`) and continues the naming job (here with
              `ORGANON_NEXT_NAMING`, whose job listens to the `agent:lifecycle` events,
              [workspace_naming.rs L352-L380](https://github.com/viko-nexus/organon/blob/0b0db44902/app-rs/crates/host/src/procedures/workspace_naming.rs#L352-L380)).
              No task start is in it. With host only the message fails by its kind only while
              Rust naming or activity is off.
            - [x] The naming messages when Rust naming is off (2026-12-26, met while `ORGANON_NEXT_NAMING` is on, which `nextTerminalsEnv` sets): `cancelNaming`, `branchChosen`,
              `nameChosen` and `startNaming`
              ([front-door-bridge.ts L420-L433](https://github.com/viko-nexus/organon/blob/2ce7ad72ae/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L420-L433),
              [front-door-bridge.ts L517-L538](https://github.com/viko-nexus/organon/blob/2ce7ad72ae/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L517-L538)). With Rust naming on they are run
              here already.
          - [x] 7-8c-2 (2026-12-26, off): with no original, the bridge still posts every batch to it after this host
            has told the clients
            ([bridge.rs L703](https://github.com/viko-nexus/organon/blob/7d19e31880/app-rs/crates/host/src/bridge.rs#L703)), so each publish waits for
            two failed tries and logs that it was not sent. Behind `next-host-only` the post is
            skipped once the events are told here. Found in the 7-7b survey. Done behind the host
            flag `ORGANON_NEXT_HOST_ONLY=1` (`Bridge::host_only`): the clients are told here and
            nothing is posted; a batch this host cannot tell fails at once instead of waiting on
            no original. A message only the original runs fails by its kind (7-8c-0), and
            `workspace:create-settled` is now told here too (Node skips its copy when published).
            PR: [#617](https://github.com/viko-nexus/organon/pull/617).
          - [x] 7-8c-4 (2026-12-26, off; [#619](https://github.com/viko-nexus/organon/pull/619)): the desktop starts Rust only when the `next-host-only` file is in the app
            home (off by default). It then sets `ORGANON_NEXT_HOST_ONLY=1` and
            `ORGANON_NEXT_HOST_MANIFEST=1` together for the Rust host, never in
            `nextTerminalsEnv`'s default set, and the coordinator deletes both from inherited env
            like the other flags. It skips the host-service spawn and its health poll, and the
            coordinator's adopt and reset track Rust's pid.
            **Condition:** `ORGANON_NEXT_HOST_MANIFEST=1` is never set alone while Node runs. The
            coordinator's adopt reads the manifest's pid at the next desktop start. Its
            `removeManifestIfHeldBy` removes the manifest only when its own child's pid holds it
            ([host-service-coordinator.ts L569-L572](https://github.com/viko-nexus/organon/blob/22c3ed5e3a/app/apps/desktop/src/main/lib/host-service-coordinator.ts#L569-L572)),
            and only `reset` kills the manifest's pid
            ([host-service-coordinator.ts L637-L652](https://github.com/viko-nexus/organon/blob/22c3ed5e3a/app/apps/desktop/src/main/lib/host-service-coordinator.ts#L637-L652)).
            With Rust's pid there while Node runs, adopt would take Rust for host-service and
            reset would kill Rust, leaving Node orphaned.
            The file is not used outside E2E until 7-8c-5 and phase 20 are done.
            Merged 2026-12-26 ([#619](https://github.com/viko-nexus/organon/pull/619)) after QA1's dev-app E2E: checks 1 (start
            host only, with its chat part after the fixes), 3 (fallback), 4 (restart with the file),
            5 (file removed) and 6 (a default-flag create settles once) pass; the E2E found the
            CORS preflight and the missing `chat.db`, both fixed in #619. Checks 2, 7 and 8 were
            not run and move to 7-8c-5.
            `ORGANON_NEXT_SELF_START=1` is set with the other two, the Rust host takes no upstream
            with `ORGANON_NEXT_HOST_ONLY` and refuses to start with one, and with no upstream it
            answers 503 for what only Node answers, with no network call. It also answers
            host-service's `cors()` itself (`host_only_cors`): every preflight 204 with the same
            origins, methods and headers, and every answer its allowed origin; QA1's first E2E
            found every renderer call blocked by a 503 preflight without it. Its rerun found
            `chat.db` never made on a host that ran host only: host-service makes it on its first
            chat (`createChatDb`), so with no host-service the chats could not be written, a
            create was refused ("Native create ownership could not be confirmed") and
            `listSessions` got 503. With host only this host now creates and migrates `chat.db`
            from `ORGANON_CHAT_V3_MIGRATIONS` before its chats start (`migrate_chat_db`), and
            `discoverSessions` for a harness it does not run answers
            `{supported: false, sessions: []}`. If it does not answer
            in time, the coordinator kills it, removes the manifest only when Rust's pid holds
            it, logs one line, and starts host-service with the front door, without trying host
            only again in that session. Rust's pid is the instance's, so a crash after it ran
            goes through the same respawn as host-service (7-16 `AUTH_RESPAWN` included), with
            Rust as the only child; the E2E checks that path.
            With host only, Antigravity chats cannot run until phase 20 moves them out of Node's
            chat-v3. The E2E also runs a create from the new-workspace screen with the default
            flags (host only off) and sees the pending create settle at once, since
            `workspace:create-settled` is now told by the Rust host (#617).
          - [x] 7-8c-5: what QA1's 7-8c-4 E2E left open. The `next-host-only` file stays for E2E
            only until this item and phase 20 (Antigravity's chats) are done.
            Closed 2026-12-31: overtaken by the retirement package; the `next-host-only` file is gone.
            - [x] E2E check 2: chats a restart cut off are offered again with host only (7-8c-3).
              Closed 2026-12-31: retirement E2E run 1 check 2 (host only is the only mode).
            - [x] E2E check 7: an Antigravity chat with host only fails visibly instead of
              hanging (it has no runner until phase 20).
              Closed 2026-12-31: overtaken; Antigravity chats run in Rust since phase 20 (retirement E2E check 3).
            - [x] E2E check 8: back to normal mode on the `chat.db` this host made; host-service
              opens it and its migrations are already applied.
              Closed 2026-12-31: overtaken; there is no normal mode to go back to. Retirement E2E check 4 ran install-680 on databases Rust wrote.
            - [x] N1 (found in check 1): with host only, a create this host does not start (its
              Closed 2026-12-30: fixed in #622, and 7-r8a deleted the Node create hand-off ([retirement package](#retirement-package-d-129-survey-2026-12-30)).
              native start leaves it to Node: a gateway agent, the resume of a Node chat, a
              harness it does not run such as Antigravity) was forwarded to no original and got
              503 "no original host-service runs"; the renderer retried it 15 times, the pane
              stayed "running" and Stop did not end it. Fixed ([#622](https://github.com/viko-nexus/organon/pull/622)): such a create
              is answered as Node's router answers a failed start, an `INTERNAL_SERVER_ERROR`
              with tRPC data, which the pane shows without retrying (`createWhenReachable` stops
              on a `TRPCClientError` with data), in the native router and without one. Needs
              the E2E rerun.
            - [x] N1-b (found in the 7-8c-5 rerun, also in normal mode): after #622 a create
              Closed 2026-12-30: fixed in #623, installed as install-624 ([retirement package](#retirement-package-d-129-survey-2026-12-30)).
              this host does not start still went out again every ~5 s with a new command id.
              The pane's auto-start effect checked no failure
              ([AcpChatPane.tsx L376-L379](https://github.com/viko-nexus/organon/blob/95258d7442/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/ChatPane/components/AcpChatPane/AcpChatPane.tsx#L376-L379)),
              and its `start` is new on each render of the chat pane, whose `onSessionCreated`
              is an inline function
              ([ChatPane.tsx L281](https://github.com/viko-nexus/organon/blob/95258d7442/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/ChatPane/ChatPane.tsx#L281)),
              so every failed create in any mode was sent again on the next render and its
              error screen was cleared. Fix ([#623](https://github.com/viko-nexus/organon/pull/623)): `useAutoStartChat` starts a
              pane once per harness and agent session to resume; after a failure it waits for
              the user (Start new) or a new agent session. Not host-only; ships in the next
              install after its E2E.
            - [ ] (moved) N2 (found in the 7-8c-5 rerun, check 7): a workspace create with an
              Antigravity chat and a prompt opened no pane and showed no error. With host only,
              the chat launch this host does not start went to `launchAgents` on no original and
              came back `{ ok: false, error: "Could not confirm that the agent started" }`; the
              renderer drops every failed launch, in any mode
              ([appendLaunchesToPaneLayout.ts L63](https://github.com/viko-nexus/organon/blob/95258d7442/app/apps/desktop/src/renderer/stores/workspace-creates/appendLaunchesToPaneLayout.ts#L63)).
              Fix ([#624](https://github.com/viko-nexus/organon/pull/624)):
              Moved 2026-12-31 to the next phase's follow-ups: workspace-create launches run in Rust since R2 ([#685](https://github.com/viko-nexus/organon/pull/685)), but an Antigravity create with a prompt was not rerun.
              - With host only, the bridge posts no call, and a launch this host does not start
                answers `{ ok: false, error, notStarted: true }`.
              - The new optional `notStarted` marks a failure that surely started nothing. Rust
                and Node set it for a refused or failed start, not for a lost answer or a prompt
                that failed after the start. A result without it counts as unknown.
              - The renderer opens such a chat launch as a chat with no session, its agent and its
                prompt kept as the pending prompt: one start, then the error screen; Start new
                sends the prompt.
              - An unknown outcome starts nothing and shows one toast that says the start could
                not be confirmed, with Copy prompt. Failed terminal launches stay as before.
              - A launch with attachments is not opened again (the pane keeps only the prompt);
                it gets the toast. A create here that panicked counts as unknown, since it may
                have committed its chat.
              - Accepted gap (QA2 review): a launch whose chat row was never written because the
                journal write failed after the agent started may still read as not started.
            - [x] N3 (found in the N2 E2E, normal mode, also O3): on a fresh data folder the
              Closed 2026-12-30: fixed in #626; Rust migrates `chat.db` in every mode ([retirement package](#retirement-package-d-129-survey-2026-12-30)).
              first chat failed with 409 "Native create ownership could not be confirmed", and the
              front door logged "could not open …/chat.db for writing" at start. 7-8c-4 made the
              Rust host create `chat.db` only with host only. Fix ([#626](https://github.com/viko-nexus/organon/pull/626)): the Rust
              host creates and migrates `chat.db` at start in every mode. With host-service at the
              same time:
              - Rust takes the write lock (`BEGIN IMMEDIATE`) before it reads the applied set, so
                it never applies a migration host-service applied.
              - host-service's drizzle migrator reads its last migration before its own
                transaction, so a migration Rust committed in between runs again and fails
                ("already exists") and rolls back. `createChatDb` now runs the migrator once more,
                which reads the new last migration and applies nothing.
              - The chat migrations' `when` values are in order, so drizzle's last-migration rule
                and Rust's applied set agree on every database.
              Fresh-folder run of the debug host in normal mode: "applied 7 chat database
              migration(s)", 7 rows in `__drizzle_migrations`, no `chat.db` error in the log.
            - Check 1 of the N2 E2E (4 Claude creates in 8 s) is the pane's recovery as designed,
              not a loop: the create succeeded, the agent exited with code 1 (dead), and the pane
              restarts a dead chat up to `MAX_RECOVERIES` (3) times with back-off
              ([AcpChatPane.tsx L1109-L1123](https://github.com/viko-nexus/organon/blob/9e347f3768/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/ChatPane/components/AcpChatPane/AcpChatPane.tsx#L1109-L1123)),
              then shows "This chat was stopped." with Resume. 1 + 3 = 4 creates.
          - [x] 7-8c-3 (2026-12-26, off): `sessions.closedMidTurn` and its two answers are Node's: Node lists its own
            cut-off chats and adds this host's from `/next/chats/cut-off`
            ([sessions.ts L30-L37](https://github.com/viko-nexus/organon/blob/7d19e31880/app/packages/host-service/src/trpc/router/sessions/sessions.ts#L30-L37),
            [front_door.rs L886](https://github.com/viko-nexus/organon/blob/7d19e31880/app-rs/crates/host/src/front_door.rs#L886)). With host only the
            call gets 503, and the renderer reads an error as no cut-off chats
            ([InterruptedChatsPrompt.tsx L17](https://github.com/viko-nexus/organon/blob/7d19e31880/app/apps/desktop/src/renderer/routes/_authenticated/components/InterruptedChatsDialog/components/InterruptedChatsPrompt/InterruptedChatsPrompt.tsx#L17)),
            so a Rust chat cut off by a restart is not offered again. This host answers the three
            calls from its own list behind `next-host-only`. Antigravity's chats run in Node's
            chat-v3, so they do not run at all with host only until phase 20 moves them; the
            `next-host-only` file is for E2E until then.
            Done behind `ORGANON_NEXT_HOST_ONLY=1`: this host answers the list (5 s, as
            `queryProcedure`) and both answers from its own cut-off chats
            (`sessions::cut_off`). With the same flag the chats the original runs count as none,
            instead of an ask that fails and hands every `sessions.*` call back to no original.
            PR: [#618](https://github.com/viko-nexus/organon/pull/618).
          - [x] 7-8c-1 (2026-12-26, off; `host_manifest.rs` behind `ORGANON_NEXT_HOST_MANIFEST=1`, and Node's entry skips its claim with the flag; [#615](https://github.com/viko-nexus/organon/pull/615)): the Rust host writes and claims the host manifest itself, with its own
            pid and port, before the desktop starts Rust only. Today only Node's desktop entry
            writes it, after its port answers, and claims it again every 15 s
            ([index.ts L154](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/apps/desktop/src/main/host-service/index.ts#L154),
            [index.ts L164](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/apps/desktop/src/main/host-service/index.ts#L164),
            [index.ts L228](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/apps/desktop/src/main/host-service/index.ts#L228)). The format must stay
            the same for the desktop and the CLI: `<home>/host/<organizationId>/manifest.json`, mode
            0600, written to a temp file and renamed, with `pid`, `endpoint`, `authToken`,
            `startedAt` and `organizationId`
            ([host-service-manifest.ts L28-L68](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/apps/desktop/src/main/lib/host-service-manifest.ts#L28-L68),
            CLI [manifest.ts L45-L61](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/packages/cli/src/lib/host/manifest.ts#L45-L61)). The
            coordinator's adopt logic reads the port from `endpoint` and checks health with
            `authToken`; on a reset it SIGKILLs the manifest's `pid`
            ([host-service-coordinator.ts L919-L958](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/apps/desktop/src/main/lib/host-service-coordinator.ts#L919-L958),
            [host-service-coordinator.ts L637-L652](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/apps/desktop/src/main/lib/host-service-coordinator.ts#L637-L652)).
            The yield rule applies too: a live, healthy holder keeps the manifest
            (`shouldYieldManifest`). Exact rules (QA of #611):
            - the desktop's `readManifest` refuses the file unless `pid` and `startedAt` are
              numbers and `endpoint`, `authToken` and `organizationId` are strings;
            - `endpoint` has an explicit port, since `Number(new URL(endpoint).port)` must be
              a valid port;
            - the folder is made with mode 0700;
            - today the endpoint written is `HOST_SERVICE_PUBLIC_ENDPOINT`, the front door,
              next to Node's pid
              ([index.ts L146-L153](https://github.com/viko-nexus/organon/blob/bdd106cb80/app/apps/desktop/src/main/host-service/index.ts#L146-L153)).
        - [x] 7-8d: switch on, then retire: host-service leaves the bundle with the off files'
          fallbacks, the `EventBus` and the relay (7-7d); a failed migration stops the host and
          shows the error, where today it is only logged. Size L, mostly deletion; risk high. The
          Milestone B gate.
          To decide before retirement (QA of [#552](https://github.com/viko-nexus/organon/pull/552), 2026-12-25): an import at the
          cap with no resting chat to stop still goes to Node, past the cap
          ([import.rs L57-L59](https://github.com/viko-nexus/organon/blob/a0ea780536/app-rs/crates/host/src/native_chat/import.rs#L57-L59));
          once Node is gone it needs a refusal of its own.
          Closed 2026-12-31: done as the retirement package R3 to R6 ([#684](https://github.com/viko-nexus/organon/pull/684) to [#688](https://github.com/viko-nexus/organon/pull/688)), installed as install-688.
        - [x] 7-9: chat checkpoints of Rust chats (capture, turn start, turn end) run in Node's
          Closed 2026-12-30: nothing was ported; Rust sends no checkpoint since 7-r8a, and the no-op case goes with the bridge in R5 ([retirement package](#retirement-package-d-129-survey-2026-12-30)).
          `applyCheckpoint` ([front-door-bridge.ts L446](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L446), [front-door-bridge.ts L555](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L555)).
          Survey 2026-12-25 on `b6937f4605`: nothing to port. Rust takes its own chats' snapshots
          and Undo since 2026-12-16 ([checkpoints.rs L1-L3](https://github.com/viko-nexus/organon/blob/b6937f4605/app-rs/crates/host/src/checkpoints.rs#L1-L3),
          `capture` [L222](https://github.com/viko-nexus/organon/blob/b6937f4605/app-rs/crates/host/src/checkpoints.rs#L222), `turn_settled`
          [L244](https://github.com/viko-nexus/organon/blob/b6937f4605/app-rs/crates/host/src/checkpoints.rs#L244)), and reads what ran beside a
          turn from `chat.db` ([L125](https://github.com/viko-nexus/organon/blob/b6937f4605/app-rs/crates/host/src/checkpoints.rs#L125)). The bridge
          only tells host-service of a Rust turn's start and end ([L208-L217](https://github.com/viko-nexus/organon/blob/b6937f4605/app-rs/crates/host/src/checkpoints.rs#L208-L217)),
          so that Node's own chats can mark a turn that overlapped one as shared
          ([gitCheckpoints.ts L103](https://github.com/viko-nexus/organon/blob/b6937f4605/app/packages/host-service/src/chat-v3/gitCheckpoints.ts#L103),
          [L146-L171](https://github.com/viko-nexus/organon/blob/b6937f4605/app/packages/host-service/src/chat-v3/gitCheckpoints.ts#L146-L171)). Rust
          never sends the bridge's `capture` step. The tell, and the bridge's `checkpoint` handling,
          go once Node runs no chat (Antigravity, phase 20), with 7-8d.
        - [x] 7-10: workspace AI naming jobs: `startNaming`, `cancelNaming`, `branchChosen`,
          Closed 2026-12-30: 7-10a to 7-10e are done and switched (install-609) ([retirement package](#retirement-package-d-129-survey-2026-12-30)).
          `nameChosen` ([front-door-bridge.ts L403](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L403), [front-door-bridge.ts L499](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L499)).
          Survey 2026-12-25 at `a0ea780536`:
          - The job ([workspace-naming-job.ts L146-L245](https://github.com/viko-nexus/organon/blob/a0ea780536/app/packages/host-service/src/trpc/router/workspace-creation/utils/workspace-naming-job.ts#L146-L245))
            keeps its state in memory ([workspace-naming-state.ts L15](https://github.com/viko-nexus/organon/blob/a0ea780536/app/packages/host-service/src/workspaces/workspace-naming-state.ts#L15)),
            one queued job per workspace that a rename or checkout cancels and waits for, and up
            to 3 attempts (L36). A vague prompt gets a title now and its branch after the agent's
            first reply. With no names, the first attempt takes the title derived from the prompt.
            When an agent that can name gives up, the job sends `workspace:naming-failed` (L216).
          - Model: the launch agent's own headless CLI (`nonInteractiveCommand`) with a small model
            from `NAMING_SMALL_MODELS` ([ai-workspace-names.ts L189-L230](https://github.com/viko-nexus/organon/blob/a0ea780536/app/packages/host-service/src/trpc/router/workspace-creation/utils/ai-workspace-names.ts#L189-L230)):
            claude `haiku`, codex `gpt-5.6-luna`, gemini `gemini-2.5-flash`, vibe `devstral-small`;
            the other presets with a headless command (18 built-in presets in all) run on their default model. It
            runs in a login shell in a scratch folder without `ANTHROPIC_API_KEY` or
            `OPENAI_API_KEY` ([headless-agent.ts L38-L43](https://github.com/viko-nexus/organon/blob/a0ea780536/app/packages/host-service/src/trpc/router/workspace-creation/utils/headless-agent.ts#L38-L43)), with a
            20 s timeout and no quota check. The memory review in Rust differs: `one_shot` names only
            claude (`haiku`, tools off), codex (`gpt-5.6-luna`, read-only), agy and opencode
            ([review.rs L276](https://github.com/viko-nexus/organon/blob/a0ea780536/app-rs/crates/host/src/memory/review.rs#L276)), and it skips an agent `at_limit`
            (L147). Decided 2026-12-25: parity, because a port must not narrow the feature. The
            port keeps Node's table, `NAMING_SMALL_MODELS` and the presets with a headless command,
            in its own per-preset table, with the same scratch folder, env stripping and 20 s
            timeout. It reuses `one_shot`'s process plumbing (`review::run`).
          - Trigger: `fanOutAgentLifecycle` calls `continueWorkspaceNaming` on every lifecycle event
            ([fan-out-agent-lifecycle.ts L66](https://github.com/viko-nexus/organon/blob/a0ea780536/app/packages/host-service/src/trpc/router/notifications/fan-out-agent-lifecycle.ts#L66)):
            a `Start` runs a first attempt that never ran, and a `Stop` retries with its `preview` as
            the agent's reply ([workspace-naming-job.ts L291](https://github.com/viko-nexus/organon/blob/a0ea780536/app/packages/host-service/src/trpc/router/workspace-creation/utils/workspace-naming-job.ts#L291)).
          - Rename: in the commit lock, `git branch -m` to `<name>-<id8>` under the old branch's
            prefix, deduplicated against the repo's branches, then the row's name, branch and naming
            state, and a git status mark (L247). The prompt's GitHub links (at most 2) add the
            issue's title and body ([naming-links.ts L56](https://github.com/viko-nexus/organon/blob/a0ea780536/app/packages/host-service/src/trpc/router/workspace-creation/utils/naming-links.ts#L56)).
          Split, each behind `ORGANON_NEXT_NAMING=1`, off until its switch; with it this host answers
          `startNaming`, `cancelNaming`, `branchChosen` and `nameChosen` itself:
          - [x] 7-10a: the job: state, the queue with cancel and wait, the attempt policy, the model
            call with Node's per-preset table, the prompt title, the title write and
            `workspace:naming-failed` (7-7b). Added over Node: an agent with quota data that is
            `at_limit` is skipped, so naming never spends quota a limit has closed; it gets the
            prompt's title. Runs with `ORGANON_NEXT_NAMING=1` and `ORGANON_NEXT_EVENTS=1`
            (`procedures/workspace_naming.rs`): `startNaming` stays here, and `cancelNaming`,
            `branchChosen` and `nameChosen` run here and still go to Node, whose own job may name
            a workspace Node created. A cancel stops the CLI run; a write that has begun finishes
            first, and `cancelNaming` waits for it. Until 7-10c the job only retitles. Tests use a
            fake CLI on a scratch database only. PR: [#558](https://github.com/viko-nexus/organon/pull/558). Merged, off (in install-554).
          - [x] 7-10b: the trigger from this host's own lifecycle events (`Start`, `Stop` with
            `preview`), so Node's `continueWorkspaceNaming` finds nothing for these workspaces.
            The job listens to the client event stream (`door.events`) for `agent:lifecycle`.
            Each event is there once: this host sends its terminals' hooks itself, and the
            original relays the rest to `/next/events`, its own agents' and the Rust chats' that
            `showChat` fans out. So an agent the original runs (Antigravity) continues a
            workspace this host created. A `Start` runs a first attempt that never ran, and a
            `Stop` retries with its preview as the agent's reply (an empty preview is none),
            queued behind a running attempt. A listener that falls behind the stream's 4096
            events loses the ones it missed. An archive (`deleted`) drops
            the naming owed. QA1's 7-10a nits: the started set is gone, and a job that ends for
            good drops its workspace (a `startNaming` sent after that would start again; the
            creates send it once per new row). Tests check that the provider keys are removed,
            that the 20 s timeout stops the CLI and its child, and that a cancel during a blocked
            write waits for it (scratch WAL database). PR: [#567](https://github.com/viko-nexus/organon/pull/567). Merged, off.
          - [x] 7-10c: the branch rename, in two parts, one PR (2026-12-26):
            - [x] 7-10c-1 (2026-12-26): the git parts (`procedures/workspace_naming/branch.rs`). The probe
              checks that the worktree is on the branch, which tracks nothing and has no
              namesake on any remote; a failed git says nothing, so the attempt counts as
              failed. The target is `<name>-<id8>` under the old branch's prefix, unused by the
              repository's other branches. `git branch -m` does the rename. Each git gets the
              worker pool's 10 s limit, which `git_write::run` lacks.
            - [x] 7-10c-2 (2026-12-26): the attempt calls them. The probe runs only while the row's branch is
              still the one the create made (a branch the user chose clears it). The rename, the
              row's name and branch, a `gitStatus` mark and `updated` happen in the commit lock.
              A failed rename still writes the title. Tests use a scratch repo, a bare remote on
              disk, a fake CLI, a scratch database and a bridge stand-in. Known limit, as in Node:
              a rename git takes whose row write then fails leaves the row on the old branch
              until the pull request runtime's next sync of that workspace, which writes the
              row's branch from HEAD ([mod.rs L792](https://github.com/viko-nexus/organon/blob/b29d701980/app-rs/crates/host/src/pull_request_runtime/mod.rs#L792)):
              on the git watcher's change, or the 5-minute sweep ([mod.rs L35](https://github.com/viko-nexus/organon/blob/b29d701980/app-rs/crates/host/src/pull_request_runtime/mod.rs#L35)).
              PR: [#606](https://github.com/viko-nexus/organon/pull/606). Merged, off.
          - [x] 7-10d (2026-12-26): the prompt's GitHub links, through this host's GitHub calls
            (`procedures/workspace_naming/links.rs`). At most two references: full github.com
            issue and pull request URLs, and a bare `#123` when the project's live remote is on
            GitHub. Each is looked up with `issues.get` through `github.rs`'s client and token,
            within 3 s. Each answer adds the issue's title (300) and body (1,200) to the prompt
            as `<linked-issues>`, before the agent's reply. A failed or late lookup is left out.
            Tests use a GitHub stand-in on 127.0.0.1 and a fake token. PR: [#608](https://github.com/viko-nexus/organon/pull/608), which replaces #607.
          - [x] 7-10e (2026-12-26): the switch. `ORGANON_NEXT_NAMING=1` goes into
            `nextTerminalsEnv` with switch 4, beside `ORGANON_NEXT_EVENTS`, and into the
            coordinator's delete list. Dev-app E2E 2026-12-26 on b109422cd6 with a fake agent CLI
            and a fake GitHub: PASS (title and branch rename, prefix, vague-guess retry on Stop, a
            chosen or pushed branch kept, an issue link in the prompt, a `..` link never asked),
            local evidence `~/.organon/e2e-ui-followup-evidence/phase-13-switch-4-2026-12-26/` (not in git).
        - [x] 7-11: `fanOutAgentLifecycle`'s side effects (activity, naming, task start), `showChat`
          Closed 2026-12-30: 7-11a, 7-11b and 7-11c are switched; the last mirrors go in R4 and R5 ([retirement package](#retirement-package-d-129-survey-2026-12-30)).
          and the bindings and git status mirrors ([front-door-bridge.ts L465](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L465), [front-door-bridge.ts L430](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L430), [front-door-bridge.ts L390](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L390),
          [front-door-bridge.ts L486](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L486)).
          Survey 2026-12-25 at `21bd08fbd7`: a Rust chat's state goes Rust → Node `showChat`
          ([front-door-bridge.ts L590-L654](https://github.com/viko-nexus/organon/blob/21bd08fbd7/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L590-L654))
          → Node's `terminalAgentStore` → back to Rust ([hand-to-rust.ts L31-L61](https://github.com/viko-nexus/organon/blob/21bd08fbd7/app/packages/host-service/src/terminal/hand-to-rust.ts#L31-L61)),
          and Node keeps its own copy for its readers. `fanOutAgentLifecycle`
          ([fan-out-agent-lifecycle.ts L39-L86](https://github.com/viko-nexus/organon/blob/21bd08fbd7/app/packages/host-service/src/trpc/router/notifications/fan-out-agent-lifecycle.ts#L39-L86))
          runs for Rust terminals and Rust chats: the broadcast (Rust already sends it), the
          activity touch, the naming trigger (7-10) and `task.start`. Split, each behind its own
          flag, off until its switch:
          - [x] 7-11a: the activity touch (`touchLocalWorkspaceActivity`, 30 s throttle,
            `workspace:changed`) in Rust for Rust terminals and chats; Node's fan-out skips only
            that part. Behind `ORGANON_NEXT_ACTIVITY=1`, off until its switch: the bridge stamps
            `lastActivityAt` for each `agentLifecycle` message and each `chat` message with a
            lifecycle event before it sends them, with the original's rules (a live workspace,
            30 s throttle, the event's time), and adds the workspace's `updated` change right
            after the event. Node's `fanOutAgentLifecycle` gets `{ touch: false }` for those two
            paths only; Antigravity's chats in Node still touch there. The switch adds the flag
            to `nextTerminalsEnv` and the coordinator's delete list.
            PR: [#545](https://github.com/viko-nexus/organon/pull/545). On since 2026-12-25 with switch 3 ([#554](https://github.com/viko-nexus/organon/pull/554), install-554).
          - [x] 7-11b: a Rust chat's binding and ports go into the Rust layer directly, without
            the round trip through Node; a slim message keeps Node's copy for its readers.
            Behind `ORGANON_NEXT_CHAT_BINDINGS=1`, off until its switch: as the bridge sends a
            `chat` message, it writes what Node's `showChat` wrote through its terminal calls
            (`recordEvent`, `updateChat`, `endChat`, `portsChat`, `portsUpsert`,
            `portsUnregister`) into this host's store and port scanner itself. Node still writes
            its own copy from the same `chat` message, which already carries all its readers read
            (`getChat`, `hasChat`, `terminalOfChat`, `getChatOrTerminalAgent`, the lists), with
            the store class's own methods, and forwards nothing back; the session account it
            captures still goes to Rust (7-11c). Known gap: Node skips a Rust chat while one of
            its own (Antigravity) holds the terminal, and Rust does not know that, until
            Antigravity moves (phase 20). The switch adds the flag to `nextTerminalsEnv` and the
            coordinator's delete list. PR: [#549](https://github.com/viko-nexus/organon/pull/549). On since 2026-12-25 with switch 3 ([#554](https://github.com/viko-nexus/organon/pull/554), install-554).
          - [x] 7-11c (2026-12-26): `captureSessionAccount` in Rust, and `task.start` dropped by decision:
            `ctx.api` is the app's own local API at `http://127.0.0.1:4890/api/trpc`
            ([createApiClient.ts L63](https://github.com/viko-nexus/organon/blob/21bd08fbd7/app/packages/host-service/src/api/createApiClient/createApiClient.ts#L63),
            [env.main.ts L21](https://github.com/viko-nexus/organon/blob/21bd08fbd7/app/apps/desktop/src/main/env.main.ts#L21)), which has no `task.*`
            procedure ([local-api/procedures.ts L69-L132](https://github.com/viko-nexus/organon/blob/21bd08fbd7/app/apps/desktop/src/main/lib/local-api/procedures.ts#L69-L132)),
            so the call never reaches a hosted service and always fails. The fan-out's
            `markLinkedTaskStarted` is removed (D-121, PR [#539](https://github.com/viko-nexus/organon/pull/539)); `captureSessionAccount`
            is the only part of 7-11c left. The same dead call in `workspace.update` and the
            workspace create goes when those move.
            - [x] 7-11c-2: a terminal agent's `Attached` hook captures its session's account in
              Rust behind `ORGANON_NEXT_SESSION_ACCOUNT=1`, off until its switch, instead of the
              call to Node's `/front-door/session-account`. It reuses the Usage page's reads
              (6-3a): the Claude profiles and Codex homes, the API billing marker and the login
              files (`~/.claude.json` or the profile's `.claude.json`, a Codex home's
              `auth.json`), and hashes the login as `readAccountIdentity` does. A case it does
              not model (a relative folder, a state file serde_json refuses, a home not in
              `path.join` form) still goes to Node. Left in Node: the account of a Rust chat,
              which `showChat` captures (moves with 7-11b), and Node's own chats and terminals,
              which retire with Node. PR: [#559](https://github.com/viko-nexus/organon/pull/559). Merged, off (in install-554).
            - [x] 7-11c-3: a Rust chat's account, which Node's `showChat` captured, is captured
              in Rust when the chat takes its terminal with a login, behind
              `ORGANON_NEXT_SESSION_ACCOUNT=1` with `ORGANON_NEXT_CHAT_BINDINGS=1`, off until their
              switch. Rust writes it into its layer and sends it as `terminal.account` (null for no
              login), and Node writes that into its copy instead of capturing. A login the port
              leaves to Node has no `account`, and Node captures it as before. PR: [#560](https://github.com/viko-nexus/organon/pull/560). Merged, off (in install-554).
            - Switch 4 puts `ORGANON_NEXT_SESSION_ACCOUNT=1` into `nextTerminalsEnv` beside
              `ORGANON_NEXT_CHAT_BINDINGS` and into the coordinator's delete list. Dev-app E2E
              2026-12-26 with a fake login file: a Rust terminal agent's `Attached` hook gives the
              fake account through `usage.sessionAccount`, PASS, local evidence `~/.organon/e2e-ui-followup-evidence/phase-13-switch-4-2026-12-26/` (not in git). Skipped: a
              Rust chat's account, since only a Claude or Codex chat has a login and that needs
              the real ACP translator.
          - The mirrors for Node's own readers (`agentBindings`, `gitStatus`) go with 7-8d, when
            those readers go.
        - [x] 7-12: the workspace-destroy lock (claim, check, release, `closeChats`) lives in
          Node's memory ([front-door-bridge.ts L784](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L784)).
          Behind `ORGANON_NEXT_DESTROY_LOCK=1`, off until its switch: the Rust host holds the
          guard in its own memory (`WorkspaceLock` in `bridge.rs`, with Node's rules: one claim
          per workspace, the same claim and kind claimed again renews its 10-minute lapse, the
          other kind is busy). Rust's own deletes and restores claim, check and release it there
          without a call to Node. Node's own deletes, restores and startup reconcile claim it at
          the new `POST /next/workspace-lock` (`setRustWorkspaceLock`), so both hosts still
          share one guard; `claimWorkspaceRestore` became async for that. `closeChats` still
          goes to Node over the bridge, for the chats Node runs (Antigravity) until phase 20.
          A claim Node holds is claimed again with its own id every 2 minutes until released,
          and a claim whose answer timed out is sent once more with the same id. The switch must
          add `ORGANON_NEXT_DESTROY_LOCK` together with `ORGANON_NEXT_WORKSPACE_CLEANUP` (already
          on) to `nextTerminalsEnv` and to the coordinator's delete list.
          PR: [#535](https://github.com/viko-nexus/organon/pull/535). On since 2026-12-25 with switch 3 ([#554](https://github.com/viko-nexus/organon/pull/554), install-554).
        - [x] 7-13: the first agents of a workspace create, for agents Node runs ([front-door-bridge.ts L826](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/front-door-bridge/front-door-bridge.ts#L826)).
          Behind `ORGANON_NEXT_FIRST_AGENTS=1`, off until its switch: `dispatchSugarAgents` is one
          `agents.run` per launch, so a create runs each launch through this host's own
          `agents.run` first and sends only the ones it hands back to Node, then puts the results
          back in order. Left for Node: chat launches (`surface: "chat"`, which Node's chat runtime
          hands to Rust for the agents Rust runs), launches into a session workspace, and launches
          Rust's `agents.run` cannot build. PR: [#538](https://github.com/viko-nexus/organon/pull/538). On since 2026-12-25 with switch 3 ([#554](https://github.com/viko-nexus/organon/pull/554), install-554). A create from the UI still goes to Node until F1 (switch 3).
        - [x] 7-13b: a create's first chat launches (`surface: "chat"`) for agents this host runs
          start in its own `sessions.create` (7-3), not through Node's `launchChatAgent`, so the
          host-side checks of a chat launch (phase 23 step 1d, `check_launches`) live in Rust.
          Behind `ORGANON_NEXT_FIRST_AGENTS=1` with `ORGANON_NEXT_CHAT_DIRECT=1`: the front door
          hands its chats to a `workspaces.create*` call, and the launch's answer is
          `launchChatAgent`'s (the chat's terminal, `chatSessionId`, `chatAgentId`). Left for
          Node: chat launches for agents Node runs (Antigravity until phase 20), launches with
          attachments or a mode, session workspaces, and an empty agent table, as `sessions.create`
          hands those back. PR: [#546](https://github.com/viko-nexus/organon/pull/546). On since 2026-12-25 with switch 3 ([#554](https://github.com/viko-nexus/organon/pull/554), install-554). A create from the UI still goes to Node until F1 (switch 3).
        - [x] 7-14: the attachment store sweep ([app.ts L362](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/app.ts#L362)); with 7-8b.
          Behind `ORGANON_NEXT_ATTACHMENT_SWEEP=1`, off until its switch: Rust runs
          `sweepAttachmentStore` ([sweep.ts](https://github.com/viko-nexus/organon/blob/2325eb5b70/app/packages/host-service/src/trpc/router/attachments/sweep.ts))
          at start and every 24 hours, and host-service runs neither. Same rules: each entry of
          the store root except `.by-file-id`, removed when its `lastUsedAt` is over 30 days old
          (its file-id index entry first, then renamed to `.sweeping-<id>` and deleted),
          stamped with now when it has none, and `.sweeping-` leftovers deleted. One lock in
          Rust covers the check and rename and Rust's own hand-outs, as Node's one event loop
          does. A hand-out that Node still makes (Antigravity's chat-v3, a call Rust hands back)
          is outside that lock, so the sweep reads the renamed entry again and puts it back when
          it was stamped in between; its file-id index entry goes only after that. Unlike Node,
          an entry with a `lastUsedAt` that is not a number is left in place. PR: [#533](https://github.com/viko-nexus/organon/pull/533). On since 2026-12-25 with switch 3 ([#554](https://github.com/viko-nexus/organon/pull/554), install-554).
        - [x] 7-15: the auth-token quarantine that 6-5g left to Node, behind a new flag
          `ORGANON_NEXT_AUTH_QUARANTINE=1`, off until its switch. With it the mint reads
          `auth-token.enc` as `loadToken` does: an unusable file (not a file, not decrypted or
          parsed) is renamed to `<file>.corrupt-<ms>-<uuid>`, a good one gets mode 0600, and after
          any failure the host mints from its boot `AUTH_TOKEN`. Only what both hosts call unusable
          moves; an `expiresAt` that `parse_iso` refuses and `Date.parse` may take, or a decrypt
          failure with the fallback machine id, still goes to Node unmoved. Like `loadToken`, this
          takes no auth lock. It has its own flag because a wrong verdict would move the owner's login
          aside instead of handing the call to Node. Done 2026-12-25, PR:
          [#529](https://github.com/viko-nexus/organon/pull/529); switch in
          [#526](https://github.com/viko-nexus/organon/pull/526).
        - [x] 7-16 (2026-12-26): the respawn loop after a quarantine. Found in #526's E2E on 2026-12-25: once
          `loadToken` moves a corrupt `auth-token.enc` aside, the coordinator's config provider
          returns null ([index.ts L661-L664](https://github.com/viko-nexus/organon/blob/30c476951c/app/apps/desktop/src/main/index.ts#L661-L664))
          and a crashed host-service retries "no config available" forever
          ([host-service-coordinator.ts L1519-L1528](https://github.com/viko-nexus/organon/blob/30c476951c/app/apps/desktop/src/main/lib/host-service-coordinator.ts#L1519-L1528)).
          Desktop main code, so TypeScript, behind its own flag `ORGANON_NEXT_AUTH_RESPAWN=1` in
          the desktop's environment, off until its switch: the coordinator keeps each
          organization's last spawn config in memory only (never written or logged), drops it in
          `stop` and `stopAll` (sign-out and a new token go through `stopAll`), reuses it when the
          provider returns null, and sends `auth-lost`; main turns that into the auth event
          `token-lost`, which the renderer's `onTokenChanged` gets as null, so the app shows
          sign-in while the services keep running. A read can fail for a moment (EIO, EMFILE), and
          `loadToken` then returns no token as well: the respawn reads again, and only when the
          file is really gone (missing or unusable) does it send `auth-lost`; otherwise it reuses
          the last config without asking. The flag covers respawns only: the first start still
          needs a stored token. PR: [#550](https://github.com/viko-nexus/organon/pull/550). Switch 4 turns it on by
          default: main reads `authRespawnOn` (`next-front-door.ts`), which is true unless the
          `next-terminals-off` file is in the app home, the same rollback as the other flags;
          `ORGANON_NEXT_AUTH_RESPAWN=1` still turns it on despite the file. It is not in
          `nextTerminalsEnv`, since only the desktop reads it and it holds with or without the
          front door. Dev-app E2E 2026-12-26 with a corrupt `auth-token.enc` in a throwaway home:
          the token is quarantined, host-service respawns on attempt 1 with the last config, the
          app shows sign-in, and "no config available" never appears: PASS, local evidence `~/.organon/e2e-ui-followup-evidence/phase-13-switch-4-2026-12-26/` (not in git).
          The rollback run with `next-terminals-off` was skipped when the memory-pressure stop
          fired; the unit tests cover it (`nextTerminalsEnv` returns `{}` and `authRespawnOn`
          false with the off file).
          - [x] 7-16a: after a quarantine and respawn, the dev "Sign in as Local Admin" answers
            Closed 2026-12-30: dropped, the sign-in button is dev-only (D-130) ([retirement package](#retirement-package-d-129-survey-2026-12-30)).
            Unauthorized, because the local identity token was quarantined too. Recovery likely
            needs an app restart (not verified). Still better than the old endless "no config
            available" loop. Found in switch 4's E2E.
          - [x] 7-16b: a SIGTERM to host-service also ended the pty daemon's terminals. A graceful
            stop, not a crash; not compared with the old behaviour yet. Found in switch 4's E2E.
            Closed 2026-12-31: retirement E2E run 1 check 7: a terminal survives a SIGTERM to the Rust host and two app restarts.
        - Antigravity's chats still run in Node's chat-v3 (`/chat-v3/*`, `/front-door/chat-live`,
          `chat-release`, [app.ts L438](https://github.com/viko-nexus/organon/blob/57c67672e2/app/packages/host-service/src/app.ts#L438)): their move is [phase 20](phase-20-rust-agent-runtime.md)'s
          (D-117), and 7-8d waits for it.
        - Left for Node after f: the plain `health.check` probes and `sessions.closedMidTurn`, which
          moves with Antigravity. Milestone B starts after f and Antigravity on the switch.
        - Closed 2026-12-31: Antigravity runs in Rust since install-646 (D-116), `chat-v3` was deleted
          in phase 20 7-r7 ([#673](https://github.com/viko-nexus/organon/pull/673)), `sessions.closedMidTurn` moved in R1 ([#683](https://github.com/viko-nexus/organon/pull/683)), and
          Milestone B was dropped ([D-130](../product/decisions.md#d-130--2026-12-30--host-service-retires-in-one-install)).
        - Step 7 work found in the same survey, in order: delete the procedures with no caller
          (D-82); `panes.newTab` with a `sessionId` and the chat-ending `panes.close` (D-108);
          Rust-chat calls that still enter host-service; the eight-chat cap (the owner picks the
          limit); concurrent chat starts; `browser.*` and `/browser/*`; the `/events` bus; start
          without host-service (migrations in Rust, the desktop starts Rust); once host-service
          retires, Rust quarantines a corrupt `auth-token.enc` as `loadToken` does (renamed to
          `<file>.corrupt-<ms>-<uuid>`, then the boot `AUTH_TOKEN`; `loadToken` takes no auth lock),
          which 6-5g leaves to Node (7-15).

## Retirement package (D-129, survey 2026-12-30)

The code survey of 2026-12-30 on `453fc14416` fixed this step list. It replaces Milestone B and
the open parts of 7-8c-5 and 7-8d. The owner decided ([D-130](../product/decisions.md#d-130--2026-12-30--host-service-retires-in-one-install)):
no trial, no off file, and a bug found after the install is fixed in Rust. The phase is built and
installed once, at the end. Rollback is the previous bundle (install-680).

Measured before the steps: the installed app (install-680) answered 2,220 calls in Rust and 1 in
Node, and that one was `sessions.closedMidTurn` (`/next/stats` `originalPaths`, read 2026-12-30).

- [x] R0 (docs): tick or close what the survey found done or overtaken. This PR.
  Done 2026-12-30: [#682](https://github.com/viko-nexus/organon/pull/682).
- [x] R1 (Rust): the last procedures that reach Node.
  Done 2026-12-31: [#683](https://github.com/viko-nexus/organon/pull/683).
  - `sessions.closedMidTurn` and its two answers without the host-only gate.
  - Drop the `close_chats` call on workspace delete (Node closes only Rust chats; with host-only
    every delete logs "Failed to stop chat sessions").
  - Port `project.setTagSetting` and `project.deleteTagSetting`, `sessions.capabilities`,
    `notifications.show`, and the provision-account case of a profile with its own `skills/`.
  - Delete `ports.subscribe` (no caller).
- [x] R2 (Rust): the rest of chat create.
  Done 2026-12-31: [#685](https://github.com/viko-nexus/organon/pull/685).
  - `sessions.create` with attachments, a mode, continue or resume, a session workspace (folder
    trust), or an empty agent table; `agents.run` with `chat: true` or a session workspace; the
    launches of a workspace create. `/front-door/workspace-create` `launchAgents` goes.
  - The phase 20 follow-ups that touch the same files: archive and CLI resume leave an open Node
    row open; `getTurnChanges` without `workspaceId` answers 404; the wording of a retried `node`
    receipt; a non-`rust:` session id answers "This chat stopped"; tests for a move closed
    mid-open and a move to Codex.
- [x] R3 (desktop and Rust; 2026-12-31, [#684](https://github.com/viko-nexus/organon/pull/684)): host-only is the only mode. No `next-host-only-off` file (D-130).
  A failed Rust migration stops the host with a visible error; today `host_version()` waits for
  a Node version that never comes.
  - The desktop starts the Rust host alone whenever it has the binary; `next-host-only` is no
    longer read. With `ORGANON_NEXT_SELF_START`, a failed host database migration exits the host
    with code 78 when the database refused it (a failed statement or a new foreign key
    violation), and the desktop shows that once ("Organon could not start its host"), with no
    host-service fallback and no respawn. Any other failure (busy, full disk, a failed backup,
    unset paths, a panic) exits 75 and takes the normal respawn path (QA2 L-1).
  - Kept until R5: any other host-only start failure still falls back to host-service with the
    front door for the session (install-680's mode). Node also still starts with no Rust binary
    (a dev app without `ORGANON_DEV_FRONT_DOOR`, a build without cargo, `next-front-door-off`).
    R4 and R5 must both land before the install.
  - Not verified on the dev app; E2E check 9 covers it.
- [x] R4 (Rust; 2026-12-31, [#687](https://github.com/viko-nexus/organon/pull/687)): every `ORGANON_NEXT_*` flag in `Ctx` becomes the only behaviour. Delete the
  upstream proxy, `track_original_version`, the fallback, and the `/next/terminals`,
  `/next/pull-requests`, `/next/workspace-lock` and `/next/events` endpoints Node called.
  `Answer::Original` becomes one tRPC refusal with data, not a 503.
  - Done, with two ports its review found missing: `createForWorkspace` (QA H-1) and adopt
    (QA L-1).
  - Not verified on the dev app; the E2E run at the end covers it.
- [x] R5 (desktop and build; 2026-12-31, [#686](https://github.com/viko-nexus/organon/pull/686), merges after R4): delete the Node spawn, both fallbacks, the off files
  (`next-front-door-off`, `next-terminals-off`, `next-host-only`) and `nextTerminalsEnv`. Remove
  the `host-service` entry and its worker from electron-vite and the bundle; keep
  `pty-daemon.js` at its path. `build-next-host.ts` fails without cargo instead of skipping. The
  EventBus and relay go (7-7d). This also ends the phase 20 follow-up "the window stays blank with
  `next-terminals-off`". The desktop's 30 s health timeout for the Rust host alone
  (`FRONT_DOOR_HEALTH_TIMEOUT_MS`) also covers its host database backup and migration, which run
  before `health.check` answers: size it for a large database or a slow disk (QA2 L-2 on #684).
  - Done: the desktop starts only the Rust host and sets no `ORGANON_NEXT_*` flag. A missing
    binary shows "Organon could not start its host" once, with no respawn. The start waits up to
    10 minutes while the host runs (`HOST_START_TIMEOUT_MS`); an exit ends the wait at once. The
    dev app starts `app-rs/target/debug/organon-next-host` unless `ORGANON_DEV_FRONT_DOOR` names
    another build. `next-host-only` was already not read since R3.
  - Not verified on the dev app; E2E checks 1, 7, 9 and 10 cover it.
- [x] R6 (packages and CLI; 2026-12-31, [#688](https://github.com/viko-nexus/organon/pull/688)):
  - Move `app/packages/host-service/drizzle` to `app-rs/crates/host/host-migrations` byte for
    byte, as 7-r6 did for chat migrations; drizzle-kit writes there.
  - The CLI dist ships the Rust host binary for its target, and `organon start` runs it
    (D-130). A target without a built binary stops the dist build with an error.
  - host-service's runtime entry and wiring (`serve.ts`, the desktop entry, `app.ts`, `EventBus`,
    the bridge) leave every build. The package stays for its router types (D-78 A).
  - Done: the 90 files (45 SQL migrations and drizzle-kit's meta) moved with equal sha256 sums;
    the Rust host, its tests, the desktop (dev path and the `resources/host-migrations` copy), the
    CLI dist and drizzle-kit read or write the new folder. `HOST_SERVICE_VERSION` became the constant `2.0.9` in Rust, the
    version it gave before. `/next/chats/create` and `/next/chats/cut-off*` are gone; their tests
    make chats through the pane's `createSession` and answer cut-off chats through
    `sessions.closedMidTurn` and its two answers. `terminal_api::handle` is gone (only `run`, for
    teardown, stays), and so are the dev `record` and `replay` commands with `app-rs/cases/` and
    the recording scripts: they recorded host-service. The CLI dist ships the Rust host as
    `bin/organon-host` (built by `build-next-host.ts`; Linux targets stop with "no Rust host"),
    and `organon start` runs `organon-host serve` with the desktop's host environment.
    host-service has no `serve.ts`, `build.ts` or `dev`/`build:host` scripts, and its root exports
    only types; `app.ts`, `EventBus` and the bridge stay as source only, unbundled, because the
    router's context type and the package's own tests use them.
  - Not verified on the dev app; E2E checks 1 and 12 cover it.
- [x] E2E on the dev app, one run at the end, ticked here with evidence (run 1: 10 of 12; run 2: checks 9 and 12 pass):
  1. Fresh data folder: the first chat works, Rust migrates both databases and writes the
     manifest, `organon ws list` works.
  2. Restart: cut-off chats are offered again.
  3. A chat works for Claude, 9Router, OpenCode, Codex (fake) and Antigravity.
  4. The previous bundle (install-680) starts on the databases Rust wrote.
  5. Create with an attachment, a mode, continue and resume; a session workspace with a chat; an
     automation; `organon notifications show`; a sidebar tag setting.
  6. A workspace delete logs no chat warning.
  7. Terminals survive a SIGTERM to the host and an app restart (7-16b).
  8. A corrupt `auth-token.enc` is quarantined; respawn and sign-in work.
  9. An injected bad migration shows the error.
  10. `/next/stats` shows 0 original calls, and no host-service process runs.
  11. Smoke: usage, pull requests, naming, the browser CLI, file watch, git status.
  12. The CLI dist's `organon start` runs the Rust host.

  **Run 1 (2026-12-31, main 79d5ba759c, dev app, throwaway HOME, fake agents):** 10 of 12 pass.
  Evidence is local, in `~/.organon/evidence/phase13-retirement/` (`results.md`, `C1-*` to
  `C12-*`, redacted logs); it is not in the repository.
  - [x] 1: 7 chat and 45 host migrations applied, manifest written, first Claude chat, `ws list`.
  - [x] 2: a chat cut off by a restart is offered again and resumes in a successor chat.
  - [x] 3: Claude, 9Router, OpenCode, Codex and Antigravity (all fakes) finish a turn in Rust.
    The real agy was not run (its own Keychain item and quota).
  - [x] 4: install-680's bundle reads copies of the databases Rust wrote (health.check OK, 8
    chats listed). Its Rust binary alone answers 503: it needs its own host-service, so the
    rollback is the whole install-680 bundle.
  - [x] 5: attachment, plan mode, continue, close, resume; a session workspace chat; a UI
    automation ran as a Rust chat; `notifications show`; `project.setTagSetting` (API, not UI).
  - [x] 6: a workspace delete returns no warnings and logs nothing about chats.
  - [x] 7: a terminal survives a host SIGTERM and two app restarts (dev needs
    `ORGANON_PTY_DAEMON_ADOPT_IN_DEV=1`; without it the dev-only stale-daemon kill ends it).
  - [x] 8: a corrupt `auth-token.enc` is quarantined, respawn works, sign-in works after restart.
  - [x] 9: exit 78 and no respawn loop work. Run 1 saw the alert close after about 1.5 s and
    fire twice per start (bug A). Run 2 (2026-12-31, after [#690](https://github.com/viko-nexus/organon/pull/690)):
    one alert, still open at +5 s, +30 s and +1.6 min until clicked; the second reconcile shows
    none. Evidence: `~/.organon/evidence/phase13-retirement/run2/C9-*`.
  - [x] 10: `/next/stats` `originalCalls: 0` in normal use; an unknown procedure is refused;
    no host-service process from the dev app.
  - [x] 11: Usage, Pull requests, naming, browser CLI, file watch, git status. Create PR not run
    (no GitHub remote).
  - [x] 12: run 1 failed: `organon start` hung, as Rust skipped health.check when `RELAY_URL`
    was set (bug B), and the dist's `bin/organon` was a self-symlink since D-14 (bug C). Run 2
    (2026-12-31, after [#690](https://github.com/viko-nexus/organon/pull/690)): `bin/organon` is a
    Mach-O file, `organon start` returns in about 4 s with the Rust `organon-host serve`,
    `health.check` 200 (`cloudRegistered: false`), `organon status` and `organon stop` work.
    Evidence: `~/.organon/evidence/phase13-retirement/run2/C12-dist.txt`.
- [x] Install: one install. The installer asserts no host-service process and no `host-service.js`
  in the bundle. Rollback: install-680's bundle.
  Done 2026-12-31 16:40: install-688 from main 202e4a6af6 (R1 to R6 [#683](https://github.com/viko-nexus/organon/pull/683) to [#688](https://github.com/viko-nexus/organon/pull/688), E2E fixes [#690](https://github.com/viko-nexus/organon/pull/690)), verified: signature, bundle hashes, no `host-service.js` in the bundle, no host-service process, no retired flag on the Rust host, the pty daemon started by the Rust host, local API, chat sessions. `/next/stats`: 128 Rust calls, 1 refused (`health.check` before migration, as designed). Installed UI not checked.

Order: R0, then R1 and R2 in parallel (R1 merges first; both touch the lookup in
`procedures/mod.rs` and `sessions.rs`), then R3, then R4 and R5 in parallel (Rust and TypeScript,
no shared files), then R6.

Other choices, taken as recommended (D-130): host-service stays as the types package; the
long tail answers one tRPC refusal; a session account Rust does not model reads "Login
unverified"; 7-16a is dropped.

Next phase follow-ups (D-129 rule 2): the CLI cannot read Pi and Gemini rows; the changes card
for a snapshot turn; a double launch on a failed New Workspace; the OpenCode "below version"
message; Stop does not cut a failed chat's recoveries; renderer nits O4 to O6; the AppRouter
types still come from host-service's implementations; the managed-skills port (a profile with its
own `skills/`); usage's `Unsupported` cases should refuse; the two ignored failover tests need a
fake quota provider; the slow `/events` client close has no test; the `memory.*` procedures are not
ported; Rust `workspaces.create` refuses a branch that already has a worktree (inline adoption is
not ported); the bridge refuses a Chat message with `"terminal": null` when the terminal layer is
not running; tray Restart after a failure shows no dialog; a headless CLI host no longer provisions
the agent-setup templates at start (host-service did; the dist no longer ships them); the CLI dist
ships no Codex ACP translator (it needs `@openai/codex`'s per-platform binary); about 40
host-service test files still point at the moved `drizzle` folder (dead code, not run in CI:
repoint or delete); the CLI inside the app bundle looks for `organon-host`, not
`organon-next-host`; a CLI-only host no longer runs `provisionAgentIntegrations` (notify hooks,
PATH wrappers); the CLI's `automations create` fails with "No procedure found on path host.list";
the dev-only sign-in button answers Unauthorized after an auth-token quarantine until the app
restarts; `HOST_MIGRATIONS_FOLDER` cannot be overridden in a dev app (`buildEnv` sets it after
spreading `process.env`); the host start alerts have no parent window, so macOS runs them as an
app-modal `runModal` that holds the whole main process (timers, IPC, CDP) until clicked; a later same-run start failure after a recovery shows no
alert (`shownStartFailures` is never cleared); the desktop's `exposeHostServiceViaRelay` setting
does nothing since the Rust host ignores `RELAY_URL`; fork and import do not evict at the chat cap; an Antigravity workspace create with a prompt is not rerun since R2 (old N2); from [phase 20](phase-20-rust-agent-runtime.md) step 7: port hints from a chat's streamed text and an unseen sidebar mark on a chat a restart cut off are not built, and Claude's task-notification text, the "waiting for background work" state and on/off options were not carried over from Node (not rechecked); the resource guard may no longer pause chat agents' tools, since it counts a root process only when its name matches the desktop app ([guard-processes.ts L29-L32](https://github.com/viko-nexus/organon/blob/744c045feb/app/apps/desktop/src/main/lib/resource-guard/guard-processes.ts#L29-L32)) and the host is now `organon-next-host` (not verified live; found by [#693](https://github.com/viko-nexus/organon/pull/693)).

## Risks

- **Wave 3 writes to repositories.** A wrong write loses work. Writes are recorded and proved on
  scratch copies only (D-59).
- **Wave 4 terminals.** The pty daemon keeps terminals alive across restarts, and a mistake there
  ends running agents and shells. 4b gets its own E2E with long-running terminals.
- **Agent runtime migration.** Moving `chat-runtime` into Rust changes how chats start and
  stop. It is tested with every agent the owner uses before Milestone B. (Milestone B was
  dropped; the retirement E2E check 3 ran every agent with fakes.)
- **The Mac's memory.** The desktop's `tsc` peaks near 5 GB (AGENTS.md), and `cargo` builds are
  heavy too. One heavy build at a time.

## Open points, answered 2026-11-26 (all as recommended, D-78)

- **A. The UI contract after retirement.** Recommended: keep the tRPC router definitions as a
  types-only TypeScript package, so the desktop, the CLI and `workspace-client` keep compiling
  unchanged. The alternative, types generated from Rust, is a larger change.
- **B. The off switch.** Recommended: keep `~/.organon/next-front-door-off` and the fallback to
  host-service until Milestone B passes. After step 7 there is nothing to fall back to.
  Closed 2026-12-31: the off files and the fallback are gone since R5 ([#686](https://github.com/viko-nexus/organon/pull/686)), with no trial
  ([D-130](../product/decisions.md#d-130--2026-12-30--host-service-retires-in-one-install)).
- **C. Organon Next.**
  - D-55 and D-57 planned a separate app, "Organon Next". D-58 and D-60 then put the Rust host
    inside Organon itself.
  - After step 7, Organon is the shape D-57 describes: an Electron shell, a Rust core, a React UI
    and a TypeScript agent runtime.
  - Recommended: stop building a separate Organon Next app, and record this in a decision that
    updates hard rule 7. The owner decides.
- **D. Starting point.** Recommended: start with wave 3 now that phase 12 has settled the
  `project` and workspace behaviour it ports.

## Host database migrations in the Rust host (D-94, 2026-12-12)

- [x] The Rust host runs the host database's drizzle migrations at start, in the background once
  its port is up (the desktop waits only 10 s for it), in `app-rs/crates/host/src/migrate.rs`: the
  same folder, the same `__drizzle_migrations` rows (set of `created_at`, drizzle's sha256),
  foreign keys off while migrating, and a rollback when a migration adds a foreign key violation.
  A copy of the database goes to `backups/host-<ms>.db` beside it (one folder per organization)
  first when something is to be applied; the newest three stay.
- [x] Both hosts re-read what is applied under the write lock (`runMigrations.ts`), so the two
  never apply a migration twice while both run, and host-service now also rolls back a migration
  that adds a foreign key violation instead of committing it and failing after.
- [x] Found after the install of 2026-12-12: the desktop starts the Rust host only once
  host-service is healthy (`host-service-coordinator.ts`), so host-service always migrates first
  and the Rust runner finds nothing to do. host-service now makes the same backup before it
  migrates ([#262](https://github.com/viko-nexus/organon/pull/262)); the Rust runner takes over
  when host-service retires.
- [x] New tables go through the same drizzle folder until host-service retires; then the folder
  and its authoring move to `app-rs`.
  Closed 2026-12-31: the folder moved to `app-rs/crates/host/host-migrations` in R6 ([#688](https://github.com/viko-nexus/organon/pull/688)); drizzle-kit writes there.
