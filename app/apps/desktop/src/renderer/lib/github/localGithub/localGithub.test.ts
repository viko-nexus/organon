import { describe, expect, test } from "bun:test";
import type { HostServiceClient } from "renderer/lib/host-service-client";
import { localGithub } from "./localGithub";

interface Sent {
	method: string;
	path: string;
	headers?: Record<string, string>;
	body?: string;
}

function hostAnswering(
	answer: (sent: Sent) => Promise<{
		status: number;
		headers?: Record<string, string>;
		body: string;
	}>,
) {
	const sent: Sent[] = [];
	const host = {
		viewerGithub: {
			status: { query: async () => ({ available: true }) },
			getAttachmentUrl: { query: async () => ({ url: "https://signed" }) },
			fetch: {
				mutate: async (request: Sent) => {
					sent.push(request);
					const { status, headers = {}, body } = await answer(request);
					return { status, headers, body };
				},
			},
		},
	} as unknown as HostServiceClient;
	return { sent, github: localGithub(() => host) };
}

const json = { "content-type": "application/json; charset=utf-8" };
const pr = { repoFullName: "acme/widgets", number: 7 };

describe("GitHub with this machine's login", () => {
	test("without a local login, says so instead of borrowing anyone's", async () => {
		const { github } = hostAnswering(async () => {
			throw Object.assign(new Error("No GitHub login on this machine"), {
				data: { code: "PRECONDITION_FAILED" },
			});
		});
		await expect(
			github.setPullRequestState.mutate({ ...pr, state: "closed" }),
		).rejects.toMatchObject({
			data: { code: "PRECONDITION_FAILED" },
			message: "No GitHub login on this machine",
		});
	});

	test("without a running host, has no login and signs nothing", async () => {
		const github = localGithub(() => null);
		expect(await github.status.query()).toEqual({ available: false });
		expect(await github.getAttachmentUrl.query({ url: "x" })).toEqual({
			url: null,
		});
	});

	test("asks GitHub's API through the host and passes GitHub's refusal on as its code", async () => {
		const { github, sent } = hostAnswering(async () => ({
			status: 405,
			headers: json,
			body: JSON.stringify({ message: "Pull Request is not mergeable" }),
		}));
		await expect(
			github.mergePullRequest.mutate({ ...pr, mergeMethod: "squash" }),
		).rejects.toMatchObject({
			data: { code: "CONFLICT" },
			message: "Pull Request is not mergeable",
		});
		expect(sent).toHaveLength(1);
		expect(sent[0]).toMatchObject({
			method: "PUT",
			path: "/repos/acme/widgets/pulls/7/merge",
		});
		expect(JSON.parse(sent[0]?.body ?? "")).toEqual({ merge_method: "squash" });
		expect(sent[0]?.headers?.authorization).toBeUndefined();
	});

	test("losing the connection to GitHub is unavailability, not a bug", async () => {
		const { github } = hostAnswering(async () => {
			throw Object.assign(new Error("Connect Timeout Error"), {
				data: { code: "SERVICE_UNAVAILABLE" },
			});
		});
		await expect(github.getPullRequestStack.query(pr)).rejects.toMatchObject({
			data: { code: "SERVICE_UNAVAILABLE" },
		});
	});

	test("a server error that GitHub answers with stays an internal error", async () => {
		const { github, sent } = hostAnswering(async () => ({
			status: 502,
			body: "Server Error",
		}));
		await expect(
			github.setPullRequestDraft.mutate({ ...pr, draft: true }),
		).rejects.toMatchObject({ data: { code: "INTERNAL_SERVER_ERROR" } });
		expect(sent[0]).toMatchObject({ method: "POST", path: "/graphql" });
	});

	test("a background merge that GitHub rejects surfaces GitHub's reason as a conflict", async () => {
		const { github } = hostAnswering(async () => ({
			status: 200,
			headers: json,
			body: JSON.stringify({
				status: "failed",
				details: { message: "#12 is a draft" },
			}),
		}));
		await expect(
			github.requestPullRequestMerge.mutate({
				...pr,
				mergeAction: "merge_queue",
			}),
		).rejects.toMatchObject({
			data: { code: "CONFLICT" },
			message: "#12 is a draft",
		});
	});

	test("a comment is trimmed and checked before it reaches GitHub", async () => {
		const { github, sent } = hostAnswering(async () => ({
			status: 201,
			headers: json,
			body: JSON.stringify({ id: 1, html_url: "https://github.com/c/1" }),
		}));
		expect(
			await github.addPullRequestComment.mutate({ ...pr, body: "  hi  " }),
		).toEqual({ id: 1, url: "https://github.com/c/1" });
		expect(JSON.parse(sent[0]?.body ?? "")).toEqual({ body: "hi" });
		await expect(
			github.addPullRequestComment.mutate({ ...pr, body: "   " }),
		).rejects.toMatchObject({ data: { code: "BAD_REQUEST" } });
		expect(sent).toHaveLength(1);
	});
});
