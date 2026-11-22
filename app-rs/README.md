# app-rs

The Rust + TypeScript rebuild of Organon: a separate app, built beside `app/` to match it feature
for feature (D-55). Organon in `app/` stays TypeScript and is not migrated.

Status, 2026-11-22: empty. Nothing is built until the owner approves the plan in
[docs/app-rs/](../docs/app-rs/README.md).

Rules for this folder:

- Hard rules 1 to 6 in [AGENTS.md](../AGENTS.md) apply here too. The app has its own id, URL
  protocol, home folder and ports, and runs beside both the official app and Organon.
- Code copied from `app/` keeps its MIT notice ([app/LICENSE.md](../app/LICENSE.md)).
- Rust builds are heavy on the 16 GB Mac: build with `-j 4`, and never next to a desktop `tsc`.
