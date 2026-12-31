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

- [ ] 28-1 Rust daemon core: an `organon-next-host pty-daemon` subcommand with hello, open, input,
  resize, close, list, subscribe with replay, unsubscribe and exit; byte-exact output (no UTF-8
  decoding); raised open-file limit; setsid and controlling TTY for the shell.
- [ ] 28-2 Test harness: the Node protocol suites (`control-plane`, `byte-fidelity`, `flow-control`,
  `kill-tree`, `signal-recovery`, `fd-lifecycle`) run against any daemon command given by an env
  variable, so the same tests pin the Rust daemon.
- [ ] 28-3 Parity: terminal mode snapshots, colour queries, tree kill, flow control, the trustd
  field in hello-ack.
- [ ] 28-4 Handoff: Rust to Rust (snapshot, fds from 4, ack on fd 3) and Node to Rust: the bundle's
  `pty-daemon.js` becomes a shim that, on `--handoff`, hands the fds and the IPC channel to the Rust
  daemon, so the first install keeps live shells.
- [ ] 28-5 Switch: the supervisor starts the Rust daemon (no Node, no `ELECTRON_RUN_AS_NODE`), the
  CLI's `spawn.ts` and `build-dist.ts` follow, the version is raised so `update_pending` fires, and
  the installer's `daemons()` and the bundle check match the new command line.
- [ ] E2E in the dev app (QA): several terminals, typing, resize, a full-screen TUI, colours; host
  restart keeps terminals; an install over the old build keeps shell PIDs and scrollback; SIGKILL of
  the daemon recovers; quit stops terminals; `gh auth status` works in a new terminal.
- [ ] Install: one build and install at the end. Rollback: install-700.

## Risks

- Live terminals across the first upgrade (28-4); a wrong version report loops the handoff.
- macOS: `/dev/ptmx` fd leaks, trustd bootstrap (`gh` x509 errors), controlling TTY.

## Follow-ups

- Remove the Node daemon code once no installed build can hand off from it.
- The desktop's v1 terminal host still uses `node-pty`.
