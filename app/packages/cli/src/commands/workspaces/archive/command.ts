import { boolean, CLIError, positional, string } from "@organon/cli-framework";
import { command } from "../../../lib/command";
import { resolveHostTarget } from "../../../lib/host-target";
import { resolveWorkspaceHost } from "../../../lib/host-workspaces";
import { archiveOnHost, reportHostOutcomes } from "./archiveOnHost";

export default command({
	description:
		"Archive workspaces by ID, on this machine or the host --host names. A worktree's folder is removed with any uncommitted changes; its branch stays, so a restore brings back only committed work",
	aliases: ["delete"],
	args: [positional("ids").required().variadic().desc("Workspace IDs")],
	options: {
		host: string().desc("Host the workspaces live on"),
		local: boolean().desc("The workspaces are on this machine"),
	},
	run: async ({ ctx, args, options }) => {
		const ids = args.ids as string[];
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
		const target = await resolveHostTarget({
			requestedHostId: hostId,
			organizationId,
			userJwt: ctx.bearer,
			api: ctx.api,
		});

		return reportHostOutcomes(
			await archiveOnHost(target.client, ids),
			target.hostId,
		);
	},
});
