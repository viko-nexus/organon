import type { SessionConfigOption } from "@organon/chat/protocol";
import { useQuery } from "@tanstack/react-query";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { useLiveModelOptionsEnabled } from "renderer/stores/live-model-options";

/**
 * The options `agentConfigId` last reported in a live chat on this host, read without starting
 * an agent (phase 23 step 1). `null` while the setting is off, before any live start, while
 * loading, or when the host cannot answer: the picker then keeps to the catalog. `account`
 * names a login by its profile folder (`""` for the system login); without it, only chats on no
 * pinned login count.
 */
export function useLiveModelOptions(
	hostUrl: string | null,
	agentConfigId: string | null,
	account?: string,
): SessionConfigOption[] | null {
	const enabled = useLiveModelOptionsEnabled();
	const query = useQuery({
		queryKey: ["provider-live-options", hostUrl, agentConfigId, account],
		enabled: enabled && !!hostUrl && !!agentConfigId,
		queryFn: () => {
			if (!hostUrl || !agentConfigId) return null;
			return getHostServiceClientByUrl(hostUrl).providers.liveOptions.query({
				agentConfigId,
				...(account !== undefined ? { account } : {}),
			});
		},
		staleTime: 30_000,
		// A refusal means the host cannot read them: retrying will not change that.
		retry: false,
	});
	if (!enabled || query.isError) return null;
	return query.data?.configOptions ?? null;
}
