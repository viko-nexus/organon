import { beforeEach, describe, expect, mock, test } from "bun:test";
import { cloudPullRequestRead } from "../toPullRequestDetail/fixtures";
import {
	mergeInBackground,
	mergePullRequest,
	type PullRequestGateways,
	type PullRequestTarget,
	readPullRequestDetail,
	setPullRequestThreadResolution,
} from "./pullRequestClient";

function gateway() {
	return {
		status: { query: mock(async () => ({ available: false })) },
		getPullRequestDetail: { query: mock(async () => cloudPullRequestRead()) },
		getPullRequestThreads: {
			query: mock(async () => ({ reviewThreads: [], fetchFailed: false })),
		},
		getPullRequestDiff: { query: mock(async () => ({ patch: "" })) },
		addPullRequestComment: { mutate: mock(async () => ({})) },
		replyToPullRequestThread: { mutate: mock(async () => ({})) },
		setPullRequestThreadResolution: { mutate: mock(async () => ({})) },
		mergePullRequest: { mutate: mock(async () => ({})) },
		setPullRequestState: { mutate: mock(async () => ({})) },
		setPullRequestDraft: { mutate: mock(async () => ({})) },
		getPullRequestStack: { query: mock(async () => null) },
		requestPullRequestMerge: {
			mutate: mock(
				async (): Promise<{ status: string; uuid?: string }> => ({
					status: "merged",
				}),
			),
		},
		getPullRequestMergeResult: {
			query: mock(
				async (): Promise<{ status: string; uuid?: string }> => ({
					status: "merged",
				}),
			),
		},
		createPullRequestStack: { mutate: mock(async () => ({ stackNumber: 1 })) },
		enqueuePullRequest: { mutate: mock(async () => ({})) },
		dequeuePullRequest: { mutate: mock(async () => ({})) },
	};
}

let local = gateway();
const deps = { local: () => local } as unknown as PullRequestGateways;
const target: PullRequestTarget = {
	organizationId: "org",
	repoFullName: "owner/repo",
	prNumber: 12,
};

beforeEach(() => {
	local = gateway();
	local.status.query.mockResolvedValue({ available: true });
});

describe("who acts on GitHub", () => {
	test("the login on this machine", async () => {
		await mergePullRequest(target, { mergeMethod: "squash" }, deps);
		expect(local.mergePullRequest.mutate).toHaveBeenCalledWith({
			repoFullName: "owner/repo",
			number: 12,
			mergeMethod: "squash",
		});
	});

	test("without a login on this machine, asks for one and calls nothing", async () => {
		local.status.query.mockResolvedValue({ available: false });
		await expect(readPullRequestDetail(target, deps)).rejects.toThrow(
			"Sign in to GitHub on this machine (gh auth login)",
		);
		expect(local.getPullRequestDetail.query).not.toHaveBeenCalled();
	});

	test("a refusal is final: nothing retries it under another identity", async () => {
		const refused = Object.assign(new Error("Not allowed"), {
			data: { code: "FORBIDDEN" },
		});
		local.setPullRequestThreadResolution.mutate.mockRejectedValueOnce(refused);
		await expect(
			setPullRequestThreadResolution(
				target,
				{ threadId: "T1", resolved: true },
				deps,
			),
		).rejects.toBe(refused);
		expect(local.setPullRequestThreadResolution.mutate).toHaveBeenCalledTimes(
			1,
		);
	});

	test("a pull request with no known repository cannot be acted on", async () => {
		await expect(
			readPullRequestDetail({ ...target, repoFullName: null }, deps),
		).rejects.toThrow("repository is unknown");
	});
});

describe("mergeInBackground", () => {
	test("polls one result id on the same gateway until GitHub settles", async () => {
		local.requestPullRequestMerge.mutate.mockResolvedValue({
			status: "pending",
			uuid: "u-1",
		});
		local.getPullRequestMergeResult.query
			.mockResolvedValueOnce({ status: "pending", uuid: "u-1" })
			.mockResolvedValueOnce({ status: "enqueued" });
		const waits: number[] = [];

		const outcome = await mergeInBackground(
			target,
			{ mergeAction: "merge_queue" },
			deps,
			{
				sleep: async (ms) => {
					waits.push(ms);
				},
				intervalMs: 5,
			},
		);

		expect(outcome).toBe("enqueued");
		expect(local.requestPullRequestMerge.mutate).toHaveBeenCalledWith({
			repoFullName: "owner/repo",
			number: 12,
			mergeAction: "merge_queue",
		});
		expect(local.getPullRequestMergeResult.query).toHaveBeenCalledTimes(2);
		expect(waits).toEqual([5, 5]);
	});

	test("stops asking after the poll limit and says the merge is still pending", async () => {
		local.requestPullRequestMerge.mutate.mockResolvedValue({
			status: "pending",
			uuid: "u-2",
		});
		local.getPullRequestMergeResult.query.mockResolvedValue({
			status: "pending",
			uuid: "u-2",
		});
		expect(
			await mergeInBackground(target, {}, deps, {
				sleep: async () => {},
				limit: 2,
			}),
		).toBe("pending");
		expect(local.getPullRequestMergeResult.query).toHaveBeenCalledTimes(2);
	});

	test("a result read that keeps failing after GitHub accepted reads as pending, not failed", async () => {
		local.requestPullRequestMerge.mutate.mockResolvedValue({
			status: "pending",
			uuid: "u-3",
		});
		local.getPullRequestMergeResult.query.mockRejectedValue(new Error("502"));
		expect(
			await mergeInBackground(target, {}, deps, { sleep: async () => {} }),
		).toBe("pending");
		expect(local.getPullRequestMergeResult.query).toHaveBeenCalledTimes(3);
	});

	test("an API that predates the background merge reads as unavailable", async () => {
		local.requestPullRequestMerge.mutate.mockRejectedValue(
			new Error(
				'No procedure found on path "integration.github.requestPullRequestMerge"',
			),
		);
		expect(await mergeInBackground(target, {}, deps)).toBe("unavailable");
	});
});
