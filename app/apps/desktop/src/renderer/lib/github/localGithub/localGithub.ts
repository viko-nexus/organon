import { Octokit } from "@octokit/core";
import {
	githubErrorCode,
	type PullRequestOnGithub,
	pullRequestOnGithub,
} from "@organon/shared/pull-request-github";
import {
	getLocalHostServiceClient,
	type HostServiceClient,
} from "renderer/lib/host-service-client";
import { z } from "zod";

const GITHUB_API = "https://api.github.com";
type Method = "GET" | "POST" | "PUT" | "PATCH" | "DELETE";

/** A refusal with the code clients branch on (`error.data.code`), as main's router sent it. */
export class LocalGithubError extends Error {
	readonly code: string;
	readonly data: { code: string };
	constructor(code: string, message: string, options?: { cause?: unknown }) {
		super(message, options);
		this.name = "LocalGithubError";
		this.code = code;
		this.data = { code };
	}
}

/**
 * Octokit's `fetch`, run by this machine's host: it signs the request in with the GitHub
 * login here (`viewerGithub.fetch`), so the token never reaches the renderer.
 */
function hostFetch(host: HostServiceClient): typeof fetch {
	return (async (input: string | URL | Request, init?: RequestInit) => {
		const url = new URL(String(input));
		if (url.origin !== GITHUB_API) {
			throw new LocalGithubError("BAD_REQUEST", `Not GitHub's API: ${url}`);
		}
		const answer = await host.viewerGithub.fetch
			.mutate({
				method: (init?.method ?? "GET") as Method,
				path: `${url.pathname}${url.search}`,
				headers: Object.fromEntries(
					Object.entries((init?.headers ?? {}) as Record<string, string>),
				),
				body: typeof init?.body === "string" ? init.body : undefined,
			})
			.catch((error: unknown) => {
				const code = (error as { data?: { code?: unknown } } | null)?.data
					?.code;
				// No code: the host itself is out of reach.
				throw new LocalGithubError(
					typeof code === "string" ? code : "SERVICE_UNAVAILABLE",
					error instanceof Error ? error.message : String(error),
					{ cause: error },
				);
			});
		const empty = [101, 204, 205, 304].includes(answer.status);
		return new Response(empty ? null : answer.body, {
			status: answer.status,
			headers: answer.headers,
		});
	}) as typeof fetch;
}

/** The host's own refusal, wherever Octokit wrapped it. */
function hostRefusal(error: unknown): LocalGithubError | null {
	for (let cause = error, depth = 0; cause && depth < 5; depth++) {
		if (cause instanceof LocalGithubError) return cause;
		cause = (cause as { cause?: unknown }).cause;
	}
	return null;
}

const pullRequestInput = z.object({
	repoFullName: z.string().regex(/^[\w.-]+\/[\w.-]+$/),
	number: z.number().int().positive(),
});
const body = z.string().trim().min(1).max(65536);
const sha = z.string().min(7).max(64).optional();

/**
 * Pull requests as the person at this machine, with their own GitHub login (`GH_TOKEN`, a git
 * credential helper, or `gh`), which only this machine's host holds. Never a workspace host's:
 * a cloud sandbox or someone else's machine would act as whoever set it up.
 */
