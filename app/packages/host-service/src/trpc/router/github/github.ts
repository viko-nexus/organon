import { TRPCError } from "@trpc/server";
import { z } from "zod";
import { protectedProcedure, router } from "../../index";
import { githubRequestError } from "../workspace-creation/shared/github-search";
import { createGithubWorkItemLoader } from "./work-item";

const loadWorkItem = createGithubWorkItemLoader();

export const githubRouter = router({
	/** A pull request or issue at a glance, for a chip's hover card. */
	getWorkItem: protectedProcedure
		.input(
			z.object({
				owner: z.string().min(1),
				repo: z.string().min(1),
				kind: z.enum(["pr", "issue"]),
				number: z.number().int().positive(),
			}),
		)
		.query(async ({ ctx, input }) => {
			try {
				return await loadWorkItem(await ctx.github(), input);
			} catch (error) {
				throw githubRequestError(error, ctx.credentials);
			}
		}),
});

/**
 * GitHub rejects pull request actions for conflicts, branch protection,
 * missing reviews and stale heads. Those are states of the PR, not host bugs,
 * so they get a non-500 code (500s page Sentry) and GitHub's own wording,
 * which is the only text that says which of them happened.
 */
export function actionRejectionError(
	error: unknown,
	fallback: string,
): TRPCError {
	if (error instanceof TRPCError) return error;

	const status =
		typeof error === "object" && error !== null && "status" in error
			? Number((error as { status: unknown }).status)
			: null;
	const message =
		error instanceof Error && error.message ? error.message : fallback;

	// GraphQL rejections arrive as errors in a 200 response — no status, but
	// still the PR's state talking (already queued, not in a queue, not draft).
	if (
		status === null &&
		typeof error === "object" &&
		error !== null &&
		"errors" in error
	) {
		return new TRPCError({ code: "BAD_REQUEST", message, cause: error });
	}

	switch (status) {
		// 405 not mergeable (conflicts/draft), 409 head branch moved on.
		case 405:
		case 409:
			return new TRPCError({ code: "CONFLICT", message, cause: error });
		case 401:
			return new TRPCError({ code: "UNAUTHORIZED", message, cause: error });
		case 403:
			return new TRPCError({ code: "FORBIDDEN", message, cause: error });
		case 404:
			return new TRPCError({ code: "NOT_FOUND", message, cause: error });
		case 422:
			return new TRPCError({ code: "BAD_REQUEST", message, cause: error });
		default:
			return new TRPCError({
				code: "INTERNAL_SERVER_ERROR",
				message,
				cause: error,
			});
	}
}
