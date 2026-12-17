import type { AppRouter } from "@organon/host-service";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { inferRouterOutputs } from "@trpc/server";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";

export type AccountPool =
	inferRouterOutputs<AppRouter>["accountPools"]["get"]["pools"][number];

/** The pools of the providers whose chats share accounts on this host. */
export function useAccountPool(hostUrl: string | null) {
	const queryClient = useQueryClient();
	const queryKey = ["host-account-pools", hostUrl] as const;
	const pools = useQuery({
		queryKey,
		enabled: !!hostUrl,
		retry: false,
		refetchInterval: 60_000,
		queryFn: () => {
			if (!hostUrl) throw new Error("No host connection.");
			return getHostServiceClientByUrl(hostUrl).accountPools.get.query();
		},
	});
	const save = useMutation({
		mutationFn: ({ inUse: _, ...pool }: AccountPool) => {
			if (!hostUrl) throw new Error("No host connection.");
			return getHostServiceClientByUrl(hostUrl).accountPools.set.mutate(pool);
		},
		onSuccess: (data) => queryClient.setQueryData(queryKey, data),
	});
	return {
		poolOf: (agent: string) =>
			pools.data?.pools.find((pool) => pool.provider === agent) ?? null,
		save,
	};
}
