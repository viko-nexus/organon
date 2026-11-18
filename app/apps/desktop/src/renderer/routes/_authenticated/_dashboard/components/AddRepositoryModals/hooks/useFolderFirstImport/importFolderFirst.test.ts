import { beforeEach, describe, expect, it, mock } from "bun:test";
import type { GitInitDecision } from "renderer/stores/git-init-confirm";
import {
	type FolderImportClient,
	type ImportFolderFirstDeps,
	importFolderFirst,
} from "./importFolderFirst";

const hostUrl = "http://host-service";
const repoPath = "/repos/octocat";
const cloudError = {
	url: "https://github.com/octocat/hello.git",
	message: "cloud-down",
};

const findByPathMock = mock(
	async (): Promise<{
		candidates: { id: string; name: string }[];
		cloudErrors: (typeof cloudError)[];
		needsGitInit?: boolean;
		childRepoPaths?: string[];
	}> => ({
		candidates: [],
		cloudErrors: [],
	}),
);
const setupMock = mock(async () => ({ repoPath }));
const createMock = mock(
	async (input: { name: string; mode: { repoPath: string } }) => ({
		projectId: `created-${input.name}`,
		repoPath: input.mode.repoPath,
	}),
);
const finalizeSetupMock = mock(() => undefined);
const requestGitInitMock = mock(
	async (
		_repoPath: string,
		_childRepoPaths: string[],
	): Promise<GitInitDecision> => ({
		kind: "cancel",
	}),
);
const clientUrls: string[] = [];

function startImport(overrides: Partial<ImportFolderFirstDeps> = {}) {
	return importFolderFirst({
		pickDirectory: async () => ({ canceled: false, path: repoPath }),
		waitForHostReady: async () => hostUrl,
		getClient: (url) => {
			clientUrls.push(url);
			return {
				project: {
					findByPath: { query: findByPathMock },
					setup: { mutate: setupMock },
					create: { mutate: createMock },
				},
			} as unknown as FolderImportClient;
		},
		requestGitInit: requestGitInitMock,
		finalizeSetup: finalizeSetupMock,
		messages: {
			hostUnavailable: () => "host unavailable",
			cloudUnreachable: (first) =>
				`Couldn't reach cloud for ${first.url}: ${first.message}`,
			multipleProjects: (candidates) => `multiple: ${candidates.length}`,
			someReposFailed: (failed, total) =>
				`failed ${failed.length}/${total}: ${failed.map((f) => `${f.repoPath} (${f.message})`).join(", ")}`,
		},
		...overrides,
	});
}

