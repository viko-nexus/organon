import { boolean, CLIError, positional, string } from "@organon/cli-framework";
import { command } from "../../../lib/command";
import {
	resolveWorkspaceHost,
	resolveWorkspaceTarget,
} from "../../../lib/host-workspaces";
import { workspaceLinks } from "../../../lib/open-url";

export default command({
	description: "Show details for a single workspace by id",
	args: [
		positional("id").desc("Workspace ID (defaults to $ORGANON_WORKSPACE_ID)"),
	],
	options: {
		host: string().desc("Host the workspace lives on (default: this machine)"),
		local: boolean().desc("The workspace is on this machine"),
		field: string()
			.alias("f")
			.desc(
				"Print a single field's raw value (e.g. name, branch, worktreePath)",
			),
	},
	run: async ({ ctx, args, options }) => {
		const id =
			(args.id as string | undefined) ?? process.env.ORGANON_WORKSPACE_ID;
		if (!id) {
			throw new CLIError(
				"No workspace id",
				"Pass an id or run inside a workspace where $ORGANON_WORKSPACE_ID is set",
			);
		}

		const organizationId = ctx.config.organizationId;
		if (!organizationId) {
			throw new CLIError(
				"No active organization",
				"Run: organon organization switch <id-or-slug>",
			);
		}

		const hostId = await resolveWorkspaceHost({
			host: options.host,
			local: options.local,
		});
		const detail = await hostDetail(ctx, organizationId, id, hostId);

		if (options.field) {
			if (!Object.hasOwn(detail, options.field)) {
				throw new CLIError(
					`Unknown field: ${options.field}`,
					`Available fields: ${Object.keys(detail).join(", ")}`,
				);
			}
			const value = (detail as Record<string, unknown>)[options.field];
			return {
				data: detail,
				message: value === null || value === undefined ? "" : String(value),
			};
		}

		const width = Math.max(...Object.keys(detail).map((key) => key.length));
		const message = Object.entries(detail)
			.map(([key, value]) => {
				const shown = value === null || value === undefined ? "—" : value;
				return `${key.padEnd(width)}  ${shown}`;
			})
			.join("\n");

		return { data: detail, message };
	},
});

type Ctx = Parameters<Parameters<typeof command>[0]["run"]>[0]["ctx"];

/** The row carries its host-served project name; the host id is enriched with its name for display only. */
async function hostDetail(
	ctx: Ctx,
	organizationId: string,
	id: string,
	hostId: string,
) {
	const [{ workspace }, hosts] = await Promise.all([
		resolveWorkspaceTarget(
			{
				organizationId,
				userJwt: ctx.bearer,
				api: ctx.api,
				host: hostId,
			},
			id,
		),
		ctx.api.host.list
			.query({ organizationId })
			.catch(() => [] as Array<{ id: string; name: string }>),
	]);
	return {
		id: workspace.id,
		name: workspace.name,
		branch: workspace.branch,
		type: workspace.type,
		projectId: workspace.projectId,
		projectName: workspace.projectName ?? workspace.projectId,
		hostId: workspace.hostId,
		hostName:
			hosts.find((host) => host.id === workspace.hostId)?.name ??
			workspace.hostId,
		taskId: workspace.taskId,
		worktreePath: workspace.worktreePath,
		worktreeExists: workspace.worktreeExists,
		createdAt: workspace.createdAt,
		...workspaceLinks(workspace.id),
	};
}
