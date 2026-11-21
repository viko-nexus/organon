import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { V2_AGENT_CONFIGS_QUERY_KEY } from "renderer/hooks/useV2AgentConfigs";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { ensureNineRouterProvider } from "./utils/ensureNineRouterProvider";

/** Adds the 9Router provider once, when 9Router is installed on this Mac. */
export function NineRouterController() {
	const { activeHostUrl } = useLocalHostService();
	const queryClient = useQueryClient();
	const { data: status } = electronTrpc.nineRouter.status.useQuery(undefined, {
		staleTime: Number.POSITIVE_INFINITY,
	});
	const markAdded = electronTrpc.nineRouter.markProviderAdded.useMutation();
	const busy = useRef(false);

	useEffect(() => {
		if (!activeHostUrl || !status?.installed || status.settings.providerAdded)
			return;
		if (busy.current) return;
		busy.current = true;
		const client = getHostServiceClientByUrl(activeHostUrl);
		void ensureNineRouterProvider({
			listConfigs: () => client.settings.agentConfigs.list.query(),
			addConfig: (config) => client.settings.agentConfigs.add.mutate(config),
			markAdded: () => markAdded.mutateAsync(),
		})
			.then(() =>
				queryClient.invalidateQueries({ queryKey: V2_AGENT_CONFIGS_QUERY_KEY }),
			)
			.catch((error: unknown) =>
				console.warn("[9router] could not add its provider", error),
			)
			.finally(() => {
				busy.current = false;
			});
	}, [activeHostUrl, status, markAdded, queryClient]);

	return null;
}
