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

- [ ] 34-1 The "You're all set" toast at top-right covers the two New Workspace header buttons.
- [ ] 34-2 The Hosts settings page says "No hosts yet." while the local host runs.
- [ ] 34-3 Four `trpc/plugins.test.ts` tests fail on main (no first-party `notion` manifest since
  phase 27).
- [ ] 34-4 One `health.check` is answered outside Rust right after a reopen (install-754: 1 of 133).
- [ ] 34-5 After a resume (#753), a second pane still bound to the old chat ID shows an empty chat,
  and a pending memory review of the old ID counts 0 sent items.
- [ ] 34-6 A stale comment in `terminalInputModeReclaimer.ts` still names the terminal-host daemon.
- [ ] E2E in the dev app.
- [ ] Install: one build and install at the end. Rollback: install-754.

## Follow-ups
