import type { AppRouter } from "@organon/host-service";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { inferRouterInputs, inferRouterOutputs } from "@trpc/server";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";

type Skills = inferRouterOutputs<AppRouter>["agentProfiles"]["listSkills"];
type Inputs = inferRouterInputs<AppRouter>["agentProfiles"];
export type AgentSkill = Skills["skills"][number];

/** The skills an agent has of its own, kept in the Rust host. Each change answers the new list. */
export function useAgentSkills(hostUrl: string | null, id: string) {
	const queryClient = useQueryClient();
	const queryKey = ["agent-skills", hostUrl, id];
	const client = () => {
		if (!hostUrl) throw new Error("No host connection.");
		return getHostServiceClientByUrl(hostUrl).agentProfiles;
	};
	const list = useQuery({
		queryKey,
		enabled: !!hostUrl,
		queryFn: () => client().listSkills.query({ id }),
	});
	const changed = {
		onSuccess: (skills: Skills) => queryClient.setQueryData(queryKey, skills),
		// The agent or the owner may have changed the folder meanwhile.
		onError: () => queryClient.invalidateQueries({ queryKey }),
	};
	const install = useMutation({
		mutationFn: (input: Omit<Inputs["installSkill"], "id">) =>
			client().installSkill.mutate({ id, ...input }),
		...changed,
	});
	const setEnabled = useMutation({
		mutationFn: (input: Omit<Inputs["setSkillEnabled"], "id">) =>
			client().setSkillEnabled.mutate({ id, ...input }),
		...changed,
	});
	const remove = useMutation({
		mutationFn: (input: Omit<Inputs["removeSkill"], "id">) =>
			client().removeSkill.mutate({ id, ...input }),
		...changed,
	});
	return { list, install, setEnabled, remove };
}
