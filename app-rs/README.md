# app-rs

The Rust host for Organon. It replaces host-service in place, behind the front door; React and
Electron stay in `app/` ([D-78 and D-95](../docs/product/decisions.md)).

Organon Next: a thin Electron shell, a Rust core and the React + Vite UI (D-57). Docs:
[docs/app-rs/](../docs/app-rs/README.md).

| Path | What |
|---|---|
| `crates/host` | The Rust host: every route and procedure host-service had ([host-port-plan.md](../docs/app-rs/host-port-plan.md)). Its database migrations are in `crates/host/host-migrations` and `crates/host/chat-migrations`. |
| `MAP.md` | What was answered in Rust and what went to the original, per router, until host-service retired (phase 13). |
| `scripts/` | Fixture generators and measurement scripts. |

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
| `serve` | The host. Needs `HOST_SERVICE_SECRET`; `ORGANON_NEXT_HOST_PORT` picks its port. |
| `check-refs` | Compares refs read in Rust with what Organon stored. |

Point the host at a read-only copy of Organon's `host.db`, never at the live file.

The `record` and `replay` commands, which compared this host with the original host-service,
went with host-service in phase 13 R6.

Rules for this folder:

- Hard rules 1 to 6 in [AGENTS.md](../AGENTS.md) apply here too. The app has its own id, URL
  protocol, home folder and ports, and runs beside both the official app and Organon.
- Code copied from `app/` keeps its MIT notice ([app/LICENSE.md](../app/LICENSE.md)).
- Rust builds are heavy on the 16 GB Mac: build with `-j 4`, and never next to a desktop `tsc`.
