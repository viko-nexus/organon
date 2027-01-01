import { setPluginEnabled } from "@organon/agent-setup";
import { positional, string } from "@organon/cli-framework";
import { command } from "../../../lib/command";
import { withPluginHints } from "../../../lib/plugins/errors";
import { resolvePluginRef } from "../../../lib/plugins/host";

export default command({
	sandbox: false,
	skipMiddleware: true,
	description: "Disable an installed plugin without dropping it",
	args: [
		positional("plugin")
			.required()
			.desc("Plugin name, or name@marketplace to disambiguate"),
	],
	options: {
		marketplace: string().desc(
			"Which marketplace's install to change, when several offer this name",
		),
	},
	run: async ({ args, options }) => {
		const { name, marketplace } = resolvePluginRef(
			args.plugin as string,
			options.marketplace as string | undefined,
		);

		const updated = await withPluginHints(() =>
			setPluginEnabled(name, false, marketplace),
		);

		return {
			data: {
				name: updated.name,
				marketplace: updated.marketplace,
				enabled: updated.enabled,
			},
			message: `${updated.name} disabled.`,
		};
	},
});
