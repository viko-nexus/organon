# Milestone A: Organon runs on the Rust front door

The installed Organon starts the Rust front door in front of its own host-service and uses it
for real work. Waves 0 to 2 proved the ported procedures by replay. This milestone proves them in
daily use, before waves 3 to 6 port more.

Decided by the owner on 2026-11-24 (D-60): on by default with a file to turn it off, the CLI
goes through the front door too, and a trial of three working days.

## Steps

| Step | What | Status |
|---|---|---|
| A0 | Close the risks the waves listed for going live (below). | done 2026-11-24 ([#103](https://github.com/viko-nexus/organon/pull/103), [#105](https://github.com/viko-nexus/organon/pull/105)) |
| A1 | Ship the binary: `build:organon` builds `organon-next-host` in release mode with no build-machine paths, puts it in `Resources/resources/bin`, and signs it with the app. | in review |
| A2 | Launch: the desktop's host-service coordinator starts host-service on an internal port and the front door on the public port, with the same environment. It restarts both together. It falls back to host-service alone when the binary is missing, the front door fails its health check, or `~/.organon/next-front-door-off` exists. | in review |
| A3 | Route the CLI: host-service writes the front door's address in its manifest, so `organon` goes through it too. | in review |
| A4 | Measure: front door memory against host-service, time per call, and the fallback rate from `/next/stats`. | open |
| A5 | Trial: three working days of real work. | open |

## A0: risks before going live

From [host-port-plan.md](host-port-plan.md):

| Risk | From | Fix |
|---|---|---|
| A batch of mutations was answered in the order calls finished, and split between two hosts. | 2a | Fixed in Rust: a batch with a Rust mutation in it runs one call after another, and goes to the original whole when part of it is the original's. |
| Wave 1 reads ignored superjson's `undefined` annotations. | 2a | Fixed in Rust: they read input through `input::plain`, which applies them or hands the call back. |
| The front door refused a `/trpc/` body over 64 MiB. | 2d | Fixed in Rust: a larger body goes to the original as it arrives, and other requests are no longer read into memory at all. |
| `getHostWorktreeBaseDir`'s first-run insert can race a Rust write. | 2a | Fixed in host-service ([#103](https://github.com/viko-nexus/organon/pull/103)): it looks again under the write lock before it inserts. |
| `agentConfigs.add`, `runOnProvider` and `roles.create` read the highest order, then insert. | 2a | Fixed in host-service ([#103](https://github.com/viko-nexus/organon/pull/103)): an immediate transaction. |
| Both hosts must share `HOME`, `ORGANON_HOME_DIR`, `HOST_MANIFEST_DIR` and `TMPDIR`. | 2a, 2c | By construction in A2: the front door gets host-service's environment. |
| `adoptRoleKeys` can fail once with `SQLITE_BUSY_SNAPSHOT`. | 2a | Fixed in host-service ([#103](https://github.com/viko-nexus/organon/pull/103)): an immediate transaction. |
| `ensurePresetRow`, when a preset is added at setup, can share an order with a Rust `add`. | A0 | Accepted: only the list order is affected. |
| A Rust `read` can stamp an attachment inside the daily sweep's window; a Rust `delete` during `agents.run`'s hand-out can give ENOENT. | 2d | Accepted: windows of one synchronous block, documented. |
| A file removed between a Rust write and its `stat`. | 2c | Accepted: only another process acting in that instant. |

The Rust fixes were replayed against every wave recorded fresh: 622 of 622 on both hosts. The
review added a case with the input the desktop really sends for a query with no argument
(`null` with a root `undefined` annotation), which replays had not covered.

## Trial

Three working days with the front door on. Each day:
- `/next/stats` for the fallback rate;
- the front door's log for errors and panics;
- `~/.organon/resources.jsonl` for memory and any freeze.

It passes with no 5xx or panic from the front door, no freeze, the expected fallback rate, and
memory measured. Turning it off: create `~/.organon/next-front-door-off` and restart Organon.
