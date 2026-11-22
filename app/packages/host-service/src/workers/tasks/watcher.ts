import { execFile } from "node:child_process";
import { resolve } from "node:path";
import { promisify } from "node:util";
import {
	type FindNestedRepoRootsOptions,
	type FindNestedRepoRootsResult,
	findNestedRepoRoots,
} from "@organon/workspace-fs/watch-scan";
import { gitLaunch } from "../../runtime/git/git-binary";
import { listGitIgnoredDirs } from "../../runtime/git/ignored-dirs.ts";
import { defineWorkerTask } from "../define-worker-task.ts";

export const nestedRepositoriesTask = defineWorkerTask<
	{
		rootPath: string;
		options: Omit<FindNestedRepoRootsOptions, "signal" | "now">;
	},
	FindNestedRepoRootsResult
>({
	type: "watcher/nested-repositories",
	handler: ({ rootPath, options }) => findNestedRepoRoots(rootPath, options),
});

export const ignoredDirectoriesTask = defineWorkerTask<
	{ rootPath: string; under?: readonly string[] },
	string[]
>({
	type: "watcher/ignored-directories",
	handler: ({ rootPath, under }) => listGitIgnoredDirs(rootPath, under),
});

export const gitDirectoryTask = defineWorkerTask<
	{ rootPath: string },
	string | null
>({
	type: "watcher/git-directory",
	handler: async ({ rootPath }) => {
		try {
			const git = gitLaunch();
			const { stdout } = await promisify(execFile)(
				git.command,
				["rev-parse", "--git-dir"],
				{ cwd: rootPath, timeout: 3_000, env: git.env },
			);
			return resolve(rootPath, stdout.trim());
		} catch {
			return null;
		}
	},
});

export const watcherTasks = [
	nestedRepositoriesTask,
	ignoredDirectoriesTask,
	gitDirectoryTask,
];
