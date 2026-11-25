# Phase 12 · Plain folders with files and chat, git optional

Status: **proposed 2026-11-26, waiting for the owner's go-ahead.** Not started.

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

## Proposed steps (each a PR with tests)

1. **Host: a project without git.** A new `project.create` mode `folder` registers an existing
   folder as a project with no repository; it is marked so in host.db.
2. **Host: a local workspace on that folder.** Branch is null. git status, changes, naming and the
   PR sweep skip it, and answer "not a repository" instead of failing. The same rule goes into the
   Rust front door, so a git read there never errors on such a workspace.
3. **Desktop:** the folder's "Open Chat" button opens it this way with no git question. Files and
   chat work, while Changes, branch and commit are hidden. An "Initialize git" action turns it into
   a normal project later.
4. **Check:** E2E on a plain folder: open it, list files, chat, then initialise git and see
   Changes appear.

## Risks

- host-service and the Rust front door both change. Start after the Milestone A trial's final check
  on 2026-11-26, so the trial result is not mixed with this change.
- Every git caller must tolerate a workspace with no repository. Missing one shows as an error toast
  in that workspace, not as data loss.
