import { publicProcedure, router } from "../..";

type GithubStarState = "starred" | "not_starred" | "unknown";

/**
 * Organon is private, so there is no public repository to star. Both calls
 * answer without running `gh`: "unknown" hides every star prompt, and `star`
 * reports failure so nothing is shown as starred.
 */
export async function checkGithubStarred(): Promise<GithubStarState> {
	return "unknown";
}

export async function starGithubRepo(): Promise<boolean> {
	return false;
}

export const createGithubStarRouter = () => {
	return router({
		checkStarred: publicProcedure.query(() => checkGithubStarred()),
		star: publicProcedure.mutation(() => starGithubRepo()),
	});
};
