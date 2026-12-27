import { useMemo } from "react";
import { useHostUsageQuota } from "renderer/hooks/host-service/useHostUsageQuota";
import { useV2AgentConfigs } from "renderer/hooks/useV2AgentConfigs";
import { useV2UserPreferences } from "renderer/hooks/useV2UserPreferences";
import { electronTrpc } from "renderer/lib/electron-trpc";
import {
	isNineRouterConfig,
	providerEntries,
} from "renderer/routes/_authenticated/utils/providerEntries";
import { nineRouterAgentServerUrl } from "shared/nine-router";

/** As often as the quota rings poll; the main process keeps a reading as long. */
const NINE_ROUTER_STALE_MS = 5 * 60_000;

/**
 * The provider list of Settings › Providers on this host, with each entry's quota. An agent's own
 * backup order, when given, replaces the list's order and is always on; the default agent's
 * (`base`) replaces the saved list.
 */
export function useProviderEntries(
	hostUrl: string | null,
	agentOrder: readonly string[] | null = null,
	base?: { enabled: boolean; order: readonly string[] },
) {
	const saved = useV2UserPreferences().preferences.chatProviderFallback;
	const fallback = base ?? saved;
	const { data: accounts, isFetched: accountsFetched } =
		useHostUsageQuota(hostUrl);
	const { data: configs, isFetched: configsFetched } =
		useV2AgentConfigs(hostUrl);
	const nineRouterOn = (configs ?? []).some(isNineRouterConfig);
	// Same input as the quota rings, so both read one cached result.
	const { data: nineRouter, isFetched: nineRouterFetched } =
		electronTrpc.nineRouter.usage.useQuery(
			{ agentUrl: nineRouterAgentServerUrl(configs ?? []) },
			{
				enabled: nineRouterOn,
				staleTime: NINE_ROUTER_STALE_MS,
			},
		);
	const entries = useMemo(
		() =>
			providerEntries({
				order: agentOrder ?? fallback.order,
				accounts: accounts ?? [],
				nineRouter: nineRouter?.state === "ok" ? nineRouter.accounts : [],
				configs: configs ?? [],
				expand: !agentOrder,
			}),
		[agentOrder, fallback.order, accounts, nineRouter, configs],
	);
	return {
		enabled: agentOrder ? true : fallback.enabled,
		entries,
		/** Every input has answered once, so a saved login or upstream key can be found. */
		isReady:
			accountsFetched && configsFetched && (!nineRouterOn || nineRouterFetched),
	};
}
