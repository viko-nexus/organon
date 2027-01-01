import { boolean, CLIError, positional, string } from "@organon/cli-framework";
import { command } from "../../../lib/command";
import { resolveWorkspaceTarget } from "../../../lib/host-workspaces";
import { openUrl, workspaceLinks } from "../../../lib/open-url";

export default command({
	description: "Open a workspace in the Organon desktop app",
	args: [positional("id").required().desc("Workspace ID")],
	options: {
		host: string().desc("Host the workspace lives on (default: this machine)"),
		local: boolean().desc("The workspace is on this machine"),
		print: boolean().desc(
			"Print the deep link URL instead of opening the desktop app",
		),
	},
	run: async ({ ctx, args, options }) => {
		const id = args.id as string;
		const organizationId = ctx.config.organizationId;
		if (!organizationId) {
			throw new CLIError(
				"No active organization",
				"Run: organon organization switch <id-or-slug>",
			);
		}

		const { workspace } = await resolveWorkspaceTarget(
			{
				organizationId,
				userJwt: ctx.bearer,
				api: ctx.api,
				host: options.host ?? undefined,
				local: options.local ?? undefined,
			},
			id,
		);

		const { url, webUrl } = workspaceLinks(workspace.id);

		if (!options.print) {
			try {
				await openUrl(url);
			} catch (err) {
				throw new CLIError(
					"Failed to open desktop app",
					err instanceof Error ? err.message : String(err),
				);
			}
		}

		return {
			data: { id: workspace.id, name: workspace.name, url, webUrl },
			message: options.print
				? url
				: `Opening "${workspace.name}" in Organon desktop`,
		};
	},
});
