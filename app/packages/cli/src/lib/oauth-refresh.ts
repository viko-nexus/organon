import {
	REFRESH_TIMINGS,
	type RefreshedConfig,
	refreshLockPath,
	refreshStoredAuth as refreshSharedConfig,
} from "@organon/shared/oauth-refresh";
import { refreshAccessToken } from "./auth";
import {
	getOrganonConfigPath,
	type OrganonConfig,
	readConfig,
	writeConfig,
} from "./config";

export {
	isAuthFresh,
	RefreshInProgressError,
	ServerUnreachableError,
	SessionExpiredError,
} from "@organon/shared/oauth-refresh";

export function refreshStoredAuth(): Promise<RefreshedConfig<OrganonConfig>> {
	return refreshSharedConfig<OrganonConfig>({
		refresh: refreshAccessToken,
		readConfig,
		writeConfig: (config) => writeConfig(config),
		lockPath: refreshLockPath(getOrganonConfigPath()),
		...REFRESH_TIMINGS,
		now: () => Date.now(),
		sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
	});
}
