# Phase 28 · The pty daemon in Rust

**Status: approved 2027-01-01, in progress.**

## Request

On 2027-01-01 the owner asked to move to Rust what D-131 allows, with several dev agents, an E2E
agent and an orchestrator that decides up to deploy and install: "kerjakan yg dbisa dipindahkan ke
rust . gunakan beberapa agent utk develop dan agent urk e2e sert 1 agent okerstrator utk
pengambilan keputusan hingga delploy + install". D-132 orders the moves; this phase is the first.

## Survey (2027-01-01, main `b1eec183f1`)

Read-only. The Rust host already supervises the daemon and is its only client; only the daemon
process is still Node.

- Rust supervisor: [supervisor.rs](https://github.com/viko-nexus/organon/blob/b1eec183f1/app-rs/crates/host/src/pty_daemon/supervisor.rs#L478-L589)
  runs `<node> <pty-daemon.js> --socket=… --buffer-bytes=524288` with `ELECTRON_RUN_AS_NODE=1`,
  adopts a running daemon, has a crash circuit, and runs the upgrade handoff (L807-L930). The
  client (`client.rs`), framing, manifest, probe, process tree and trustd code are Rust already.
- Node daemon (`app/packages/pty-daemon`): AF_UNIX socket (mode 0600), frames
  `[u32 BE total][u32 BE jsonLen][json][payload]` up to 8 MB, protocol v2; per-session in-memory
  ring buffer; terminal mode snapshots; colour query replies; tree kill; `node-pty` 1.2.0-beta.14.
- Upgrade handoff: the old daemon writes a snapshot to `$TMPDIR/pty-daemon-handoff-*.snap` and
  spawns `process.execPath <argv[1]> --handoff …` with the PTY fds from fd 4 and a Node IPC channel
  on fd 3 (`upgrade-ack`/`upgrade-nak`). `argv[1]` is the script path inside the app bundle, so after
  an install the old Node daemon runs the new bundle's script.
- Callers that name the Node script: the desktop's `next-front-door.ts` (`ORGANON_NEXT_NODE`,
  `ORGANON_PTY_DAEMON_SCRIPT_PATH`), the CLI's `lib/host/spawn.ts` and `scripts/build-dist.ts`, the
  bundle check `apps/desktop/scripts/check-pty-daemon-bundle.ts`, and the installer's `daemons()`
  regex and parent check.
- The desktop's own v1 terminal host (`main/terminal-host`, `lib/terminal`) still uses `node-pty`
  for command terminals; it is not in this phase.

## Steps

The wire protocol v2, the manifest, the socket path and the snapshot format stay as they are, so
the Rust client and supervisor barely change.

