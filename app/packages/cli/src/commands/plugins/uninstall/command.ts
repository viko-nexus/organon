import { removePlugin } from "@organon/agent-setup";
import { positional, string } from "@organon/cli-framework";
import { command } from "../../../lib/command";
import { withPluginHints } from "../../../lib/plugins/errors";
import { resolvePluginRef } from "../../../lib/plugins/host";

export default command({
	sandbox: false,
	skipMiddleware: true,
	description: "Uninstall a plugin and drop its skills",
	aliases: ["remove"],
	args: [
		positional("plugin")
			.required()
			.desc("Plugin name, or name@marketplace to disambiguate"),
	],
	options: {
		marketplace: string().desc(
			"Which marketplace's install to remove, when several offer this name",
		),
	},
	run: async ({ args, options }) => {
		const { name, marketplace } = resolvePluginRef(
			args.plugin as string,
			options.marketplace as string | undefined,
		);

		const removed = await withPluginHints(() =>
			removePlugin(name, marketplace),
		);

		return {
			data: {
				name: removed.name,
				marketplace: removed.marketplace,
			},
			message: `Removed ${removed.name}@${removed.version} (${removed.marketplace}).`,
		};
	},
});
