import type { AppRouter } from "@organon/host-service";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { inferRouterInputs, inferRouterOutputs } from "@trpc/server";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";

type Outputs = inferRouterOutputs<AppRouter>["skillLibrary"];
type Inputs = inferRouterInputs<AppRouter>["skillLibrary"];
export type LibrarySkill = Outputs["list"]["skills"][number];
export type SkillRevision = Outputs["get"];

const library = (hostUrl: string | null) => {
	if (!hostUrl) throw new Error("No host connection.");
	return getHostServiceClientByUrl(hostUrl).skillLibrary;
};

/** The skills kept on this Mac for any agent. An agent in a chat can add to them meanwhile. */
export function useSkillLibrary(hostUrl: string | null) {
	const queryClient = useQueryClient();
	const changed = {
		onSettled: () =>
			Promise.all([
				queryClient.invalidateQueries({ queryKey: ["skill-library", hostUrl] }),
				// Which revision an agent has is told by comparing it with the library.
				queryClient.invalidateQueries({ queryKey: ["agent-skills", hostUrl] }),
			]),
	};
	const list = useQuery({
		queryKey: ["skill-library", hostUrl],
		enabled: !!hostUrl,
		refetchOnMount: "always",
		queryFn: () => library(hostUrl).list.query(),
	});
	const write = useMutation({
		mutationFn: (input: Inputs["write"]) =>
			library(hostUrl).write.mutate(input),
		...changed,
	});
	const remove = useMutation({
		mutationFn: (input: Inputs["remove"]) =>
			library(hostUrl).remove.mutate(input),
		...changed,
	});
	const latest = (slug: string) => library(hostUrl).get.query({ slug });
	return { list, write, remove, latest };
}

/** One revision of a skill, the latest without a number. */
export function useSkillRevision(
	hostUrl: string | null,
	slug: string,
	revision?: number,
) {
	return useQuery({
		queryKey: ["skill-library", hostUrl, slug, revision ?? "latest"],
		enabled: !!hostUrl,
		refetchOnMount: "always",
		placeholderData: (shown: SkillRevision | undefined) => shown,
		retry: false,
		queryFn: () => library(hostUrl).get.query({ slug, revision }),
	});
}
