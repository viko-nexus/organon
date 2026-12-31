# Phase 29 · Electron main logic in the Rust host

**Status: planned (D-132). Survey again at the start; the step list below is a draft.**

The shell stays Electron (D-131). Main keeps windows, the browser pane and CDP, menus, tray,
the updater, notifications and dialogs. Pure logic moves to host procedures.

Survey 2027-01-01 (main `b1eec183f1`), candidates ranked by value against risk:

1. Automations (`main/lib/automations`, about 2.1K lines: store in the desktop `local.db`,
   scheduler, dispatcher, procedures served by local-api). In the host, `organon automations` and
   scheduled runs work without the desktop. Risk: data move from `local.db` to `host.db`.
2. The `viewer-github` router (270 lines, Octokit in main; the host has `github.rs` already).
3. local-api (814 lines: identity, profile, nudges; the CLI's loopback "cloud").
4. Settings that need no Electron (the CLI writes `local.db` behind main today).
5. The resource-metrics process tree (main keeps Electron's own metrics).
6. `system` detection and `attachments.writeIntoWorktree`.

Draft steps: viewer-github; system and attachments; automations store with an idempotent import
and backup; automations scheduler and dispatcher; `automation.*` from the host; local-api user and
settings; settings without Electron; resource metrics. E2E: automations create, scheduled run that
survives a restart, PR viewer, an upgrade over an existing `local.db`.
