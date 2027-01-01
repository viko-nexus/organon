import { command } from "../../../lib/command";
import {
	type OrganonConfig,
	readConfig,
	writeConfig,
} from "../../../lib/config";

export default command({
	sandbox: false,
	description: "Clear stored credentials",
	skipMiddleware: true,
	run: async () => {
		// `auth`: the OAuth login an older CLI stored.
		const {
			auth: _oauth,
			apiKey: _apiKey,
			...rest
		} = readConfig() as OrganonConfig & { auth?: unknown };
		writeConfig(rest);
		return { message: "Logged out." };
	},
});
