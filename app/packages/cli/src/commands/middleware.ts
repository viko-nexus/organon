import { middleware } from "@organon/cli-framework";
import { resolveAuth } from "../lib/resolve-auth";

/** A host this spawns outlives the hour a borrowed host token lasts. */
const COMMANDS_NEEDING_OWN_LOGIN = new Set(["start"]);
const COMMANDS_RUNNING_SIGNED_OUT = new Set(["pages pull"]);

export default middleware(async (opts) => {
	const options = opts.options as { apiKey?: string };
	const { config, api, bearer, authSource } = await resolveAuth(
		options.apiKey,
		{
			useHostToken: !COMMANDS_NEEDING_OWN_LOGIN.has(opts.commandPath[0] ?? ""),
			allowSignedOut: COMMANDS_RUNNING_SIGNED_OUT.has(
				opts.commandPath.join(" "),
			),
		},
	);

	return opts.next({
		ctx: { api, config, bearer, authSource },
	});
});
