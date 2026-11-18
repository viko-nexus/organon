import { CLIError, string } from "@organon/cli-framework";
import type { CliContext } from "../../lib/command";

export type TaskTracker = "organon" | "linear";

export const trackerOption = string()
	.enum("organon", "linear")
	.desc(
		"Work on Organon tasks or Linear issues (default: the organization's setting)",
	);

export function requireOrganizationId(ctx: CliContext): string {
	const organizationId = ctx.config.organizationId;
	if (!organizationId) {
		throw new CLIError("No active organization", "Run: organon auth login");
	}
	return organizationId;
}

export async function resolveTracker(
	ctx: CliContext,
	requested: string | undefined,
): Promise<TaskTracker> {
	if (requested === "organon" || requested === "linear") return requested;
	const organization = await ctx.api.organization.getActive.query();
	return organization?.taskTracker ?? "organon";
}

export type ResolvedTask =
	| {
			tracker: "organon";
			task: NonNullable<
				Awaited<ReturnType<CliContext["api"]["task"]["byIdOrSlug"]["query"]>>
			>;
	  }
	| { tracker: "linear"; issueId: string };

export async function resolveTask(
	ctx: CliContext,
	idOrSlug: string,
	requested: string | undefined,
): Promise<ResolvedTask> {
	if ((await resolveTracker(ctx, requested)) === "linear") {
		return { tracker: "linear", issueId: idOrSlug };
	}
	const task = await ctx.api.task.byIdOrSlug.query(idOrSlug);
	if (!task) throw new CLIError(`Task not found: ${idOrSlug}`);
	return { tracker: "organon", task };
}
