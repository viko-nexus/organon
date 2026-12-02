import { formatList } from "@organon/i18n/format";
import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { type ExternalWorktreeSource, SOURCE_NAMES } from "../../constants";

export function useExternalWorktrees({ enabled }: { enabled: boolean }) {
	const { activeHostUrl, machineId } = useLocalHostService();
	const { data } = useQuery({
		queryKey: ["external-worktrees", activeHostUrl],
		enabled: enabled && !!activeHostUrl,
		retry: false,
		staleTime: Number.POSITIVE_INFINITY,
		queryFn: () =>
			getHostServiceClientByUrl(
				activeHostUrl as string,
			).project.detectExternalWorktrees.query(),
	});

	const offer = useMemo(() => {
		const repos = data?.repos ?? [];
		const sources = [
			...new Set<ExternalWorktreeSource>(
				repos.flatMap((repo) => repo.worktrees.map((w) => w.source)),
			),
		];
		const worktreeCount = repos.reduce(
			(count, repo) => count + repo.worktrees.length,
			0,
		);
		return {
			repos,
			sources,
			worktreeCount,
			toolNames: formatList(sources.map((source) => SOURCE_NAMES[source])),
		};
	}, [data]);

	const visible = enabled && offer.repos.length > 0 && !!machineId;

	return { offer, visible, machineId };
}

export type ExternalWorktreeOffer = ReturnType<
	typeof useExternalWorktrees
>["offer"];
