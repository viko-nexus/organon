# Phase 18 · One persistent Files view per local workspace

**Status: installed 2026-12-04 in [#229](https://github.com/viko-nexus/organon/pull/229).**
**Acceptance complete, 2026-12-13.** Core journeys, narrow resize, pending Save, and the two-Files
CLI close are verified on the installed app. Legacy close is covered by a focused regression.
The owner requested one Files tab under each local workspace:
file-tree clicks, chat path links and CLI path opens reuse it. Closing a file clears the content
view, not the Files tab or tree. The owner asked to continue after phase 17 installation.

**Goal:** Keep one stable Files tab and tree while changing the file displayed inside it.

**Architecture:** Reuse existing pane stores, file document store, tree layout and dirty-document
confirmation. Route normal file opens through one shared operation. Prefer the existing `files`
pane with an optional selected file, or an equally small compatible representation after checking
callers. Do not change generic chat/browser tab behavior or silently discard legacy dirty panes.

## Constraints

- No dependencies, filesystem deletion, credential changes, new service or database migration.
- One persistent Files surface for normal opens per local workspace; main/right pane placement
  follows the existing configured viewer area. Chat/browser tabs remain independent.
- Tree, chat links, terminal path links, quick-open and `organon panes open file` use the same view.
- Explicit modifier/new-tab file opens must not create another ordinary Files tab. Preserve file
  position/line navigation. Scope any intentional split behavior explicitly in tests.
- Close on the content/header and keyboard close clear the selected file first, preserving the
  Files tab/tree. Tab-level close must not unexpectedly destroy the persistent folder surface.
- Dirty file replacement and close use existing Save / Don't Save / Cancel semantics. Save errors,
  conflicts and cancel keep the current file; no asynchronous navigation race may lose edits.
- Existing extra file tabs are not forcibly removed. Reuse a canonical surface for future opens;
  keep old dirty file buffers and unrelated tabs intact until their user closes them.
- Missing files keep the persistent tab/tree and show a truthful error. The owner's image
  `File not found` report requires separate diagnosis; do not claim it fixed by tab reuse.
- English code/docs; existing Lingui messages/components; all translated locales complete if copy
  changes. One typecheck/build at a time; one independent review round maximum.

## Task 1 · Shared single-view opening and state

Relevant source under `app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/`:
`utils/openFileFromTree/`, `hooks/useWorkspaceFileNavigation/utils/openFilePaneInStore/`,
`hooks/useWorkspaceFileNavigation/useWorkspaceFileNavigation.ts`, `types.ts`,
`hooks/usePaneRegistry/components/FilesTreePane/`, `hooks/usePaneRegistry/components/FileViewLayout/`.
CLI renderer operation: `app/apps/desktop/src/renderer/routes/_authenticated/utils/runPaneLayoutOp/`.

- [x] **Archived process step:** the UI shipped in [#229](https://github.com/viko-nexus/organon/pull/229).
  This does not certify that every caller was mapped before the first edit.
- [x] Test repeated tree/chat/CLI opens: one stable tab/pane ID, file A replaced by B, line/column
  retained, existing Files pane reused, modifiers do not grow tab count, chat/browser untouched.
- [x] Targeted assertion-red and passing regressions are recorded under [implementation verification](#verification-and-owner-directed-release--2026-12-04) ([#229](https://github.com/viko-nexus/organon/pull/229)).
- [x] Implement the shared operation with the smallest compatible pane representation. Keep a
  selected-file resolver shared by tree/editor/title/path consumers rather than duplicating casts.
- [x] Run targeted helper/layout tests; commit the independently testable opening change.

## Task 2 · Close/reset and edit safety

Relevant callers: `hooks/usePaneRegistry/usePaneRegistry.tsx`, `hooks/useDirtyTabCloseGuard/`,
`hooks/useWorkspaceHotkeys/`, shared pane header/tab close actions and `state/fileDocumentStore/`.

- [x] Add tests: content close resets to empty Files view with same tab/tree; keyboard/tab close
  follows the same safe reset; dirty cancel does nothing; save succeeds then navigates; failed save
  or conflict prevents reset/replacement; Don't Save reloads/discards only after confirmation.
- [x] Reuse the existing confirmation and document save/reload behavior; targeted red/green
  safety regressions are recorded below ([#231](https://github.com/viko-nexus/organon/pull/231)).
- [x] Ensure concurrent open requests cannot let an older dialog overwrite a newer selection.
- [x] Verify legacy close, 2026-12-13: the focused layout regression closes a non-persistent File
  pane and retains its sibling, the other main tab, and the sidebar exactly. This check is at the
  layout boundary, not a claim that a legacy tab was recreated through the installed UI.

## Task 3 · Verification and shipping

- [x] Affected tests only; desktop typecheck, Biome and strict i18n if strings changed.
- [x] One independent read-only review, especially data loss, dirty guards, focus and async races.
  Verify findings and fix inline without another review round unless the owner asks.
- [x] Scratch-file UI acceptance, 2026-12-13. The combined dev-only checklist is superseded by
  the [installed checks](#installed-verification-follow-up--2026-12-04) and
  [installed follow-up](#remaining-installed-acceptance--2026-12-12), alongside the earlier
  dev editor checks. The record covers tree navigation, chat/terminal links, CLI line position,
  reuse and reopen, close, Save/Discard/Cancel, missing text files, and narrow/wide resize. It is
  not a claim that all cases ran in one development build.
- [x] Baseline pane/file state with counts/hashes, restore files and local data, prove restoration.
  Keep screenshots private; no source or credential contents published.
- [x] Merge, build, sign, privacy-scan and verify the installed bundle/API/host
  ([#229](https://github.com/viko-nexus/organon/pull/229), [#231](https://github.com/viko-nexus/organon/pull/231)).
  The exact original installer gates are not proved by the surviving log.

## Verification and owner-directed release · 2026-12-04

Implementation is committed through `c245df2` on the feature branch. The existing file pane carries
`persistentFilesView`; resetting changes it back to `files` without changing its pane/tab identity.
Tree/chat opens share the same operation; CLI open/close uses a guarded async wrapper before the
pure layout operation. Existing extra file tabs are not automatically removed.

Fresh verification passed **44 tests across six affected files**, desktop typecheck, Biome across
23 changed source files, and strict i18n. Assertion-red was observed before stable tree-pane reuse,
CLI reuse, main-area reuse and line-position compatibility fixes. Helper tests cover cancel,
save success/conflict/error, discard completion and stale confirmation ordering. These are helper
and store tests, not real editor UI evidence.

The implementation worker and first reviewer exhausted their context. Fresh reviewer attempts
failed before completing a report because upstream OAuth credentials were expired. **No successful
independent safety review is claimed.** Real UI Save / Don't Save / Cancel, keyboard/header/tab
close and all navigation journeys remain unverified. Scratch files were baselined, proven unchanged
and removed; no real project files were edited for these checks. The development app was stopped.

After being informed of these review/E2E limits, the owner explicitly requested merge, build and
install on 2026-12-04. This is an owner-directed release exception, not a passing review or E2E
result. Build/sign/privacy and idle/owner-presence install checks still apply, with rollback kept.
The separate reported missing-image path remains undiagnosed.

## Installed verification follow-up · 2026-12-04

[Implementation #229](https://github.com/viko-nexus/organon/pull/229) was merged at
[202d92a](https://github.com/viko-nexus/organon/commit/202d92a5bd2b743421da65cf640af6ad8ce04071).
Read-only recovery verification found the installed app's bundle hash equal to the signed
candidate, `codesign --verify --deep --strict` passing, app identity `com.vikonexus.organon`,
version `2.0.9`, and HTTP 200 from both the local desktop API and authenticated host project list.
The prior bundle remains available for rollback. The installer task ended without a completion
record: its exact copy/restart time and idle/presence gates cannot be proven from the truncated
log. No second installation was performed.

- [x] Core installed journeys checked with the owner, 2026-12-04,
  [#229](https://github.com/viko-nexus/organon/pull/229): tree A/B navigation in one Files view;
  header close keeps Files/tree; Cancel retains edits; Save preserves edits; Don't Save drops only
  the new unsaved change. Saved scratch content was also verified directly on disk.
- [x] Chat link ordinary click and Cmd+click, and terminal path Cmd+click, confirmed by the owner
  with screenshots. CLI `--line 2` opened Alpha with line 2 highlighted. Evidence is private and local;
  screenshots were not published.
- [x] Installed CLI repeated opens reused the same pane/tab in both sidebar and main-area tests.
  Main/sidebar test swaps did not close chat; exact layout restoration and unchanged scratch bytes
  were proved. A nonexistent scratch text file was rejected without changing the layout. This does
  not diagnose the separate missing-image report.
- [x] Development editor checks exercised actual input: replacement Save/Discard/Cancel, tab close,
  dirty close Cancel, Cmd+W, disk conflict, and directory-permission save failure. Conflicts/errors
  retained the current editor and edits. Six affected test files rerun from the desktop package:
  **44 pass, 0 fail**. An earlier root invocation failed because it omitted the desktop preload;
  it is not counted as a pass.
- [x] Scratch cleanup completed after the owner-assisted checks. The owner's saved scratch content
  was archived privately, the two original fixture contents restored and hash-verified, then only
  the generated fixture folder was removed. The selected scratch view was cleared through the
  normal close guard first; Files/tree and chat remained. Development pane/preferences baseline
  restoration had already been proved before stopping the development app.
- [x] Independent safety review completed 2026-12-04 after the initial OAuth blocker. Findings
  and fixes are recorded below and shipped in [#231](https://github.com/viko-nexus/organon/pull/231).
- Narrow layout was not measured in the December 4 pass. The later installed resize check and
  remaining asynchronous coverage are recorded below.

Private evidence is kept under the local Organon data directory as `phase18-evidence` and
`install-229`; no public evidence URL exists. Product feedback that Files and Terminal tabs are
hard to distinguish was recorded as a separate proposal, not implemented in this verification task.

- [x] Terminal tab label, 2026-12-04: [#234](https://github.com/viko-nexus/organon/pull/234), merged as
  [99dc0d1d6](https://github.com/viko-nexus/organon/commit/99dc0d1d6d572fb79c66996138786438c8bbf527).
  Terminal tabs read "Terminal" (or the user's rename); the shell or agent title moved to the tab
  tooltip. Chat and other tabs keep their labels. 26 panes tests passed; one independent review found
  no defects. Installed as 2.0.9: bundle hash equal to the signed candidate, valid signature, HTTP 200
  from the local API and host. The owner confirmed the installed tab bar, 2026-12-06.
The separate reported missing-image path remains undiagnosed. The missing-text-file acceptance
check does not cover that report.

## Remaining installed acceptance · 2026-12-12

- [x] Installed resize pass: on December 12, a native drag narrowed the scratch Files pane from
  about 622 to 335 window points and back. Alpha stayed open; the tree collapsed at narrow width
  and returned at the original width. AX bounds and screenshots agree.
- [x] Pending Save modal in the full editor, 2026-12-13
  ([installed #304](https://github.com/viko-nexus/organon/pull/304)). A 3.66-second lock on a
  scratch Alpha file let the native driver observe Loading before input, after Escape, and after
  an outside click. Alpha on disk stayed unchanged while pending. Releasing the lock saved the
  exact edit and opened Beta without changing it. The lock was removed and both original hashes
  were restored before removing the scratch workspace. No installed code or settings changed.
- [x] CLI close with dirty main-area Files and a second Files view in the sidebar, 2026-12-13
  ([installed #304](https://github.com/viko-nexus/organon/pull/304)). The sidebar's New Tab › Files
  launcher created a separate pane. CLI close by the main pane ID prompted for `alpha.txt` only.
  Cancel returned `The layout change was not applied.` in 1.70 seconds and preserved the dirty
  main editor, both pane layouts, and both disk hashes.

Native evidence: Cua Driver 0.73.7 ran against the installed app in a generated workspace. The
scratch window and workspace were removed. An initial drag affected the shared divider while
another workspace was active; the divider was restored to the same measured screen position before
continuing in the scratch window. No owner file was edited. Screenshots are private and local.
[PR #304](https://github.com/viko-nexus/organon/pull/304) adds the desktop bridge's reply deadline to
the renderer guard. An unapplied request returns a precondition failure instead of reporting the
unchanged layout as success. A late choice cannot start Save or Discard or close the pane; an
in-flight Save can finish without closing it after expiry. Mounted fixtures exercised Cancel with
two Files panes and deferred Save with Escape/outside input.

- [x] Installed on 2026-12-13 at 00:45 WITA from [merge `480bb7376`](https://github.com/viko-nexus/organon/commit/480bb7376848feb9f523ca4c72f5e880b3167e24).
  Local signature, both bundle hashes, desktop API, and Rust chat list passed. Previous bundle kept
  for rollback.
- [x] Installed CLI close with a dirty main Files pane and Changes in the sidebar, 2026-12-13.
  Cancel returned `The layout change was not applied.` in 1.47 seconds. A second request timed out
  after 10 seconds; choosing Don't Save after that preserved the unsaved buffer, exact pane layout,
  and both disk hashes. The CLI reused the existing main Files view; the separate sidebar launcher
  later allowed the exact two-Files case above. Both scratch runs restored their original file
  hashes before removing their own workspace and window. No owner files were edited.

## Safety review fixes · 2026-12-04

The owner's independent source review of
[#229](https://github.com/viko-nexus/organon/pull/229) completed after bypassing a stalled skill
invocation with a direct-source review request. It found three P2 defects. The earlier OAuth-blocked
review status above is historical, not the final outcome of that review.

| Finding | Reproduction and expected behavior | Fix and verification |
| --- | --- | --- |
| FS-1 · CLI close guards the wrong Files pane | Dirty Files in main plus empty Files in sidebar: close the main pane by ID. Before the fix the main file view resets without a dialog; expected confirmation for the actual target. | The close guard resolves `op.paneId` in both areas instead of choosing the canonical sidebar Files. A real mounted-store/document/dialog regression failed with expected `file`, received `files`, then passed. Cancel keeps the main edit/view. |
| FS-2 · Pending Save can be dismissed | Start asynchronous Save then press Escape or click outside. Expected: do not dismiss the modal and expose an editable view before Save completes. | Shared Alert blocks dismissal while an action is pending. Real Radix/DOM regression failed before the change and passed afterward. |
| FS-3 · Old Save closes a newer dialog | Replace a pending confirmation with a newer request, then resolve/reject the old action. Expected: old completion cannot close or unlock the new dialog; displaced confirmation settles as cancelled. | Each Alert opening has an owning identity. Stale action completion cannot mutate the new dialog; replacing an alert invokes the displaced `onDismiss`. Three regression assertions failed before the fix and passed afterward. |

Each finding has a separate fix/test commit. No new dependencies or user-facing strings were added.
The integrated targeted run passed **54 tests across eight Files/Alert test files**. Desktop
`tsc --noEmit`, Biome on all four changed source/test files, strict compilation of existing locale
catalogs, and `git diff --check` passed. Initial typechecks were blocked by isolated-worktree setup:
missing generated routes/icons/catalogs and dependency links resolving original-checkout private
classes. Worktree-local package links and ignored generated artifacts resolved those failures.

One independent review round of the fixes completed on a functioning fork route after the fresh
reviewer failed OAuth before reading code. It reported no verified defects in the three fixes and
checked direct callers; it did not execute UI or tests. No second review round is claimed.

**Owner-assisted fixture checks passed, 2026-12-04:** automated page evaluation was rejected by
worktree isolation, so no alternate automation path was used. The owner then operated the actual
fixed Alert in a controlled Organon browser fixture. During an eight-second Save, Escape/outside
click left the loading dialog open; completion closed it. A second request opened Beta while Alpha
was saving: Beta remained open after Alpha completed and could then be cancelled. The displaced
Alpha confirmation emitted dismissal as expected. Screenshots and the owner's confirmations support
these fixture-specific results, not a full-editor or installed-fix E2E pass.

The first temporary browser run's exact original pane layout restoration was proved. After the
owner closed the manual-test pane, the browser list was empty; its server was stopped and no
fixture process or listener remained. No real document was modified. Private evidence remains
local; no public screenshot URL exists.

On 2026-12-04 the owner explicitly requested PR completion, merge and installation of
[#231](https://github.com/viko-nexus/organon/pull/231). Release proceeds with the full-editor
asynchronous/CLI-close UI scenarios still unverified, not silently counted as passing. Signature,
privacy scan, idle chats, owner presence, rollback and installed hash/API/host checks remain required.
No additional code-review round is planned; the completed independent fix review remains the source
review evidence.

- [x] Installed, 2026-12-04: [#231](https://github.com/viko-nexus/organon/pull/231) merged as
  [2f8018264](https://github.com/viko-nexus/organon/commit/2f8018264d86a44d1c3f275ada525a36ebee9c8b),
  built, signed and privacy-scanned (404 files, no home paths; native build metadata with home paths
  was removed from the package inputs first), native modules smoke-tested, then installed as 2.0.9.
  The installer ended after copying; a read-only check found the installed bundle hash equal to the
  candidate, a valid signature, and HTTP 200 from the local API and host. No reinstall; the previous
  bundle is kept for rollback. Full-editor async Save and CLI close were unverified at this
  installation; they were later verified on [#304](https://github.com/viko-nexus/organon/pull/304).

## Acceptance

One persistent Files tab displays at most one selected file in normal local-workspace navigation.
Closing the view preserves the tab and tree. No edit is lost without the user's explicit discard,
all entry points share behavior, and existing chat/browser/legacy dirty tabs are not destroyed.