export function localGithub(
	host: () => HostServiceClient | null = getLocalHostServiceClient,
) {
	function procedure<S extends z.ZodType, T>(
		schema: S,
		fallback: string | ((input: z.infer<S>) => string),
		run: (pr: PullRequestOnGithub, input: z.infer<S>) => Promise<T>,
	) {
		return async (raw: z.input<S>): Promise<T> => {
			const parsed = schema.safeParse(raw);
			if (!parsed.success) {
				throw new LocalGithubError("BAD_REQUEST", parsed.error.message);
			}
			const input = parsed.data as z.infer<S> &
				z.infer<typeof pullRequestInput>;
			const client = host();
			if (!client) {
				throw new LocalGithubError(
					"SERVICE_UNAVAILABLE",
					"This machine's host is not running",
				);
			}
			const octokit = new Octokit({ request: { fetch: hostFetch(client) } });
			const [owner = "", repo = ""] = input.repoFullName.split("/");
			try {
				return await run(
					pullRequestOnGithub(
						{
							graphql: (query, variables) => octokit.graphql(query, variables),
							request: (route, parameters) =>
								octokit.request(route, parameters),
						},
						{ owner, repo, number: input.number },
					),
					input,
				);
			} catch (error) {
				const refusal = hostRefusal(error);
				if (refusal) throw refusal;
				throw new LocalGithubError(
					githubErrorCode(error),
					error instanceof Error && error.message
						? error.message
						: typeof fallback === "string"
							? fallback
							: fallback(input),
					{ cause: error },
				);
			}
		};
	}

	return {
		status: {
			query: async (): Promise<{ available: boolean }> => {
				const client = host();
				if (!client) return { available: false };
				try {
					return await client.viewerGithub.status.query();
				} catch {
					return { available: false };
				}
			},
		},

		getAttachmentUrl: {
			query: async (input: { url: string }): Promise<{ url: string | null }> =>
				(await host()?.viewerGithub.getAttachmentUrl.query(input)) ?? {
					url: null,
				},
		},

		getPullRequestDetail: {
			query: procedure(
				pullRequestInput.extend({ activity: z.boolean().optional() }),
				(input) => `Failed to read pull request #${input.number}`,
				(pr, input) => pr.detail({ activity: input.activity }),
			),
		},

		getPullRequestThreads: {
			query: procedure(
				pullRequestInput,
				"Failed to read review threads",
				(pr, input) =>
					pr.threads((error) =>
						console.warn(
							`[viewerGithub.getPullRequestThreads] ${input.repoFullName}#${input.number}:`,
							error instanceof Error ? error.message : error,
						),
					),
			),
		},

		getPullRequestDiff: {
			query: procedure(pullRequestInput, "Failed to read the diff", (pr) =>
				pr.diff(),
			),
		},

		addPullRequestComment: {
			mutate: procedure(
				pullRequestInput.extend({ body }),
				"GitHub refused the comment.",
				(pr, input) => pr.comment(input.body),
			),
		},

		replyToPullRequestThread: {
			mutate: procedure(
				pullRequestInput.extend({
					commentId: z.number().int().positive(),
					body,
				}),
				"GitHub refused the reply.",
				(pr, input) => pr.reply(input.commentId, input.body),
			),
		},

		setPullRequestThreadResolution: {
			mutate: procedure(
				pullRequestInput.extend({
					threadId: z.string().min(1),
					resolved: z.boolean(),
				}),
				"GitHub refused to update the thread.",
				(pr, input) => pr.resolveThread(input.threadId, input.resolved),
			),
		},

		mergePullRequest: {
			mutate: procedure(
				pullRequestInput.extend({
					mergeMethod: z.enum(["merge", "squash", "rebase"]),
					commitMessage: z.string().trim().min(1).optional(),
				}),
				"GitHub refused the merge.",
				(pr, input) =>
					pr.merge({
						mergeMethod: input.mergeMethod,
						commitMessage: input.commitMessage,
					}),
			),
		},

		setPullRequestState: {
			mutate: procedure(
				pullRequestInput.extend({ state: z.enum(["open", "closed"]) }),
				"GitHub refused to change the pull request.",
				(pr, input) => pr.setState(input.state),
			),
		},

		setPullRequestDraft: {
			mutate: procedure(
				pullRequestInput.extend({ draft: z.boolean() }),
				"GitHub refused to change the draft state.",
				(pr, input) => pr.setDraft(input.draft),
			),
		},

		getPullRequestStack: {
			query: procedure(
				pullRequestInput,
				"Failed to read the pull request's stack",
				(pr) => pr.stack(),
			),
		},

		requestPullRequestMerge: {
			mutate: procedure(
				pullRequestInput.extend({
					mergeMethod: z.enum(["merge", "squash", "rebase"]).optional(),
					mergeAction: z
						.enum(["default", "direct_merge", "merge_queue"])
						.optional(),
					sha,
				}),
				"GitHub refused the merge.",
				(pr, input) =>
					pr.requestMerge({
						mergeMethod: input.mergeMethod,
						mergeAction: input.mergeAction,
						sha: input.sha,
					}),
			),
		},

		getPullRequestMergeResult: {
			query: procedure(
				pullRequestInput.extend({ uuid: z.string().min(1).max(200) }),
				"Failed to read the merge result",
				(pr, input) => pr.mergeResult(input.uuid),
			),
		},

		createPullRequestStack: {
			mutate: procedure(
				pullRequestInput.extend({
					pullRequests: z.array(z.number().int().positive()).min(2).max(100),
				}),
				"GitHub refused to create the stack.",
				(pr, input) => pr.createStack(input.pullRequests),
			),
		},

		enqueuePullRequest: {
			mutate: procedure(
				pullRequestInput.extend({ sha }),
				"GitHub refused to add the pull request to the merge queue.",
				(pr, input) => pr.enqueue(input.sha),
			),
		},

		dequeuePullRequest: {
			mutate: procedure(
				pullRequestInput,
				"GitHub refused to remove the pull request from the queue.",
				(pr) => pr.dequeue(),
			),
		},
	};
}

export type LocalGithub = ReturnType<typeof localGithub>;
