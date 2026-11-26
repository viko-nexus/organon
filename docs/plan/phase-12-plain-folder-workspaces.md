# Phase 12 · Plain folders with files and chat, git optional

Status: **done 2026-11-26** (approved that day, "ya lanjut tahap 2 setelah trial", after the
Milestone A trial passed). Design choices: [D-77](../product/decisions.md).

## Goal

The owner wants folders to work as they do in VS Code: any folder, a plain one or a git
repository, opens with its file tree and an AI chat on the right. `git init` becomes an optional
step, not a condition (owner, 2026-11-26).

## Today (checked in the code on 2026-11-26)

- Every workspace sits on a git checkout:
  - A project is created by cloning, or by importing a folder with `initIfNeeded`, which runs
    `git init` and an empty first commit ([resolve-repo.ts L201](https://github.com/viko-nexus/organon/blob/e7b71c186/app/packages/host-service/src/trpc/router/project/utils/resolve-repo.ts#L201)).
  - A local workspace is made on the project's repository ([workspaces.ts L749](https://github.com/viko-nexus/organon/blob/e7b71c186/app/packages/host-service/src/trpc/router/workspaces/workspaces.ts#L749)).
  - Even a session gets an empty repository in the host's sessions folder
    ([create-session.ts](https://github.com/viko-nexus/organon/blob/e7b71c186/app/packages/host-service/src/trpc/router/workspace-creation/procedures/create-session.ts)).
- Git is read in several places:
  - git status and changes, in host-service and in the Rust front door ([git.rs](https://github.com/viko-nexus/organon/blob/e7b71c186/app-rs/crates/host/src/git.rs));
  - branch names and the PR sweep;
  - workspace naming.
- So D-69 opens a made folder with files and chat only after `git init`.

## The model: VS Code

The owner set the model on 2026-11-26: Organon works with folders the way VS Code does.

- **Opening a folder never asks for git.** Any folder opens with its file tree and a chat on the
  right. Git features (Changes, branch, commit, PR) show only when the folder is a repository.
- **`git init` is an action, not a condition.** Like VS Code's "Initialize Repository" in Source
  Control, it sits where Changes would be, and the owner chooses it.
- **Existing repositories are unchanged.** A project that is already a git repository works as
  today.

## Adjust what exists to that model

Every place that forces git today, checked in the code on 2026-11-26:

| Today | After phase 12 |
|---|---|
| "Open project" on a folder that is not a repository asks "Initialize git repository?" (D-17, [project.ts L481](https://github.com/viko-nexus/organon/blob/304e962ed/app/packages/host-service/src/trpc/router/project/project.ts#L481)) | Opens it as a plain folder. The dialog stays only to offer importing the repositories found inside it. |
| "Create new project" always makes a repository (`empty` mode, [project.ts L617](https://github.com/viko-nexus/organon/blob/304e962ed/app/packages/host-service/src/trpc/router/project/project.ts#L617)) | Makes a plain folder; git is the separate action. |
| "Open Chat" on a folder made with New Folder asks to `git init` (D-69) | Opens the plain folder with files and chat, no question. |
| A plain folder's workspace has no Changes | Changes shows "Initialize git" instead of an error. |
| Sessions get an empty repository in the host's sessions folder | Unchanged: the owner does not see that folder. |

## Proposed steps (each a PR with tests)

1. **Host: a project without git.** A new `project.create` mode `folder` registers an existing
   folder as it is: a repository is adopted as an import adopts it, any other folder becomes a
   project with no repository. Nothing marks it in host.db; git is read from the folder (D-77).
   Done 2026-11-26 in [#144](https://github.com/viko-nexus/organon/pull/144).
2. **Host: a local workspace on that folder.** Branch is null (`workspaces.branch` becomes nullable,
   D-77, migration `0043_workspace_branch_nullable`). Git procedures on such a workspace answer
   `NOT_A_GIT_REPOSITORY` until the folder has a `.git`; the PR sweep, the interrupted-delete
   sweep, AI rename and archive restore skip it. The Rust front door hands a failed git read
   back to host-service, as it already did, and reads a null branch. The desktop and the CLI
   take `branch: null` without a UI change yet. Done 2026-11-26 in [#145](https://github.com/viko-nexus/organon/pull/145).
3. **Desktop, new:** the folder's "Open Chat" button opens it this way with no git question. Files
   and chat work, while Changes, branch and commit are hidden. An "Initialize git" action turns it
   into a normal project later. From the step 2 review, step 3 also:
   - stops polling `workspace.gitStatus` for a workspace with no branch;
   - hides "Copy branch name" and the hover card's Branch row when there is no branch;
   - writes the branch back after "Initialize git", which also adopts a folder given `git init`
     outside Organon, so the branch shows and AI rename works again.

   Done 2026-11-26 in [#146](https://github.com/viko-nexus/organon/pull/146):
   - "Open Chat" calls `project.create` in `folder` mode;
   - the sidebar shows Files and, in place of Changes, an "Initialize git" panel;
   - Review is hidden, and git status is not read;
   - "Initialize git" calls the new `project.initializeGit`. It runs `git init` with an empty
     first commit, or adopts a repository made in the folder outside Organon, and writes the
     branch to the project's local workspaces, so the git tabs appear;
   - "Copy Branch Name" and the hover card's Branch row show only with a branch.
4. **Desktop, existing flows:** "Open project" and "Create new project" follow the table above.
   D-17 and D-69 are updated in decisions.md. `project.findByPath` must look for an existing
   project at the folder before it answers `needsGitInit`, or it offers `git init` on a plain
   folder that is already a project (found in the step 1 review).
   Done 2026-11-26 in [#147](https://github.com/viko-nexus/organon/pull/147):
   - "Open project" on a folder without git opens it with `project.create` in `folder` mode, with
     no dialog;
   - a folder that holds repositories still lists them, and the secondary action is now "Open the
     folder itself instead";
   - "Create new project" passes `initGit: false` to `empty` mode, which makes a plain folder;
   - a new workspace asked for on a folder without git (the new workspace screen defaults to a
     worktree) is created as its local workspace;
   - the pull request sweep skips such a workspace until the folder has a `.git`, then picks up
     its branch, so a `git init` done outside Organon also shows;
   - the `findByPath` point needed no host change: `folder` mode returns the existing project for
     a folder that already is one, and no flow offers `git init` any more. A plain project that
     holds repositories still shows the "Add the repositories" choice, whose "Open the folder
     itself instead" returns that project.
5. **Check:** E2E on a plain folder: open it, list files, chat, then initialise git and see
   Changes appear. Also open an existing repository and confirm nothing changed for it.
   Done 2026-11-26 in [#148](https://github.com/viko-nexus/organon/pull/148). Driven over CDP in the dev app (its own data in
   `organon-dev-data`, port 9333, renderer on :3005), with real clicks and typing:
   - **Passed:** "Create new project" with a scratch parent folder made `e2e-plain-new` with no
     `.git`. The new workspace screen, left on its default "Worktree", created a local workspace
     with `branch` null. The workspace opened with a chat pane and the Files pane.
   - **Found and fixed:** the Changes pane (the right pane area is always on) showed "No changes"
     and "Unable to load git status" for that workspace. Step 3 had only changed the older
     sidebar. The Changes pane and the "Files changed" pane now show the "Initialize git" panel
     for a workspace with no branch. They, and the top bar's activity menu (pull request and
     branch sync polling, found in review), run no git query for it.
   - **Passed after the fix:** "Initialize git" made `.git` with an initial commit on `main`. The
     workspace row got `branch = main`, and the pane switched to the git view ("Commits 0 vs
     main"). A file written to the folder then showed as an unstaged change, with "+1" in the top
     bar, once the window had focus.
   - **Unchanged for a repository:** the existing `organon-demo` workspace shows its git view in
     Changes and "Branch main" in the hover card. No `console.error` during the run.
   - **Not driven:** "Open project" (its native folder picker is out of CDP's reach; covered by
     `importFolderFirst.test.ts`), "Open Chat" on a New Folder (the owner checked it by hand), and
     sending a chat message (not sent, to keep agents and tokens out of the test).
   - **Data put back:** the dev app was stopped, `organon-dev-data/host` was restored from its
     backup (SHA-256 of both `host.db` files identical before and after), and the scratch
     folder was removed.

## Risks

- host-service and the Rust front door both change. Start after the Milestone A trial's final check
  on 2026-11-26, so the trial result is not mixed with this change.
- A repository git refuses to read (for example "dubious ownership") reads as a plain folder, as
  `findByPath` already treats it today. Nothing is changed on disk; its git features stay hidden.
- Every git caller must tolerate a workspace with no repository. Missing one shows as an error toast
  in that workspace, not as data loss.