- [x] 28-1 Rust daemon core: an `organon-next-host pty-daemon` subcommand with hello, open, input,
  resize, close, list, subscribe with replay, unsubscribe and exit; byte-exact output (no UTF-8
  decoding); raised open-file limit; setsid and controlling TTY for the shell. Done 2027-01-01, [#705](https://github.com/viko-nexus/organon/pull/705): the Node
  protocol suites against the Rust binary gave 35 pass, 1 fail (tree kill, moved to 28-3), 18 skip.
- [x] 28-2 Test harness: the Node protocol suites (`control-plane`, `byte-fidelity`, `flow-control`,
  `kill-tree`, `signal-recovery`, `fd-lifecycle`) run against any daemon command given by an env
  variable, so the same tests pin the Rust daemon. Done 2027-01-01, [#704](https://github.com/viko-nexus/organon/pull/704):
  `PTY_DAEMON_TEST_COMMAND`; in-process tests that need a fake PTY or node-pty are marked `nodeOnly`.
- [x] 28-3 Parity: terminal mode snapshots, colour queries, tree kill, flow control, the trustd
  field in hello-ack. Done 2027-01-01, [#707](https://github.com/viko-nexus/organon/pull/707): the same flow-control flags in both daemons;
  colour and mode behaviour checked against 523 cases recorded from the Node code. The Node suites
  against the Rust binary on main `b34371451f`: 54 tests, 39 pass, 0 fail, 15 skip (all 15 are
  in-process only: fake PTY, node-pty fds, Node-to-Node handoff).
- [x] 28-4 Handoff: Rust to Rust (snapshot, fds from 4, ack on fd 3) and Node to Rust: the bundle's
  `pty-daemon.js` becomes a shim that, on `--handoff`, hands the fds and the IPC channel to the Rust
  daemon, so the first install keeps live shells. Dropped 2027-01-01 (D-133): the installer
  waits for zero terminals and stops the idle daemon, so no live shell crosses an install. The Rust
  daemon refuses `prepare-upgrade`; the supervisor keeps an adopted old daemon when an update fails.
- [x] 28-5 Switch: the supervisor starts the Rust daemon (no Node, no `ELECTRON_RUN_AS_NODE`), the
  CLI's `spawn.ts` and `build-dist.ts` follow, the version is raised so `update_pending` fires, and
  the installer's `daemons()` and the bundle check match the new command line. Done 2027-01-01, [#706](https://github.com/viko-nexus/organon/pull/706): the host starts
  the daemon from its own binary (`current_exe()`), version 0.4.0, `pty-daemon.js` removed from the
  desktop and CLI bundles. The installer's process checks are updated in the install bundle.
- [x] E2E in the dev app (QA), 2027-01-01 on main `b34371451f`: 10 of 10 PASS. The daemon runs as
  `organon-next-host pty-daemon` under the host; three terminals; resize; vim; OSC 11 colour reply
  and colours; host restart adopts the same daemon and keeps the shells; SIGKILL of the daemon
  respawns one new daemon with no loop; closing a terminal kills its background and double-forked
  jobs within 2 s; `gh api` gives HTTP 401 with no x509 error; Quit Completely stops the daemon and
  shells within 1 s. A plain Quit keeps them by design (unchanged from before), and the next start
  adopts them. "An install over the old build keeps shell PIDs" is N/A (28-4 dropped, D-133).
  Evidence: `~/.organon/evidence/phase-28-e2e/summary.md` (local, not in git).
- [x] Install: one build and install at the end. Rollback: install-700. Installed and verified
  2027-01-01 09:27 as install-708 (merge `83474676f3`, [#708](https://github.com/viko-nexus/organon/pull/708)): signature, bundle hash,
  local API, chat sessions and profile migration PASS; the daemon runs as
  `organon-next-host pty-daemon` under the Rust host; `/next/stats` 113 Rust calls, 0 fallback.
  Installed UI not exercised. Rollback copy: `~/.organon/install-708/Organon-prev.app` (install-700).

## Risks

- Live terminals across the first upgrade (28-4); a wrong version report loops the handoff.
- macOS: `/dev/ptmx` fd leaks, trustd bootstrap (`gh` x509 errors), controlling TTY.

## Follow-ups

- Remove the Node daemon code (`app/packages/pty-daemon/src`) once the Rust daemon has run for a
  while; its tests stay the harness. `stop-pty-daemons.ts` and the desktop `terminal-host` still
  import `@organon/pty-daemon/process-tree`.
- One `ps` table per shutdown instead of one per session (kill.rs; Node does the same).
- Neither daemon validates the close signal name at runtime; an unknown name closes with SIGKILL
  escalation.
- `cargo fmt --check` fails on the 28-5 files (`pty_daemon/supervisor.rs`, `pty_daemon/tests.rs`,
  `procedures/terminals/tests.rs`, `tests/pty_daemon_supervisor.rs`).
- `byte-fidelity` "live stream" failed once in-process (Node daemon), not reproduced.
- The OSC 10/11/12 colour reply always ends with ST, as in the Node daemon; xterm uses the query's
  terminator, so a tool that waits for BEL hangs.
- New Workspace: the "You're all set" toast covers the Send button.
- `pty_daemon::tests::host_binary()` uses the built binary as is; a stale build tests old code.
- The desktop's v1 terminal host still uses `node-pty`.
