# Organon CLI Current-State Reference

This document records the CLI surface implemented in `packages/cli` as of
2026-05-12. Public user-facing docs live in
`apps/docs/content/docs/cli/`.

## Source Of Truth

- CLI package: `packages/cli`
- CLI config: `packages/cli/cli.config.ts`
- Command files: `packages/cli/src/commands/**/command.ts`
- Command groups: `packages/cli/src/commands/**/meta.ts`
- CLI framework: `packages/cli-framework/src`
- Built version: `0.2.14`

To regenerate a command inventory:

```bash
find packages/cli/src/commands -type f -name 'command.ts' | sort
```

For rendered help, build or use the bundled binary and run:

```bash
organon --help
organon <group> --help
organon <group> <command> --help
```

## Top-Level Commands

```text
organon agents
organon auth
organon automations
organon hosts
organon organization
organon projects
organon sessions
organon start
organon status
organon stop
organon terminals
organon workspaces
```

Aliases:

| Alias | Target |
| --- | --- |
| `auto` | `automations` |
| `org` | `organization` |
| `term` | `terminals` |
| `ws` | `workspaces` |

## Implemented Command Tree

```text
agents
  create
  list
auth
  logout
  whoami
automations
  create
  delete
  get
  list
  logs
  pause
  prompt
    get
    set
  resume
  run
  update
hosts
  list
organization
  list
  members
    list
  switch
projects
  create
  list
  setup
sessions
  close
  create
  list
  open
  read
  resume
  send
terminals
  create
workspaces
  create
  delete
  list
  open
  update
```

There are no `devices` or `host` command groups in the current CLI. Host
server lifecycle is handled by top-level `start`, `status`, and `stop`.

## Global Options

| Option | Env | Notes |
| --- | --- | --- |
| `--json` | | Prints the command data payload as formatted JSON. No `{ "data": ... }` envelope. |
| `--quiet` | | Prints IDs for arrays or single objects when possible; falls back to JSON otherwise. |
| `--api-key <key>` | `ORGANON_API_KEY` | Uses an API key instead of the stored one. |
| `--help`, `-h` | | Recognized at root, group, and leaf command levels. |
| `--version`, `-v` | | Prints the CLI version. |

Agent/CI mode defaults output to JSON when any of these environment
variables are set to a non-empty value:

```text
CLAUDE_CODE
CLAUDECODE
CLAUDE_CODE_ENTRYPOINT
CODEX_CLI
GEMINI_CLI
ORGANON_AGENT
CI
```

## Runtime State

CLI runtime state is under `ORGANON_HOME_DIR`, defaulting to
`~/.organon`.

| Path | Purpose |
| --- | --- |
| `~/.organon/config.json` | Stored API key and active organization ID. |
| `~/.organon/host/<organizationId>/manifest.json` | Host service PID, endpoint, auth token, and organization ID. |
| `~/.organon/host/<organizationId>/host.db` | Host service SQLite database. |

## Desktop Shim

The desktop app installs an app-managed shim at
`<ORGANON_HOME_DIR>/bin/organon` (`~/.organon/bin/organon` by default)
when the app starts. Organon desktop terminals prepend that directory to
`PATH`, so the bundled CLI is available in app-launched terminals. The CLI
ships only inside the desktop app and updates with it (D-135).

The desktop app uses the same host manifest schema and home tree in
production, so a desktop-started host service and a CLI-started host
service can discover each other through the same manifest path.

Desktop-managed terminals also set `ORGANON_ORGANIZATION_ID` to the
workspace's organization. The CLI prefers that invocation-scoped value over
the active organization stored in `config.json`, which keeps workspace and
host routing aligned without changing the user's global CLI selection.

## Distribution

The desktop app has its own bundling script,
`apps/desktop/scripts/build-bundled-cli.ts`, which compiles the CLI into
`apps/desktop/dist/resources/bin/organon` for the Electron package target.

## Current Notes And Gaps

- `organon sessions` (`create`, `list`, `read`, `send`, `close`, `resume`,
  `import`, `open`) manages chat-only ACP sessions through the host
  `sessions.*` router. The host accepts only supported chat providers, with no
  terminal fallback (`organon agents` and `organon terminals` remain the
  terminal-backed namespaces).
- Required named options are enforced by the parser, but help output does
  not visually mark named options as required. Positional required args are
  marked.
- `ORGANON_API_URL`, `ORGANON_WEB_URL`, and `RELAY_URL` are baked into
  built binaries by `cli.config.ts`. Runtime shell overrides are mainly for
  dev builds and custom compile environments.
- `readConfig()` parses `config.json` directly. A malformed config file can
  still surface as a raw JSON parse failure.
- `start` has different JSON shapes for an already-running host
  (`{ pid, endpoint }`) and a newly started host
  (`{ pid, port, organizationId }`).
- `stop` removes the manifest after normal termination, but if the initial
  `SIGTERM` call itself throws, the command returns an error before
  `removeManifest()`.
- `spawnHostService()` inherits the parent `process.env` before applying
  host-specific overrides.
