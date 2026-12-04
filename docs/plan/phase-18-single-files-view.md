# Phase 18 · One persistent Files view per local workspace

**Status: approved 2026-12-04.** The owner requested one Files tab under each local workspace:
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

- [ ] Map every caller through CodeGraph before editing, including existing dirty/position paths.
- [ ] Test repeated tree/chat/CLI opens: one stable tab/pane ID, file A replaced by B, line/column
  retained, existing Files pane reused, modifiers do not grow tab count, chat/browser untouched.
- [ ] Run specific tests and observe assertion failures before production edits. If isolated
  dependencies block tests, send a test-only commit for parent red verification first.
- [ ] Implement the shared operation with the smallest compatible pane representation. Keep a
  selected-file resolver shared by tree/editor/title/path consumers rather than duplicating casts.
- [ ] Run targeted helper/layout tests; commit the independently testable opening change.

## Task 2 · Close/reset and edit safety

Relevant callers: `hooks/usePaneRegistry/usePaneRegistry.tsx`, `hooks/useDirtyTabCloseGuard/`,
`hooks/useWorkspaceHotkeys/`, shared pane header/tab close actions and `state/fileDocumentStore/`.

- [ ] Add tests: content close resets to empty Files view with same tab/tree; keyboard/tab close
  follows the same safe reset; dirty cancel does nothing; save succeeds then navigates; failed save
  or conflict prevents reset/replacement; Don't Save reloads/discards only after confirmation.
- [ ] Observe red tests. Reuse the project's confirmation and document save/reload behavior; do
  not add a second editor cache or bypass close checks for CLI opens.
- [ ] Ensure concurrent open requests cannot let an older dialog overwrite a newer selection.
- [ ] Verify legacy file panes still close safely without auto-deleting other panes. Commit.

## Task 3 · Verification and shipping

- [ ] Affected tests only; desktop typecheck, Biome and strict i18n if strings changed.
- [ ] One independent read-only review, especially data loss, dirty guards, focus and async races.
  Verify findings and fix inline without another review round unless the owner asks.
- [ ] Real dev UI using scratch files: tree click A then B; chat path link; terminal/CLI open with
  line position; repeated open; close content; reopen; dirty cancel/save/discard; missing file;
  narrow main/right layout; no duplicate normal Files tabs. Use actual input for user journeys.
- [ ] Baseline pane/file state with counts/hashes, restore files and local data, prove restoration.
  Keep screenshots private; no source or credential contents published.
- [ ] Update this phase/roadmap with real results and fixed-commit/PR links. Assigned labelled PR;
  merge after verified gates; build/sign/home-path scan; idle and owner-presence gated install with
  rollback. Verify installed bundle/API/host; do not call dev-only checks installed UI E2E.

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

## Acceptance

One persistent Files tab displays at most one selected file in normal local-workspace navigation.
Closing the view preserves the tab and tree. No edit is lost without the user's explicit discard,
all entry points share behavior, and existing chat/browser/legacy dirty tabs are not destroyed.
