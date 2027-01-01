import { z } from "zod";
import { protectedProcedure, router } from "../../index";
import { needsRustHost } from "../agent-profiles";

/** GitHub's answer to one `fetch`, as text. */
export interface ViewerGithubResponse {
	status: number;
	headers: Record<string, string>;
	body: string;
}

// Answered by the Rust host (app-rs viewer_github.rs) with this machine's GitHub login; it
// refuses relayed callers, so the login never acts for another machine.
export const viewerGithubRouter = router({
	status: protectedProcedure.query((): { available: boolean } =>
		needsRustHost(),
	),
	getAttachmentUrl: protectedProcedure
		.input(z.object({ url: z.string() }))
		.query((): { url: string | null } => needsRustHost()),
	/** One request to GitHub's API by path; the host signs it in. */
	fetch: protectedProcedure
		.input(
			z.object({
				method: z.enum(["GET", "POST", "PUT", "PATCH", "DELETE"]),
				path: z.string().startsWith("/"),
				headers: z.record(z.string(), z.string()).optional(),
				body: z.string().optional(),
			}),
		)
		.mutation((): ViewerGithubResponse => needsRustHost()),
});
