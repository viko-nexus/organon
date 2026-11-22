# app-rs

The Rust + TypeScript rebuild of Organon: a separate app, built beside `app/` to match it feature
for feature (D-55). Organon in `app/` stays TypeScript and is not migrated.

Organon Next: a thin Electron shell, a Rust core and the React + Vite UI (D-57). Docs:
[docs/app-rs/](../docs/app-rs/README.md).

| Path | What |
|---|---|
| `crates/host` | The Rust host. Today: the spike slice of host-service ([spike-host-service.md](../docs/app-rs/spike-host-service.md)). |
| `scripts/` | Measurement scripts used by the spikes. |

Run from `app-rs/`, with `cargo` from Homebrew's `rustup` (`/opt/homebrew/opt/rustup/bin`):

```sh
cargo test -j 4
cargo clippy -j 4 --all-targets -- -D warnings
cargo build -j 4 --release
HOST_DB_PATH=/path/to/copy/host.db target/release/organon-next-host --check-refs
```

Point the host at a read-only copy of Organon's `host.db`, never at the live file.

Rules for this folder:

- Hard rules 1 to 6 in [AGENTS.md](../AGENTS.md) apply here too. The app has its own id, URL
  protocol, home folder and ports, and runs beside both the official app and Organon.
- Code copied from `app/` keeps its MIT notice ([app/LICENSE.md](../app/LICENSE.md)).
- Rust builds are heavy on the 16 GB Mac: build with `-j 4`, and never next to a desktop `tsc`.
