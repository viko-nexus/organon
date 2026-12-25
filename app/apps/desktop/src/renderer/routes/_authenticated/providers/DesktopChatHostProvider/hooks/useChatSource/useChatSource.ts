import type { ChatHost } from "@organon/chat-ui/ChatHost";
import { useMemo } from "react";
import { useWorkspaceHostTarget } from "renderer/hooks/host-service/useWorkspaceHostUrl";
import { chatTransportFor } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/ChatSession/hooks/useSessionClient";

/** The chat API of the host that has `workspaceId`, which need not be the current one. */
export const useChatSource: ChatHost["previews"]["useChatSource"] = (
	workspaceId,
) => {
	const host = useWorkspaceHostTarget(workspaceId);
	const hostUrl = host.status === "ready" ? host.url : null;
	const transport = useMemo(
		() => (hostUrl ? chatTransportFor(hostUrl) : null),
		[hostUrl],
	);
	return { status: host.status, hostUrl, transport };
};
