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
| A1 | Ship the binary: `build:organon` builds `organon-next-host` in release mode with no build-machine paths, puts it in `Resources/resources/bin`, and signs it with the app. | done 2026-11-24 ([#106](https://github.com/viko-nexus/organon/pull/106)) |
| A2 | Launch: the desktop's host-service coordinator starts host-service on an internal port and the front door on the public port, with the same environment. It restarts both together. It falls back to host-service alone when the binary is missing, the front door fails its health check, or `~/.organon/next-front-door-off` exists. | done 2026-11-24 ([#106](https://github.com/viko-nexus/organon/pull/106)) |
| A3 | Route the CLI: host-service writes the front door's address in its manifest, so `organon` goes through it too. | done 2026-11-24 ([#106](https://github.com/viko-nexus/organon/pull/106)) |
| A4 | Measure: front door memory against host-service, time per call, and the fallback rate from `/next/stats`. | done 2026-11-26: first numbers 2026-11-24, the trial's numbers in [the verdict](#verdict-passed-2026-11-26) |
| A5 | Trial: three working days of real work. | passed 2026-11-26 ([verdict](#verdict-passed-2026-11-26)) |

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

Three working days with the front door on. Each day, run
[front-door-check.sh](../../app-rs/scripts/front-door-check.sh) with the trial's start
(`app-rs/scripts/front-door-check.sh 2026-11-24T03:32`). It reads, without printing the token:
- `/next/stats` for the fallback rate;
- the front door's log for errors and panics;
- `~/.organon/resources.jsonl` for memory and any freeze;
- a **Rust against TypeScript** table (added 2026-11-25, at the owner's request):
  - memory now, with host-service's peak since the trial's start;
  - CPU time since each process started;
  - calls answered by each side;
  - the time for the same read calls sent to each side as the desktop sends them, a POST batch,
    40 each, median and p95. The calls are `settings.chatRetention.get`, `workspace.list`,
    `workspace.gitStatus` and `filesystem.listDirectory`. None writes.

  Memory and CPU are not like for like until Rust answers every call: host-service still serves
  the forwarded ones. The time per call is the fair comparison.

It passes with no 5xx or panic from the front door, no freeze, the expected fallback rate, and
memory measured. Turning it off: create `~/.organon/next-front-door-off` and restart Organon.

### Rust against TypeScript, first table (2026-11-25 12:2x WITA)

Organon restarted at 09:22 that morning, so CPU and calls count from then.

| | Rust (front door) | TypeScript (host-service) |
|---|---|---|
| Memory now | 11 MB | 80 MB (peak 213 MB since 2026-11-24 11:32) |
| CPU time since start | 0:04.08 | 1:02.70 |
| Calls answered | 1,002 | 3,040 |
| `settings.chatRetention.get` | 0.60 / 1.91 ms | 0.25 / 0.32 ms |
| `workspace.list` | 0.60 / 0.81 ms | 0.53 / 0.63 ms |
| `workspace.gitStatus` | 42.95 / 64.68 ms | 41.61 / 45.00 ms |
| `filesystem.listDirectory` | 0.63 / 1.01 ms | 0.52 / 0.65 ms |

- **Memory is the clear gain:** 11 MB against 80–213 MB.
- **Per call, Rust is not faster yet.** It matches TypeScript or trails it by tenths of a
  millisecond, and git status is the same, since git itself takes the time. This differs from the
  first run (above), where the front door answered 2× faster; that run used other calls and a
  fresh host-service.
- The gap per call is too small for anyone to notice. Why Rust trails on the small calls is not
  known yet. The `spawn_blocking` hop and the request parsing are candidates; the database
  connection is already reused per thread
  ([mod.rs L636-L660](https://github.com/viko-nexus/organon/blob/70c3ef1f5/app-rs/crates/host/src/procedures/mod.rs#L636-L660)).
  To look at in wave 3.

### Verdict: passed (2026-11-26)

The final check ran at 20:07 WITA, not 17:37: the Mac slept with its lid closed from 17:07 to
19:55. The front door stays on by default (D-60), and waves 3 to 6 may start.

| Criterion | Result |
|---|---|
| No 5xx or panic from the front door | `front-door.log` has 15 lines, all start lines. `main.log` has 15 front door lines since 2026-11-24 11:32, all `listening on port 48179`. None reports a failed health check or a fallback to host-service alone. Nobody created the off file. |
| No freeze | `resources.jsonl` keeps samples from 2026-11-26 01:05 WITA (921 samples); the daily checks read the earlier days. It has 15 gaps over 150 s. 14 match sleep in `pmset -g log`: asleep 07:15, woke from hibernate 08:07; lid closed 09:17, dark wakes 09:19, 09:22 and 09:26, full wake 09:27; lid closed 17:07, dark wakes about every 16 minutes, woke 19:55. The other one is an install: Organon quit at 12:17 for [#140](https://github.com/viko-nexus/organon/pull/140) and answered again at 12:19. |
| Expected fallback rate | 76.8% of 2,947 calls forwarded since the 16:07 start. That matches 75.2% of 4,042 in the first table and 86% right after a start, when most calls are start-up calls. The forwarded calls are the procedures waves 3 to 6 still have to port. |
| Memory measured | Front door 12 MB (11 MB at the 00:16 check). host-service 85 MB now, 115–119 MB at 00:16, and a peak of 289 MB over the trial. |

Rust against TypeScript at 20:07. Organon restarted at 16:07 for [#142](https://github.com/viko-nexus/organon/pull/142), so CPU and calls count from then.

| | Rust (front door) | TypeScript (host-service) |
|---|---|---|
| Memory now | 12 MB | 85 MB (peak 289 MB over the trial) |
| CPU time since start | 0:02.89 | 0:57.85 |
| Calls answered | 685 | 2,262 |
| `settings.chatRetention.get` | 0.33 / 0.44 ms | 0.24 / 0.30 ms |
| `workspace.list` | 0.62 / 0.73 ms | 0.52 / 0.61 ms |
| `workspace.gitStatus` | 43.77 / 49.20 ms | 45.13 / 52.98 ms |
| `filesystem.listDirectory` | 0.53 / 0.64 ms | 0.43 / 0.57 ms |

- **Memory stays the clear gain:** 12 MB against 85–289 MB.
- **CPU:** 2.9 s against 58 s since the start. This is not like for like, because host-service
  still answers three calls in four.
- **Per call** Rust still trails by about 0.1 ms on the small reads and matches on git status.
  Nobody can notice a gap that small. Why it trails is still open for wave 3.

## First run on the installed build (2026-11-24)

Organon 2.0.9 from `main` at [0dd4725](https://github.com/viko-nexus/organon/commit/0dd4725d7), installed at
11:32 WITA.

- **Signed and clean.**
  - `codesign --verify --deep --strict` passes on the app.
  - `organon-next-host` has the designated requirement `identifier "organon-next-host" and certificate leaf = H"6df5…3e54"`, with the hardened runtime.
  - `grep -r -a -l "$HOME"` over the app prints nothing.
- **Running as designed.**
  - The log reads `listening on port 48179 (front door; host-service on 50004)`.
  - The front door (`resources/bin/organon-next-host serve`) owns 48179 and host-service owns 50004.
  - The manifest names `http://127.0.0.1:48179`, with host-service's pid.
  - `front-door.log` holds only its start line.
- **Memory** (RSS, a minute after start): the front door 14 MB, host-service 188 MB.
- **Time per call** (40 POST batches each, through 127.0.0.1, median):

  | Call | host-service direct | through the front door |
  |---|---|---|
  | `health.check` (Rust) | 0.37 ms | 0.18 ms |
  | `settings.branchPrefix.get` (Rust) | 0.40 ms | 0.15 ms |
  | `settings.agentConfigs.list` (Rust) | 0.75 ms | 0.34 ms |
  | `ports.getAll` (forwarded) | 0.32 ms | 0.38 ms |
  | `pageWatch.getAll` (forwarded) | 0.32 ms | 0.34 ms |

- **Fallback rate at start:** 131 of 153 calls went to host-service (86%). Start-up traffic is
  mostly procedures waves 3 to 6 still have to port. The rate over real work is read during the
  trial.
- **Keychain prompt.** After the install, macOS asked once for "Organon Safe Storage". The owner
  chose Always Allow. The app's designated requirement did not change; the build adds a signed
  nested binary. Why it asked is not known yet. The next install shows whether it asks again.
- **CLI.** The bundled `organon` read the manifest. It stopped at "Not logged in" because the CLI
  has its own sign-in, so no call reached the front door from it.

