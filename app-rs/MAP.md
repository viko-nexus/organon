# Organon Next host: port map

What is answered in Rust. Since phase 13 R4 no host-service runs behind the Rust host: a
procedure or input it does not answer is refused with one tRPC error (`BAD_REQUEST`, "This host
does not answer <path> with this input"), and every `ORGANON_NEXT_*` switch below is always on.
Plan and rules: [docs/app-rs/host-port-plan.md](../docs/app-rs/host-port-plan.md). Update this
file in the same commit as each port.

States: `open`, `claimed <session> <date>`, `done <date>` (with its replay result).

## tRPC procedures

| Wave | Router | Rust | State |
|---|---|---|---|
| 0 | `health` | `check` | done 2026-11-22, replay 2/2 |
| 6-5d | `system.updateStatus`, `system.update`, `host.info`, `host.apiToken` | `host_info::update_status`, `update`, `info`, `api_token` | done 2026-12-25 ([#510](https://github.com/viko-nexus/organon/pull/510)), replay 8/8, with `ORGANON_NEXT_HOST_REST=1`, on since 6-5f; a desktop-started host is never updatable; since 6-5g ([#513](https://github.com/viko-nexus/organon/pull/513)) the desktop host's JWT is minted from its `auth-token.enc`, read here |
| 6-5c | `sessions.installedAgents` | `installed_agents::answer` | done 2026-12-25 ([#508](https://github.com/viko-nexus/organon/pull/508)), replay 1/1, with `ORGANON_NEXT_HOST_REST=1`, on since 6-5f |
| 1d | `config` (reads) | `getConfigContent`, `getConfigFiles` | done 2026-11-23, replay 12/12 |
| 2b | `config.shouldShowSetupCard`, `config.getWorkspaceRunDefinition` | `shouldShowSetupCard`, `getWorkspaceRunDefinition` | done 2026-11-23, replay 56/56 (with the writes below) |
| 1a | `workspace` (reads) | `get`, `repositories`, `list` | done 2026-11-22, replay 15/15 |
| 1c | `workspace.gitStatus` | `gitStatus` | done 2026-11-23, replay 7/7 |
| 1b | `filesystem` (reads) | `listDirectory`, `readFile`, `getMetadata`, `statPath`, `browseHost` | done 2026-11-22, replay 44/44 |
| 1d | `filesystem` (search) | `resolveFileReference` | done 2026-11-23, replay 24/24 |
| 1e | `filesystem` (search) | `searchFiles`, `searchContent` | done 2026-11-23, replay 83/83 |
| 1c | `git` (reads) | `listBranches`, `getBaseBranch`, `listCommits`, `getCommitFiles` | done 2026-11-23, replay 23/23 |
| 1c | `git` (reads, part 2) | `getBranchSyncStatus`, `getDiff` | done 2026-11-23, replay 23/23 |
| 1c | `git` (reads, part 3) | `getDiffBulk`, `readDiffSideFile`, `getDiffPatch` | done 2026-11-23, replay 28/28 |
| 1a | `tagFolders` (reads) | `list` | done 2026-11-22, replay 4/4 |
| 4 | `ports.getAll` | | moves with the port scanner: its state lives in the original (`pageWatch` was removed on 2026-12-24) |
| 5-2 | `issues.getContent` | `issues::get_content` | done 2026-12-01 ([#178](https://github.com/viko-nexus/organon/pull/178)), replay 27/27 |
| 2-0 | the write connection and the write harness (`--effects`) | `db::open_read_write`, `write_db`, `effects` | done 2026-11-23, replay 7/7 (writes still answered by the original) |
| 2a | `settings` (the `host_settings` row) | `branchPrefix.get`, `branchPrefix.set`, `chatRetention.get`, `chatRetention.set`, `claudeInstructions.get`, `claudeInstructions.set`, `claudeInstructions.reset`, `worktreeLocation.get`, `worktreeLocation.set` | done 2026-11-23, replay 60/60 |
| 2a | `settings.agentConfigs` | `list`, `add`, `update`, `restoreDefault`, `remove`, `reorder`, `resetToDefaults` | done 2026-11-23, replay 50/50; with `ORGANON_NEXT_HOST_REST_2=1` (6-5h, [#515](https://github.com/viko-nexus/organon/pull/515)) an empty table is seeded here under the write lock, switched on in [#519](https://github.com/viko-nexus/organon/pull/519) |
| 2a | `settings.roles`, `settings.claudeRoles` | `roles.list`, `create`, `update`, `setProvider`, `runAllOnProvider`, `remove`; `claudeRoles.get`, `save`, `reset`, `skills` | done 2026-11-23, replay 44/44; removed from both hosts 2026-12-16 when the roles became agents (D-98, [#351](https://github.com/viko-nexus/organon/pull/351)) |
| 2b | `config.updateConfig`, `config.writeConfigFile` | `updateConfig`, `writeConfigFile` | done 2026-11-23, replay 56/56 |
| 2c | `filesystem` (writes) | `writeFile`, `createDirectory`, `createUniqueEntry`, `removeEmptyDirectory`, `removeFileIfUnchanged`, `deletePath`, `movePath` (`copyPath` had no caller; removed from host-service 2026-12-25, D-118) | done 2026-11-23, replay 81/81 |
| 2d | `attachments.upload`, `read`, `delete` | `upload`, `read`, `delete` | done 2026-11-24, replay 43/43 |
| 3-0 | the bridge to the original's event bus and git status cache (`POST /front-door/bridge`) | `bridge::Bridge::publish` | done 2026-11-26 ([#151](https://github.com/viko-nexus/organon/pull/151)), every wave replayed 622/622 on both hosts; since R4 it tells this host's own `/events` clients and posts nothing |
| 3a | `project` reads: `list`, `get`, `findBackfillConflict`, `listDeleted`, `deletionImpact` | `project::list`, `get`, `find_backfill_conflict`, `list_deleted`, `deletion_impact` | done 2026-11-26 ([#152](https://github.com/viko-nexus/organon/pull/152)), replay 23/23 |
| 3a | `workspaceCreation.listProjectWorktrees`, `searchBranches` | `workspace_creation::list_project_worktrees`, `search_branches` | done 2026-11-26 ([#153](https://github.com/viko-nexus/organon/pull/153)), replay 22/22; with `ORGANON_NEXT_HOST_REST_2=1` (6-5h, [#515](https://github.com/viko-nexus/organon/pull/515)) a first page with `refresh: true` fetches here, switched on in [#519](https://github.com/viko-nexus/organon/pull/519) |
| 3a | `project.findByPath` (local cases), `project.detectExternalWorktrees` | `project::find_by_path`, `external_worktrees::detect` | done 2026-11-26 ([#154](https://github.com/viko-nexus/organon/pull/154)), replay 18/18 |
| 3b | `project.update`, `setIcon`, `setColor`, `setWorktreeBaseDir`, `setNamingInstructions`, `setSparseCheckoutPaths`, `setBranchPrefix` | `project_settings::update`, `set_icon`, `set_color`, `set_worktree_base_dir`, `set_naming_instructions`, `set_sparse_checkout_paths`, `set_branch_prefix` | done 2026-11-27 ([#155](https://github.com/viko-nexus/organon/pull/155)), replay 36/36 |
| 3c | `git.stageFile`, `unstageFile`, `stageAll`, `unstageAll`, `discardChanges`, `discardAllUnstaged`, `discardAllStaged`, `setBaseBranch` | `git_write::stage_file`, `unstage_file`, `stage_all`, `unstage_all`, `discard_changes`, `discard_all_unstaged`, `discard_all_staged`, `set_base_branch` | done 2026-11-27 ([#156](https://github.com/viko-nexus/organon/pull/156)), replay 33/33 |
| 3c | `git.commit` | `git_write::commit` | done 2026-11-27 ([#157](https://github.com/viko-nexus/organon/pull/157)), replay 12/12 |
| 3d | `git.fetchBranches`, `git.push`; git's environment for every git write | `git_remote::fetch_branches`, `push`; `git_env::for_repo` | done 2026-11-27 ([#158](https://github.com/viko-nexus/organon/pull/158)), replay 24/24 |
| 3d, second part | `git.checkoutBranch`, `git.renameBranch`; the bridge's `cancelNaming` and `branchChosen` | `git_branch::checkout_branch`, `rename_branch` | done 2026-11-27 ([#159](https://github.com/viko-nexus/organon/pull/159)), replay 28/28 |
| 3e, first part | `project.create` (`empty`, `folder`, `importLocal`), `project.initializeGit` | `project_create::create`, `initialize_git` | done 2026-11-27 ([#160](https://github.com/viko-nexus/organon/pull/160)), replay 41/41 |
| 3e, second part | `project.create` (`clone`, `template`), `project.setup` | `project_clone::create`, `setup` | done 2026-11-27 ([#161](https://github.com/viko-nexus/organon/pull/161)), replay 64/64 |
| 3e, third part | `project.restore` | `project_clone::restore` | done 2026-11-27 ([#169](https://github.com/viko-nexus/organon/pull/169)), replay 7/7 |
| 4-1 | `tagFolders.upsert`, `tagFolders.delete`; the bridge's `tagFolders` | `tag_folders::upsert`, `delete` | done 2026-11-27 ([#171](https://github.com/viko-nexus/organon/pull/171)), replay 17/17 |
| 4-2 | `workspace.update`; the bridge's `nameChosen` | `workspace_update::update` | done 2026-11-28 ([#173](https://github.com/viko-nexus/organon/pull/173)), replay 15/15 |
| 4-6 | `panes`, `notifications` | | done 2026-12-19 (6-4e-1, [#411](https://github.com/viko-nexus/organon/pull/411)); a Rust chat's `newTab` and the `close` that ends its terminal (7-2, [#518](https://github.com/viko-nexus/organon/pull/518)), switched on in [#519](https://github.com/viko-nexus/organon/pull/519) |
| 3 | `workspaces` (writes), `workspace.delete` | | move with the git writes and workspaces |
| cloud | `attachments.importFromCloud`, `attachments.materializeIntoWorkspace` | | removed, not ported: `materializeIntoWorkspace` with the cloud sandbox run mode (D-80 step 3), `importFromCloud` and the CLI's unreachable cloud upload on 2026-12-22 ([D-112](../docs/product/decisions.md#d-112--2026-12-22--test-base-urls-for-the-usage-readers-and-the-last-cloud-leftovers-go)) |
| 5-2 | `settings.branchPrefix.gitInfo` | `settings::branch_prefix_git_info` | done 2026-12-01 ([#178](https://github.com/viko-nexus/organon/pull/178)), replay 27/27 |
| — | `agentProfiles`, with the agents' skills (`listSkills`, `installSkill`, `setSkillEnabled`, `removeSkill`) | `agent_profiles`, `agent_skills` | Rust only ([phase 19](../docs/plan/phase-19-openbot-agents-and-fallback.md)); host-service only declares the types |
| 6 | `sessions` | `list`, `get`, `read`, `resume`; `send`, `close` for Rust's chats | done 2026-12-16/17 ([#361](https://github.com/viko-nexus/organon/pull/361), [#367](https://github.com/viko-nexus/organon/pull/367)), reads equal to Node's on 193 chats; `create` and `import` still enter host-service, which asks the front door to run the chat first |
| 3 | `git` (writes), `workspaceCreation`, `workspaceCleanup`, `project` | the parts above (3-0 to 3e) | wave 3 done 2026-11-27 as scoped; moved on: workspace create, restore and destroy after waves 4 and 6, `project.remove` and `project.purge` to wave 4, `workspaceCreation.adopt` with the v1 migration, `searchRemoteBranches` to wave 5 (removed 2026-12-22, D-112) |
| 5-1 | `pullRequests.historyByWorkspaces`, `getLinkedWorkspace`, `unlinkFromWorkspace` | `pull_requests::history_by_workspaces`, `get_linked_workspace`, `unlink_from_workspace` | done 2026-11-28 ([#176](https://github.com/viko-nexus/organon/pull/176)), replay 24/24 |
| 5-4a | `github.getWorkItem` | `github::get_work_item` | done 2026-12-01 ([#180](https://github.com/viko-nexus/organon/pull/180)), replay 25/25 |
| 5 | `workspaceCreation.searchGitHubIssues`, `searchPullRequests`, `getRepoContributors`, `getPullRequestRowDetails` | | open: `gh` first, then Octokit; the replay's fake GitHub API (5-4a) serves both; `searchPullRequests` refusals worded as Node's with `ORGANON_NEXT_HOST_REST_2=1` (6-5h, [#515](https://github.com/viko-nexus/organon/pull/515)), switched on in [#519](https://github.com/viko-nexus/organon/pull/519) |
| 4-6 | `pullRequests.getByWorkspaces`, `refreshByWorkspaces`, `createForWorkspace` | | after wave 6, with the pull request runtime, the git watcher and the event bus |
| — | `pullRequests` (11) and `github` (13) that nothing calls, and `workspaceCreation.searchRemoteBranches` (cloud workspaces only) | | not ported ([D-82](../docs/product/decisions.md)); the 11 `pullRequests` and 13 `github` removed from host-service 2026-12-25 ([D-118](../docs/product/decisions.md#d-118--2026-12-25--procedures-with-no-caller-leave-host-service)); `searchRemoteBranches` removed from host-service 2026-12-22 ([D-112](../docs/product/decisions.md#d-112--2026-12-22--test-base-urls-for-the-usage-readers-and-the-last-cloud-leftovers-go)) |
| 6-1 | `git.getPullRequest`, `git.getCheckJobLogs`, `agentTooling.listMcpServers`, `project.listGitHubRepositories` | `pull_requests::get_pull_request`, `get_check_job_logs`, `mcp_servers::list`, `github_repositories::list` | done 2026-12-18 ([#385](https://github.com/viko-nexus/organon/pull/385)), replay 34/34 |
| 6-2 | `linkPreview.get` | `link_preview::get` | done 2026-12-18 ([#386](https://github.com/viko-nexus/organon/pull/386)), replay 14/14, and 32/32 once on live links |
| 6-4a | `git.getStatus`, `git.getDiffStatsByWorkspaces` | `git_status::get_status`, `get_diff_stats_by_workspaces` | done 2026-12-18 ([#387](https://github.com/viko-nexus/organon/pull/387)), replay 26/26; since 6-4b the last answer is kept and patched from the git watcher here, and `/events` gives its `git:watch` to it; with `ORGANON_NEXT_HOST_REST=1` (6-5b) `getStatus` answers its refusals here as the original words them, and `listMcpServers` waits for the login shell |
| 6 | `agents`, `terminalAgents`, `usage` | | open |
| 6-5e | `promptSuggestions.next` | `prompt_suggestions::next` | done 2026-12-25 ([#511](https://github.com/viko-nexus/organon/pull/511)), replay 4/4, with `ORGANON_NEXT_HOST_REST=1`, on since 6-5f |
| — | `agentJobs` (9), `agentTooling.listSlashCommands`, `workspaces.aiRename` and `generateBranchName`: no caller in the desktop, the CLI or the shared packages (searched 2026-12-18) | | not ported; removed from host-service 2026-12-25, with `filesystem.copyPath` and `git.getPullRequestThreads`, `replyToReviewThread` and `setReviewThreadResolution` ([D-118](../docs/product/decisions.md#d-118--2026-12-25--procedures-with-no-caller-leave-host-service)) |
| — | `project.setTagSetting`, `deleteTagSetting`: the desktop's fallback for a host without `tagFolders`, which Rust answers since 4-1 | | not ported |
| ? | `sandbox`, `teleport`, `mobile` | | check reachability first |

## Other routes

| Wave | Route | State |
|---|---|---|
| 0 | every other HTTP route and WebSocket | not found (404) since R4; `/next/terminals`, `/next/pull-requests`, `/next/workspace-lock`, `/next/events` and `/next/chats/*`, which only host-service called, were removed |
| 4 | `/events`, `/terminal/*`, `/browser/*` | Rust: `/events` checks `wsAuth`'s secret itself; `/terminal/*` answers 503 until the terminal layer runs (`/fwd` removed on 2026-12-24, D-114) |
| 20.2 | `/chat-v3/trpc` | Rust reads lists, session metadata, pages, outlines, and item bodies, and runs every chat (Node's chat runtime retired in phase 20 step 7-r7; `rust-chat-on` is no longer read since 7-r8) |
| 20.2 | `/chat-v3/sessions/:sessionId/stream` | Rust replays stored events for closed sessions and streams the chats it runs |
| 20.3+ | Other `/chat-v3/*` calls | answered by Rust ([phase 20](../docs/plan/phase-20-rust-agent-runtime.md)); anything else is not found |
| ? | `/desktop/*` (cloud sandboxes only) | check reachability first |