describe("importFolderFirst", () => {
	beforeEach(() => {
		for (const fn of [
			findByPathMock,
			setupMock,
			createMock,
			finalizeSetupMock,
			requestGitInitMock,
		]) {
			fn.mockClear();
		}
		clientUrls.length = 0;
		findByPathMock.mockResolvedValue({ candidates: [], cloudErrors: [] });
		requestGitInitMock.mockResolvedValue({ kind: "cancel" });
	});

	it("reports cloud lookup errors instead of creating a duplicate local import when no candidates exist", async () => {
		findByPathMock.mockResolvedValue({
			candidates: [],
			cloudErrors: [cloudError],
		});
		const onError = mock(() => undefined);

		const result = await startImport({ onError });

		expect(result).toBeNull();
		expect(clientUrls).toEqual([hostUrl]);
		expect(findByPathMock).toHaveBeenCalledWith({ repoPath });
		expect(onError).toHaveBeenCalledWith(
			"Couldn't reach cloud for https://github.com/octocat/hello.git: cloud-down",
		);
		expect(createMock).not.toHaveBeenCalled();
		expect(setupMock).not.toHaveBeenCalled();
		expect(finalizeSetupMock).not.toHaveBeenCalled();
	});

	it("imports with init after the user confirms a non-git folder", async () => {
		findByPathMock.mockResolvedValue({
			candidates: [],
			cloudErrors: [],
			needsGitInit: true,
		});
		requestGitInitMock.mockResolvedValue({ kind: "init" });
		const onError = mock(() => undefined);

		const result = await startImport({ onError });

		expect(requestGitInitMock).toHaveBeenCalledWith(repoPath, []);
		expect(createMock).toHaveBeenCalledWith({
			name: "octocat",
			mode: { kind: "importLocal", repoPath, initIfNeeded: true },
		});
		expect(finalizeSetupMock).toHaveBeenCalledWith(hostUrl, {
			projectId: "created-octocat",
			repoPath,
		});
		expect(result).toEqual({
			projectId: "created-octocat",
			repoPath,
		});
		expect(onError).not.toHaveBeenCalled();
	});

	it("does nothing when the user cancels the git-init confirmation", async () => {
		findByPathMock.mockResolvedValue({
			candidates: [],
			cloudErrors: [],
			needsGitInit: true,
		});
		requestGitInitMock.mockResolvedValue({ kind: "cancel" });
		const onError = mock(() => undefined);

		const result = await startImport({ onError });

		expect(result).toBeNull();
		expect(requestGitInitMock).toHaveBeenCalledWith(repoPath, []);
		expect(createMock).not.toHaveBeenCalled();
		expect(finalizeSetupMock).not.toHaveBeenCalled();
		expect(onError).not.toHaveBeenCalled();
	});

	it("imports the chosen repositories inside a non-git folder, one by one", async () => {
		const existing = `${repoPath}/existing`;
		const fresh = `${repoPath}/fresh`;
		findByPathMock.mockImplementation(async (input?: unknown) => {
			const path = (input as { repoPath: string }).repoPath;
			if (path === repoPath) {
				return {
					candidates: [],
					cloudErrors: [],
					needsGitInit: true,
					childRepoPaths: [existing, fresh, `${repoPath}/skipped`],
				};
			}
			return {
				candidates: path === existing ? [{ id: "p-existing", name: "e" }] : [],
				cloudErrors: [],
			};
		});
		setupMock.mockResolvedValue({ repoPath: existing });
		requestGitInitMock.mockResolvedValue({
			kind: "importRepos",
			repoPaths: [existing, fresh],
		});
		const onError = mock(() => undefined);

		const result = await startImport({ onError });

		expect(requestGitInitMock).toHaveBeenCalledWith(repoPath, [
			existing,
			fresh,
			`${repoPath}/skipped`,
		]);
		expect(setupMock).toHaveBeenCalledWith({
			projectId: "p-existing",
			mode: { kind: "import", repoPath: existing },
		});
		expect(createMock).toHaveBeenCalledTimes(1);
		expect(createMock).toHaveBeenCalledWith({
			name: "fresh",
			mode: { kind: "importLocal", repoPath: fresh },
		});
		expect(finalizeSetupMock).toHaveBeenCalledTimes(2);
		expect(result).toEqual({ projectId: "p-existing", repoPath: existing });
		expect(onError).not.toHaveBeenCalled();
	});

	it("keeps importing after one repository fails and reports the failure", async () => {
		const broken = `${repoPath}/broken`;
		const fine = `${repoPath}/fine`;
		findByPathMock.mockImplementation(async (input?: unknown) => {
			const path = (input as { repoPath: string }).repoPath;
			if (path === repoPath) {
				return {
					candidates: [],
					cloudErrors: [],
					needsGitInit: true,
					childRepoPaths: [broken, fine],
				};
			}
			if (path === broken) throw new Error("boom");
			return { candidates: [], cloudErrors: [] };
		});
		requestGitInitMock.mockResolvedValue({
			kind: "importRepos",
			repoPaths: [broken, fine],
		});
		const onError = mock(() => undefined);

		const result = await startImport({ onError });

		expect(result).toEqual({ projectId: "created-fine", repoPath: fine });
		expect(finalizeSetupMock).toHaveBeenCalledTimes(1);
		expect(onError).toHaveBeenCalledWith(`failed 1/2: ${broken} (boom)`);
	});
});
