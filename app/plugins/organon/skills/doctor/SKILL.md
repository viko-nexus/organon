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
| `whoami` fails / session expired | `organon auth login` |
| Host shows offline | `organon hosts wake <id>`; confirm the machine is awake and online |
| Host service not running | `organon start` |
| A host set up with `organon hosts add` is offline or broken | re-run `organon hosts add <ssh-target>`; it checks each step and fixes only what is wrong. On Linux its log is `ssh <ssh-target> journalctl --user -u organon-host -n 50` |
| `hosts add` cannot reach or set up the machine | confirm `ssh <ssh-target>` works from here, the remote is macOS or glibc Linux (x64 or arm64; Alpine and Windows are not supported), and it has `curl` |
| Private repos will not clone on a host added with `hosts add` | sign in GitHub there: `ssh -t <ssh-target> gh auth login` (install `gh` first if missing) |
| Linux host stops when the user logs out of it | enable lingering on that machine: `loginctl enable-linger` |
| `hosts add` stops on an empty or invalid `/etc/machine-id` (cloned VM or container image) | on that machine, `sudo rm -f /etc/machine-id && sudo systemd-machine-id-setup`, then re-run `hosts add`. The user runs this, since it needs sudo on their box |
| `organon pages publish` in a Organon terminal fails with "Not a member of organization" | `organon update`; newer CLIs use the desktop app's account inside its terminals |
| CLI and desktop app version mismatch, or stale CLI | `organon update` |
| `workspaces`, `agents`, or `terminals` inside a local workspace fails with "No cloud workspace … in this organization" | the account has cloud workspaces, so these default to the cloud; add `--local` (or `--host <id>`) |
| An agent in a cloud workspace keeps an old sign-in after reconnecting Claude or Codex | `organon workspaces restart <id>`; it ends every terminal and agent there, so ask first |
| A cloud workspace was archived by mistake | `organon workspaces unarchive <id>`; within 7 days it keeps its disk, after that it starts fresh from its environment |
| App-side misbehavior (macOS) | read the newest entries in `~/Library/Logs/Organon/main.log` for errors |

Propose the matching fix and get the user's go-ahead before running anything that changes state. Never delete data as a "fix".

## 3. Verify

Re-run the originally failing action. If it works, say exactly what was wrong and what fixed it.

## 4. Escalate with evidence

If unresolved, offer to file it with the feedback skill and carry over the collected diagnostics (versions, status output, the relevant log excerpt) so the report arrives pre-triaged. Ask before including any log content; logs can contain paths and project names.
