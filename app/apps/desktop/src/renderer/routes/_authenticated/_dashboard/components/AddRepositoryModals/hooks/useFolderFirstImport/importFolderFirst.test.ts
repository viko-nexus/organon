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
	async (input: {
		name: string;
		mode: { repoPath?: string; path?: string };
	}) => ({
		projectId: `created-${input.name}`,
		repoPath: input.mode.repoPath ?? input.mode.path ?? "",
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

	it("marks a folder that is already a project as not created, so the caller can point at it", async () => {
		findByPathMock.mockResolvedValue({
			candidates: [{ id: "existing", name: "octocat" }],
			cloudErrors: [],
		});
		const result = await startImport();
		expect(result).toEqual({
			projectId: "existing",
			repoPath,
			created: false,
		});
		expect(createMock).not.toHaveBeenCalled();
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

	it("opens a folder without git as it is, with no question", async () => {
		findByPathMock.mockResolvedValue({
			candidates: [],
			cloudErrors: [],
			needsGitInit: true,
		});
		const onError = mock(() => undefined);

		const result = await startImport({ onError });

		expect(requestGitInitMock).not.toHaveBeenCalled();
		expect(createMock).toHaveBeenCalledWith({
			name: "octocat",
			mode: { kind: "folder", path: repoPath },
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

	it("opens the folder itself when the user picks it over the repositories inside", async () => {
		const child = `${repoPath}/app`;
		findByPathMock.mockResolvedValue({
			candidates: [],
			cloudErrors: [],
			needsGitInit: true,
			childRepoPaths: [child],
		});
		requestGitInitMock.mockResolvedValue({ kind: "openFolder" });

		const result = await startImport();

		expect(requestGitInitMock).toHaveBeenCalledWith(repoPath, [child]);
		expect(createMock).toHaveBeenCalledWith({
			name: "octocat",
			mode: { kind: "folder", path: repoPath },
		});
		expect(result).toEqual({ projectId: "created-octocat", repoPath });
	});

	it("does nothing when the user cancels the choice for a folder with repositories", async () => {
		const child = `${repoPath}/app`;
		findByPathMock.mockResolvedValue({
			candidates: [],
			cloudErrors: [],
			needsGitInit: true,
			childRepoPaths: [child],
		});
		requestGitInitMock.mockResolvedValue({ kind: "cancel" });
		const onError = mock(() => undefined);

		const result = await startImport({ onError });

		expect(result).toBeNull();
		expect(requestGitInitMock).toHaveBeenCalledWith(repoPath, [child]);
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
		expect(result).toEqual({
			projectId: "p-existing",
			repoPath: existing,
			created: false,
		});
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
