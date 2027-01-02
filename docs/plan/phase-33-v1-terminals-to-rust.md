# Phase 33 · v1 command terminals to the Rust host, node-pty removed

**Status: approved 2027-01-02 (D-138) after its survey. The step list below is fixed (D-129).**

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

- [ ] 33-1 Rust command sessions: a `terminal.create` mode with no workspace.
  - The cwd is the one given, or home.
  - It runs `shell -lc <command>`, or a login shell when there is no command.
  - It reports the exit code and is never restored.
  - Callers from another machine are refused.
- [ ] 33-2 `<CommandTerminal>` on the Rust host. E2E on all four callers.
- [ ] 33-3 On boot, stop any leftover v1 `terminal-host` daemon and its sessions. This replaces
  `stopMigratedV1SessionsOnBoot` and `migration.stopV1Panes`.
- [ ] 33-4 Delete the v1 terminal host:
  - `main/terminal-host`, `main/lib/terminal-host`, `main/lib/terminal`,
    `main/lib/workspace-runtime`;
  - the tRPC terminal router, `terminal-history.ts` and `tree-kill.ts`;
  - the electron.vite entries, the quit-sequence and the menu bits.
- [ ] 33-5 Drop `node-pty`, `@xterm/headless` and `tree-kill`: the runtime-dependency entries, the
  trusted and patched deps, and the patch file. Packaging checks must still pass.
- [ ] 33-6 Move `stop-pty-daemons` to the Rust host, using its `manifest`, `probe` and `process_tree`.
  `resource-journal` then reads the manifests through the host, and the desktop drops
  `@organon/pty-daemon` and `host-service/daemon-*`. Shells must still survive an update install.
- [ ] 33-7 Remove the Node pty daemon source.
  - Keep `protocol`, `process-tree` and the tests, with `PTY_DAEMON_TEST_COMMAND` required.
  - Fix `scripts/smoke-pty-daemon-cleanup.mjs`.
  - Prune host-service's dead `daemon/` and `terminal/` runtime files, keeping the `AppRouter`
    types.
- [ ] E2E in the dev app.
- [ ] Install: one build and install at the end. Rollback: install-742.

## Risks

- Login flows (add account, gh auth) break if the host is not running yet during onboarding.
- 33-3 kills the invisible shells of unmigrated v1 workspaces.
- 33-6 is on the quit and update path.

## Follow-ups

- Carried from phase 32: see its [follow-ups](phase-32-follow-ups.md#follow-ups-from-e2e).
- Later candidates for the Rust host, for a future survey: `main/lib/mail`, `servers`,
  `nine-router`, `document-preview`, `plugin-installs.ts`, `codex-transcriber`, `project-folders`.
