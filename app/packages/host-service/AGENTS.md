# host-service

A types package. The Node host-service runtime retired in phase 13 (D-130): the Rust host in
`app-rs/crates/host` answers every procedure. This package keeps the tRPC router source so the
desktop, the CLI and workspace-client compile against `AppRouter` (D-78 A), plus a few helpers
they still import at runtime (see the `exports` in `package.json`).

- A router change here must match what the Rust host serves. Keep router changes additive, and
  raise `MIN_HOST_SERVICE_VERSION` (`packages/shared/src/host-version.ts`) when a client needs a
  newer host.
- `drizzle.config.ts` authors new host database migrations from `src/db/schema.ts` into
  `app-rs/crates/host/host-migrations` (`bun run generate`).
