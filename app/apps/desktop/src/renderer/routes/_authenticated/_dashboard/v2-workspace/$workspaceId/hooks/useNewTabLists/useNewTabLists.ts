import { workspaceTrpc } from "@organon/workspace-client";
import { newestPullRequests } from "./utils/newestPullRequests";

const REFRESH_MS = 60_000;

export function useNewTabLists(workspaceId: string) {
	const refresh = { staleTime: REFRESH_MS, refetchInterval: REFRESH_MS };
	const history = workspaceTrpc.pullRequests.historyByWorkspaces.useQuery(
		{ workspaceIds: [workspaceId] },
		refresh,
	);

	return {
		pullRequests: newestPullRequests(
			history.data?.workspaces[0]?.pullRequests ?? [],
		).map((pr) => ({
			...pr,
			ref: {
				repoFullName: `${pr.repoOwner}/${pr.repoName}`,
				number: pr.number,
			},
		})),
	};
}

export type NewTabLists = ReturnType<typeof useNewTabLists>;
