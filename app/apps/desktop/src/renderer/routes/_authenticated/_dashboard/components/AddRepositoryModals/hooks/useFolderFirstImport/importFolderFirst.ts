import type { HostServiceClient } from "renderer/lib/host-service-client";
import { getBaseName } from "renderer/lib/pathBasename";
import type { ProjectSetupResult } from "renderer/react-query/projects";
import type { GitInitDecision } from "renderer/stores/git-init-confirm";

export interface MatchingProject {
	id: string;
	name: string;
}

export type FolderImportClient = {
	project: Pick<
		HostServiceClient["project"],
		"findByPath" | "setup" | "create"
	>;
};

export interface FailedRepoImport {
	repoPath: string;
	message: string;
}

export interface ImportFolderFirstDeps {
	pickDirectory: () => Promise<{ canceled: boolean; path?: string | null }>;
	waitForHostReady: () => Promise<string | null>;
	getClient: (hostUrl: string) => FolderImportClient;
	requestGitInit: (
		repoPath: string,
		childRepoPaths: string[],
	) => Promise<GitInitDecision>;
	finalizeSetup: (hostUrl: string, result: ProjectSetupResult) => void;
	onError?: (message: string) => void;
	onMultipleProjects?: (input: { candidates: MatchingProject[] }) => void;
	messages: {
		hostUnavailable: () => string;
		cloudUnreachable: (first: { url: string; message: string }) => string;
		multipleProjects: (candidates: MatchingProject[]) => string;
		someReposFailed: (failed: FailedRepoImport[], total: number) => string;
	};
}

type RegisterOutcome =
	| { kind: "imported"; result: ProjectSetupResult }
	| { kind: "multiple"; candidates: MatchingProject[] };

async function registerRepo(
	client: FolderImportClient,
	repoPath: string,
	candidates: MatchingProject[],
): Promise<RegisterOutcome> {
	const [only, ...rest] = candidates;
	if (rest.length > 0) return { kind: "multiple", candidates };
	if (only) {
		const setupResult = await client.project.setup.mutate({
			projectId: only.id,
			mode: { kind: "import", repoPath },
		});
		return {
			kind: "imported",
			result: {
				projectId: only.id,
				repoPath: setupResult.repoPath,
				created: false,
			},
		};
	}
	const result = await client.project.create.mutate({
		name: getBaseName(repoPath),
		mode: { kind: "importLocal", repoPath },
	});
	return { kind: "imported", result };
}

function errorText(err: unknown): string {
	return err instanceof Error ? err.message : String(err);
}

async function importRepos(
	deps: ImportFolderFirstDeps,
	hostUrl: string,
	client: FolderImportClient,
	repoPaths: string[],
): Promise<ProjectSetupResult | null> {
	const { finalizeSetup, onError, messages } = deps;
	const failed: FailedRepoImport[] = [];
	let first: ProjectSetupResult | null = null;
	for (const repoPath of repoPaths) {
		try {
			const response = await client.project.findByPath.query({ repoPath });
			if (response.candidates.length === 0 && response.cloudErrors[0]) {
				failed.push({
					repoPath,
					message: messages.cloudUnreachable(response.cloudErrors[0]),
				});
				continue;
			}
			const outcome = await registerRepo(client, repoPath, response.candidates);
			if (outcome.kind === "multiple") {
				failed.push({
					repoPath,
					message: messages.multipleProjects(outcome.candidates),
				});
				continue;
			}
			finalizeSetup(hostUrl, outcome.result);
			first ??= outcome.result;
		} catch (err) {
			failed.push({ repoPath, message: errorText(err) });
		}
	}
	if (failed.length > 0) {
		onError?.(messages.someReposFailed(failed, repoPaths.length));
	}
	return first;
}

export async function importFolderFirst(
	deps: ImportFolderFirstDeps,
): Promise<ProjectSetupResult | null> {
	const {
		pickDirectory,
		waitForHostReady,
		getClient,
		requestGitInit,
		finalizeSetup,
		onError,
		onMultipleProjects,
		messages,
	} = deps;
	// Pick the folder first — the native dialog is a local Electron call and
	// must not wait on the host service. Only the registration below needs it.
	let repoPath: string;
	try {
		const picked = await pickDirectory();
		if (picked.canceled || !picked.path) return null;
		repoPath = picked.path;
	} catch (err) {
		onError?.(errorText(err));
		return null;
	}

	const activeHostUrl = await waitForHostReady();
	if (!activeHostUrl) {
		onError?.(messages.hostUnavailable());
		return null;
	}

	const client = getClient(activeHostUrl);
	let candidates: MatchingProject[];
	try {
		const response = await client.project.findByPath.query({ repoPath });

		// Folder isn't a git repo: it opens as it is, the way VS Code opens a
		// folder (phase 12, D-77). When it holds repositories, the user may add
		// those instead.
		if ("needsGitInit" in response && response.needsGitInit) {
			const childRepoPaths =
				"childRepoPaths" in response ? (response.childRepoPaths ?? []) : [];
			if (childRepoPaths.length > 0) {
				const decision = await requestGitInit(repoPath, childRepoPaths);
				if (decision.kind === "cancel") return null;
				if (decision.kind === "importRepos") {
					return await importRepos(
						deps,
						activeHostUrl,
						client,
						decision.repoPaths,
					);
				}
			}
			const result = await client.project.create.mutate({
				name: getBaseName(repoPath),
				mode: { kind: "folder", path: repoPath },
			});
			finalizeSetup(activeHostUrl, result);
			return result;
		}

		candidates = response.candidates;
		if (candidates.length === 0 && response.cloudErrors.length > 0) {
			onError?.(messages.cloudUnreachable(response.cloudErrors[0]));
			return null;
		}
	} catch (err) {
		onError?.(errorText(err));
		return null;
	}

	try {
		const outcome = await registerRepo(client, repoPath, candidates);
		if (outcome.kind === "multiple") {
			if (onMultipleProjects) {
				onMultipleProjects({ candidates });
			} else {
				onError?.(messages.multipleProjects(candidates));
			}
			return null;
		}
		finalizeSetup(activeHostUrl, outcome.result);
		return outcome.result;
	} catch (err) {
		onError?.(errorText(err));
		return null;
	}
}
