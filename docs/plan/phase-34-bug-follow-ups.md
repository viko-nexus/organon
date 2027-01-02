# Phase 34 · Bug follow-ups from phases 32 and 33

**Status: started 2027-01-02.** Only bugs, per the owner's focus rule (2027-01-02: finish the
roadmap first, no new tasks except bugs). The step list below is fixed (D-129).

## Survey (2027-01-02, main `08dfa4cbb2`)

The open follow-ups of [phase 32](phase-32-follow-ups.md#follow-ups-from-e2e) and
[phase 33](phase-33-v1-terminals-to-rust.md#follow-ups), sorted into bugs and non-bugs. Each step
starts with a short read-only check of its cause; a step whose cause turns out not to be a bug is
dropped with its evidence.

Not bugs, left out: the cargo cache in CI (needs the owner's Actions settings), the `GH_TOKEN`
note (E2E briefs use a fake `gh`), and the dev app killing a leftover daemon at boot (by design).

## Steps

- [x] 34-1 ([#758](https://github.com/viko-nexus/organon/pull/758), 2027-01-02) The "You're all set" toast at top-right covers the two New Workspace header buttons.
- [x] 34-2 ([#759](https://github.com/viko-nexus/organon/pull/759), 2027-01-02) The Hosts settings page says "No hosts yet." while the local host runs.
- [x] 34-3 ([#760](https://github.com/viko-nexus/organon/pull/760), 2027-01-02) Four `trpc/plugins.test.ts` tests fail on main (no first-party `notion` manifest since
  phase 27).
- [x] 34-4 ([#757](https://github.com/viko-nexus/organon/pull/757), 2027-01-02) One `health.check` is answered outside Rust right after a reopen (install-754: 1 of 133).
- [x] 34-5 ([#761](https://github.com/viko-nexus/organon/pull/761), 2027-01-02) After a resume (#753), a second pane still bound to the old chat ID shows an empty chat,
  and a pending memory review of the old ID counts 0 sent items.
- [x] 34-6 ([#758](https://github.com/viko-nexus/organon/pull/758), 2027-01-02) A stale comment in `terminalInputModeReclaimer.ts` still names the terminal-host daemon.
- [x] E2E in the dev app (2027-01-02, main `b78e89f45f`): 6/6 PASS. Evidence in
  `~/.organon/evidence/phase-34-e2e/results.md` on the owner's laptop (not in git).
  - The star-nag toast sits at y 92-182, clear of the header buttons (y 10-38), at 1470 px and at
    560 px; a default toast still shows bottom-right.
  - Settings > Hosts lists "This device", online; no Remote access section; delete disabled.
  - `plugins.test.ts` 7/7.
  - A fresh host answered `health.check` with 503 three times, then 200; `/next/stats` showed
    `originalCalls: 0` after start, after a restart and at the end.
  - After a forced resume (fake agent, no quota), the old chat ID returns all 16 events under the
    new chat and streams its live events; a prompt to the old ID gets 409 and starts no agent. The
    renderer moves a pane off the old ID within about a second, so this was proven on the host.
  - No data lost across the restart: journal rows 1-30 without gaps.
- [ ] Install: one build and install at the end. Rollback: install-754.

## Follow-ups

- From E2E (none block this phase):
  - Settings > Hosts > This device shows Worktrees as "Host unavailable" with "Only host owners
    can change this location", and no members: owner status comes from the cloud member list.
  - In windows 600 px or narrower, toasts take the full width and cover the collapsed sidebar icons
    or the composer's Send button.
  - With two panes on one chat, every finished turn starts two "suggest the next message" runs
    (one with a single pane); each costs quota on a real agent.
