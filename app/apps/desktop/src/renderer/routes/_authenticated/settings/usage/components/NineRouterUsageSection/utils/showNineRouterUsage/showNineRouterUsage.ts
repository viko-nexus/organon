import { NINE_ROUTER_URL } from "shared/nine-router";

/** Usage shows 9Router once it is installed, added as a provider, or set to a server. */
export function showNineRouterUsage(
	status: { installed: boolean; providerAdded: boolean } | undefined,
	server: { url: string; hasPassword: boolean } | undefined,
): boolean {
	if (status?.installed || status?.providerAdded) return true;
	return Boolean(
		server && (server.hasPassword || server.url !== NINE_ROUTER_URL),
	);
}
