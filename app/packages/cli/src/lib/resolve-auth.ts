import { CLIError } from "@organon/cli-framework";
import { type ApiClient, createApiClient } from "./api-client";
import {
	type OrganonConfig,
	readConfig,
	resolveOrganizationId,
} from "./config";
import { readHostApiToken } from "./host-api-token";

export const NOT_LOGGED_IN = "Not logged in";

export type AuthSource =
	| "override"
	| "host"
	| "config"
	| "sandbox"
	| "signed_out";

export type ResolvedAuth = {
	config: OrganonConfig;
	api: ApiClient;
	bearer: string;
	authSource: AuthSource;
};

export async function resolveAuth(
	apiKeyOption: string | undefined,
	{
		useHostToken = true,
		allowSignedOut = false,
	}: { useHostToken?: boolean; allowSignedOut?: boolean } = {},
): Promise<ResolvedAuth> {
	const config = readConfig();

	// An explicit --api-key wins; otherwise ORGANON_API_KEY env acts as an
	// override for this invocation (headless/CI). Both beat the stored key.
	const overrideKey =
		apiKeyOption?.trim() || process.env.ORGANON_API_KEY?.trim();
	let bearer: string | undefined;
	let authSource: AuthSource;
	const hostToken =
		!overrideKey && useHostToken ? await readHostApiToken() : null;

	if (overrideKey) {
		bearer = overrideKey;
		authSource = "override";
	} else if (hostToken) {
		bearer = hostToken;
		authSource = "host";
	} else if (config.apiKey?.trim()) {
		bearer = config.apiKey.trim();
		authSource = "config";
	} else if (process.env.ORGANON_SANDBOX_WORKSPACE_ID) {
		// A cloud workspace holds no credential: the firewall adds one to
		// requests for the API, and it names the workspace rather than a
		// person. Nothing to send from here, and nothing to refresh.
		bearer = "";
		authSource = "sandbox";
	} else if (allowSignedOut) {
		bearer = "";
		authSource = "signed_out";
	} else {
		throw new CLIError(
			NOT_LOGGED_IN,
			"Run it in an Organon terminal, or set ORGANON_API_KEY",
		);
	}

	const organizationId = resolveOrganizationId(config);
	const resolvedConfig: OrganonConfig = { ...config, organizationId };

	const api = createApiClient({ bearer, organizationId });
	return { config: resolvedConfig, api, bearer, authSource };
}
