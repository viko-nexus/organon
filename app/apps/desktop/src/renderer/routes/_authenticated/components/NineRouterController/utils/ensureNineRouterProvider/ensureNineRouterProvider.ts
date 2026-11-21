import {
	isNineRouterProvider,
	nineRouterProviderConfig,
} from "shared/nine-router";

/** Adds the 9Router provider unless one exists, then remembers it was done. */
export async function ensureNineRouterProvider(deps: {
	listConfigs: () => Promise<Array<{ env: Record<string, string> }>>;
	addConfig: (
		config: ReturnType<typeof nineRouterProviderConfig>,
	) => Promise<unknown>;
	markAdded: () => Promise<void>;
}): Promise<"added" | "present"> {
	const configs = await deps.listConfigs();
	const present = configs.some(isNineRouterProvider);
	if (!present) await deps.addConfig(nineRouterProviderConfig());
	await deps.markAdded();
	return present ? "present" : "added";
}
