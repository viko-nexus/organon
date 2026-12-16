import type { AppRouter } from "@organon/host-service";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { inferRouterOutputs } from "@trpc/server";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";

export type AgentProfile =
	inferRouterOutputs<AppRouter>["agentProfiles"]["get"];

const KEY = ["agent-profiles"] as const;

type ProfileFields = Partial<
	Pick<
		AgentProfile,
		| "name"
		| "title"
		| "description"
		| "instructions"
		| "rules"
		| "provider"
		| "model"
		| "reasoningEffort"
		| "providerAccountId"
		| "backupModels"
	>
>;

/** The agent store (D-91, D-94): list, create, update and delete, kept in the Rust host. */
export function useAgentProfiles(hostUrl: string | null) {
	const queryClient = useQueryClient();
	const client = () => {
		if (!hostUrl) throw new Error("No host connection.");
		return getHostServiceClientByUrl(hostUrl).agentProfiles;
	};
	const refresh = () => queryClient.invalidateQueries({ queryKey: KEY });
	const list = useQuery({
		queryKey: [...KEY, hostUrl],
		enabled: !!hostUrl,
		queryFn: () => client().list.query(),
	});
	const create = useMutation({
		mutationFn: (name: string) => client().create.mutate({ name }),
		onSuccess: refresh,
	});
	const update = useMutation({
		mutationFn: (input: { id: string } & ProfileFields) =>
			client().update.mutate(input),
		// A failed save may mean the agent changed or went: read it again either way.
		onSettled: refresh,
	});
	const remove = useMutation({
		mutationFn: (id: string) => client().delete.mutate({ id }),
		onSuccess: refresh,
	});
	const { mutate: seedDefault } = useMutation({
		mutationFn: (backupModels: AgentProfile["backupModels"]) =>
			client().seedDefault.mutate({ backupModels }),
		onSuccess: refresh,
		onError: (error) =>
			console.warn("[agent-profiles] could not seed the default agent", error),
	});
	return { list, create, update, remove, seedDefault };
}
