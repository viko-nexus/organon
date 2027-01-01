---
name: doctor
description: Diagnose and fix Organon problems such as connection failures, offline hosts, terminals not attaching, auth or update issues. Use when the user reports something broken or misbehaving in Organon itself ("Organon won't connect", "my host shows offline", "terminal won't attach", "the app is stuck"), before filing feedback.
argument-hint: describe the symptom
allowed-tools: Bash(organon:*) Bash(organon:*)
---

# Organon Doctor

`organon` is an alias for the `organon` CLI: every `organon` command here also runs as `organon`.

Diagnose first, change one thing at a time, verify after each change.

## 1. Snapshot (read-only, run in parallel, tolerate failures)

- `organon status` for host service health
- `organon auth whoami` for auth and the active org
- `organon hosts list` for host reachability
- `organon --version`

## 2. Match known signatures

| Signature | Fix |
| --- | --- |
| `whoami` fails / session expired | run the command in an Organon terminal, which signs it in, or set `ORGANON_API_KEY` |
| Host service not running | `organon start` |
| CLI and desktop app version mismatch, or stale CLI | update the Organon app; its bundled CLI (`~/.organon/bin/organon`) updates with it |
| App-side misbehavior (macOS) | read the newest entries in `~/Library/Logs/Organon/main.log` for errors |

Propose the matching fix and get the user's go-ahead before running anything that changes state. Never delete data as a "fix".

## 3. Verify

Re-run the originally failing action. If it works, say exactly what was wrong and what fixed it.

## 4. Escalate with evidence

If unresolved, offer to file it with the feedback skill and carry over the collected diagnostics (versions, status output, the relevant log excerpt) so the report arrives pre-triaged. Ask before including any log content; logs can contain paths and project names.
