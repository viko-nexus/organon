import { boolean, CLIError, string, table } from "@organon/cli-framework";
import { normalizeWorkspaceTag } from "@organon/shared/workspace-tags";
import { command } from "../../../lib/command";
import {
	listWorkspacesOnHost,
	resolveWorkspaceHost,
} from "../../../lib/host-workspaces";
import { workspaceLinks } from "../../../lib/open-url";

export default command({
	description: "List workspaces on this machine, or on the host --host names",
	options: {
		host: string().desc("List workspaces on this host (machineId)"),
		local: boolean().desc("List workspaces on this machine"),
		project: string().desc("Filter by project name (case-insensitive) or id"),
		search: string()
			.alias("s")
			.desc("Search by workspace name or branch substring"),
		tag: string().desc("Filter to workspaces carrying this tag"),
	},
	display: (data) =>
		table(
			data as Record<string, unknown>[],
			["name", "branch", "projectName", "tags", "id"],
			["NAME", "BRANCH", "PROJECT", "TAGS", "ID"],
			[30, 30, 24, 20, 36],
		),
	run: async ({ ctx, options }) => {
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
		const { workspaces } = await listWorkspacesOnHost({
			organizationId,
			userJwt: ctx.bearer,
			api: ctx.api,
			hostId,
		});

		const projectInput = options.project?.toLowerCase();
		const search = options.search?.toLowerCase();
		// Normalize both sides — `--tag Perf` must match a workspace tagged
		// "perf". Rows served by an older host carry no tags field.
		const tagFilter = normalizeWorkspaceTag(options.tag);
		if (options.tag !== undefined && tagFilter == null) {
			throw new CLIError(
				"Invalid --tag value",
				"Tags are 1-64 characters after trimming",
			);
		}
		return workspaces
			.filter(
				(workspace) =>
					!projectInput ||
					workspace.projectId?.toLowerCase() === projectInput ||
					workspace.projectName?.toLowerCase() === projectInput,
			)
			.filter(
				(workspace) =>
					!search ||
					workspace.name.toLowerCase().includes(search) ||
					(workspace.branch ?? "").toLowerCase().includes(search),
			)
			.filter(
				(workspace) =>
					tagFilter == null || (workspace.tags ?? []).includes(tagFilter),
			)
			.map((workspace) => ({
				...workspace,
				// Orphaned projectIds fall back to the raw id; project-less
				// session workspaces render as "session".
				projectName: workspace.projectName ?? workspace.projectId ?? "session",
				tags: (workspace.tags ?? []).join(", "),
				...workspaceLinks(workspace.id),
			}));
	},
});
