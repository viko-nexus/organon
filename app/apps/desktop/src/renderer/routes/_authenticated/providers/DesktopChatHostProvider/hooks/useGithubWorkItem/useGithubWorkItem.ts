import type { ChatHost } from "@organon/chat-ui/ChatHost";
import { workspaceTrpc } from "@organon/workspace-client";

const FRESH_FOR_MS = 2 * 60 * 1000;

/** A pull request or issue, asked of GitHub by the workspace's host. */
export const useGithubWorkItem: ChatHost["previews"]["useGithubWorkItem"] = (
	link,
	{ enabled },
) => {
	const query = workspaceTrpc.github.getWorkItem.useQuery(
		{
			owner: link.owner,
			repo: link.repo,
			kind: link.kind,
			number: link.number,
		},
		{ enabled, staleTime: FRESH_FOR_MS, retry: false },
	);
	return query.data
		? { status: "ready", item: query.data }
		: query.isError
			? { status: "unavailable" }
			: { status: "loading" };
};
