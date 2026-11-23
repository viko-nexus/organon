# app-rs

The Rust + TypeScript rebuild of Organon: a separate app, built beside `app/` to match it feature
for feature (D-55). Organon in `app/` stays TypeScript and is not migrated.

Organon Next: a thin Electron shell, a Rust core and the React + Vite UI (D-57). Docs:
[docs/app-rs/](../docs/app-rs/README.md).

| Path | What |
|---|---|
| `crates/host` | The Rust host: the front door in front of host-service, and the procedures ported so far ([host-port-plan.md](../docs/app-rs/host-port-plan.md)). |
| `MAP.md` | What is answered in Rust and what still goes to the original, per router. |
| `cases/` | Calls, recorded cases and normalization rules for `record` and `replay`. |
| `scripts/` | The isolated original host-service to record from, and the measurement scripts. |

Run from `app-rs/`, with `cargo` from Homebrew's `rustup` (`/opt/homebrew/opt/rustup/bin`):

```sh
cargo test -j 4
cargo clippy -j 4 --all-targets -- -D warnings
cargo build -j 4 --release
HOST_DB_PATH=/path/to/copy/host.db target/release/organon-next-host check-refs
```

The host's commands:

| Command | What |
|---|---|
| `serve` | The front door. Needs `ORGANON_NEXT_UPSTREAM` (the original) and `HOST_SERVICE_SECRET`. |
| `record --calls F --out F [--effects F]` | Records the original's answers to the calls in `F`; with `--effects`, also what each call changed. |
| `replay --cases F [--normalize F] [--effects F]` | Replays recorded cases against `ORGANON_NEXT_TARGET`. |
| `spike` | The first spike's server, kept for re-measuring. |
| `check-refs` | Compares refs read in Rust with what Organon stored. |

Point the host at a read-only copy of Organon's `host.db`, never at the live file.

`scripts/replay-waves.sh <scratch-dir>` records every wave from the isolated original and replays
it against the original and the front door. A wave with `cases/<wave>.effects.json` is a write
wave: each call starts from the same database and folders, and the rows, files and events it
changed are compared too. A call there can name `setup` SQL, run on the restored database
before it. The harness only takes a database copy and folders next to it.

Rules for this folder:

- Hard rules 1 to 6 in [AGENTS.md](../AGENTS.md) apply here too. The app has its own id, URL
  protocol, home folder and ports, and runs beside both the official app and Organon.
- Code copied from `app/` keeps its MIT notice ([app/LICENSE.md](../app/LICENSE.md)).
- Rust builds are heavy on the 16 GB Mac: build with `-j 4`, and never next to a desktop `tsc`.
