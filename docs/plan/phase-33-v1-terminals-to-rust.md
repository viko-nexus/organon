# Phase 33 · v1 command terminals to the Rust host, node-pty removed

**Status: done 2027-01-02, installed as install-754 (D-138, D-139).** Phase 31 (Codex app-server) waits for the Codex quota on 2027-01-21.

## Survey (2027-01-02, main `5ffddc6aa7`)

- The v1 terminal host (`terminal-host.js` plus one `pty-subprocess.js` per session, with
  `node-pty`) is still live. It serves one-off command terminals only, through `<CommandTerminal>`
  ([CommandTerminal.tsx L69-86](https://github.com/viko-nexus/organon/blob/5ffddc6aa7/app/apps/desktop/src/renderer/routes/_authenticated/components/CommandTerminal/CommandTerminal.tsx#L69-L86)).
  Its four callers:
  - the Usage "add account" login;
  - GitHub auth in onboarding;
  - the Servers ssh panel;
  - the Laptop panel shell.

  It spawns lazily
  ([client.ts L1291-1296](https://github.com/viko-nexus/organon/blob/5ffddc6aa7/app/apps/desktop/src/main/lib/terminal-host/client.ts#L1291-L1296)).
- The Rust host cannot take these over as is. `terminal.create` needs a workspace row
  ([terminal/mod.rs L883-916](https://github.com/viko-nexus/organon/blob/5ffddc6aa7/app-rs/crates/host/src/terminal/mod.rs#L883-L916)),
  and it types the command into an interactive shell instead of running `shell -lc`, so the exit
  code is lost.
- The Node pty daemon is no longer built. What still runs of it:
  - the desktop's quit path `stop-pty-daemons.ts` uses its `process-tree` and host-service's
    `daemon-manifest`/`daemon-probe`;
  - `resource-journal.ts` reads the manifests;
  - its tests are the harness for the Rust daemon (`PTY_DAEMON_TEST_COMMAND`).
- No v1 daemon was running on the owner's Mac at survey time.
- The v1 code is about 10K source lines and 4K test lines. Only v1 uses `node-pty`,
  `@xterm/headless` and `tree-kill`.

## Steps

- [x] 33-1 ([#746](https://github.com/viko-nexus/organon/pull/746), 2027-01-02) Rust command sessions: a `terminal.create` mode with no workspace.
  - The cwd is the one given, or home.
  - It runs `shell -lc <command>`, or a login shell when there is no command.
  - It reports the exit code and is never restored.
  - Callers from another machine are refused.
- [x] 33-2 ([#750](https://github.com/viko-nexus/organon/pull/750), 2027-01-02) `<CommandTerminal>` on the Rust host. E2E on all four callers.
- [x] 33-3 ([#745](https://github.com/viko-nexus/organon/pull/745), 2027-01-02) On boot, stop any leftover v1 `terminal-host` daemon and its sessions. This replaces
  `stopMigratedV1SessionsOnBoot` and `migration.stopV1Panes`.
- [x] 33-4 ([#751](https://github.com/viko-nexus/organon/pull/751), 2027-01-02) Delete the v1 terminal host:
  - `main/terminal-host`, `main/lib/terminal-host`, `main/lib/terminal`,
    `main/lib/workspace-runtime`;
  - the tRPC terminal router, `terminal-history.ts` and `tree-kill.ts`;
  - the electron.vite entries, the quit-sequence and the menu bits.
- [x] 33-5 ([#752](https://github.com/viko-nexus/organon/pull/752), 2027-01-02) Drop `node-pty`, `@xterm/headless` and `tree-kill`: the runtime-dependency entries, the
  trusted and patched deps, and the patch file. Packaging checks must still pass.
- [x] 33-6 ([#748](https://github.com/viko-nexus/organon/pull/748), 2027-01-02) Move `stop-pty-daemons` to the Rust host, using its `manifest`, `probe` and `process_tree`.
  `resource-journal` then reads the manifests through the host, and the desktop drops
  `@organon/pty-daemon` and `host-service/daemon-*`. Shells must still survive an update install.
- [x] 33-7 ([#747](https://github.com/viko-nexus/organon/pull/747), 2027-01-02) Remove the Node pty daemon source.
  - Keep `protocol`, `process-tree` and the tests, with `PTY_DAEMON_TEST_COMMAND` required.
  - Fix `scripts/smoke-pty-daemon-cleanup.mjs`.
  - Prune host-service's dead `daemon/` and `terminal/` runtime files, keeping the `AppRouter`
    types.
- [x] E2E in the dev app (2027-01-02, main `045649c056`): 9/9 PASS. Evidence in
  `~/.organon/evidence/phase-33-e2e/results.md` on the owner's laptop (not in git).
  - The four command terminals show output; exit codes 0, 7, 1, 255, 3 and signal 15 come back.
  - Closing while connecting kills the session; output from before the attach is replayed; an
    unattached session dies after 61 s.
  - Quit Completely runs `stop-daemons` and leaves nothing; a normal quit keeps the pty daemon and
    shells. The update-install branch is covered by the quit-sequence unit tests only.
  - A fake v1 daemon from the app's own binary is stopped at boot; one from another binary is left.
  - No `node-pty` or terminal-host in the production electron-vite output (not a packaged `.app`).
  - Relayed create and kill get 403, a relayed attach closes with 1011.
- [x] Install: one build and install at the end. Rollback: install-742.
  Done 2027-01-02 17:14 as install-754 (merge `1f1a69aab3`, [#754](https://github.com/viko-nexus/organon/pull/754)): signature, bundle and
  CLI hashes, local API, chats, profile migration, CLI and the D-139 prune PASS.
  - Prune: 285 chats emptied, 1,068,095 of 2,254,045 journal rows removed, chat.db 10.14 GB to
    4.26 GB in 177 s with the app quit; all 59 open chats unchanged, `integrity_check` ok.
  - `/next/stats` after reopen: 133 Rust calls, 1 original (`health.check`).
  - Rollback: `~/.organon/install-754/Organon-prev.app` (the install-742 app). The pre-prune
    chat.db is kept on the external drive with its SHA-256 until the owner confirms.

## Bug fixed in this phase: chat.db growth (D-139)

Found 2027-01-02 while the internal disk was at 8 GB free: chat.db was 9.97 GB and grew about
0.8 GB a day. Every resume copied the chat's whole journal into the new session and left the closed
copy for the 90-day retention. [#753](https://github.com/viko-nexus/organon/pull/753) makes resume move the journal (it still copies when
the agent lost the conversation) and adds `organon-next-host prune-resume-copies`, which empties a
closed chat only when a newer or open chat of the same agent session and profile holds every one of
its rows. QA2 reviewed it in one round; its should-fixes are in the PR.

Rehearsal on a read-only snapshot of the owner's chat.db (2027-01-02): 285 chats emptied,
1,068,095 rows and 5.3 GB of events removed, file 10.1 GB to 4.25 GB, 69 s on the internal disk;
every open chat's rows and last seq unchanged, `integrity_check` ok. The installer runs it on an
APFS clone while the app is quit and swaps the shrunk file in; the untouched clone is the backup.

## Risks

- Login flows (add account, gh auth) break if the host is not running yet during onboarding.
- 33-3 kills the invisible shells of unmigrated v1 workspaces.
- 33-6 is on the quit and update path.

## Follow-ups

- After install: one `health.check` was answered outside Rust right after reopen (1 of 133
  calls); earlier installs showed 0. Check whether it is the desktop's first probe before the host
  is ready.

- From E2E: a stale comment in `terminalInputModeReclaimer.ts` L13 still names the terminal-host
  daemon; command sessions do not get `GH_TOKEN` from the desktop, so E2E briefs must use a fake
  `gh`; the dev app kills a leftover daemon at its next boot, so shell survival across a relaunch
  is seen only in a packaged build.
- From the #753 review: a second pane still bound to a resumed chat's old ID now shows an empty
  chat instead of the frozen copy; a pending memory review of the old ID counts 0 sent items.

- Carried from phase 32: see its [follow-ups](phase-32-follow-ups.md#follow-ups-from-e2e).
- Later candidates for the Rust host, for a future survey: `main/lib/mail`, `servers`,
  `nine-router`, `document-preview`, `plugin-installs.ts`, `codex-transcriber`, `project-folders`.
