# @organon/pty-daemon

The pty daemon's wire protocol and its test suites. The daemon itself runs in the Rust host
(`organon-next-host pty-daemon`, phase 28, D-133); the Node daemon was removed in phase 33
(D-138).

What is left:

- `src/protocol/`: wire schemas and length-prefixed framing (protocol v2).
- `src/process-tree.ts`: process-tree signalling helpers.
- `src/TerminalModes/` and `src/SessionStore/TerminalColors/`: the reference implementations the
  Rust vectors were recorded from (`app-rs/crates/host/tests/pty_daemon_server/record.ts`).
- `test/`: protocol suites that pin any daemon speaking protocol v2.

## Testing

```sh
bun test                                                              # unit tests
PTY_DAEMON_TEST_COMMAND="organon-next-host pty-daemon" bun run test:integration
```

`PTY_DAEMON_TEST_COMMAND` is required by the integration suites: a command line, split on spaces
with no shell, started with `--socket=` and `--buffer-bytes=` appended.

- `control-plane.test.ts`: handshake and version negotiation, session lifecycle, I/O, fan-out,
  detach and reattach, concurrency, hostile input, framing across split chunks.
- `flow-control.test.ts`: pause, resume and the paused-subscriber timeout.
- `integration.test.ts`: the happy path.
- `signal-recovery.test.ts`: a SIGKILLed daemon gives clients a clean close.
- `no-encoding-hops.test.ts` (bun): no base64 or per-chunk UTF-8 hop in the protocol's data path.
