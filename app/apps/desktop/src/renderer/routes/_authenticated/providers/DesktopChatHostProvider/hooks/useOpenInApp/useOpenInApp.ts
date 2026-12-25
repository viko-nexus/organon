import type { ChatHost } from "@organon/chat-ui/ChatHost";
import { useNavigate } from "@tanstack/react-router";
import { useCallback } from "react";
import { navigateToV2Workspace } from "renderer/routes/_authenticated/_dashboard/utils/workspace-navigation";

/** Opens a link to a page of the app itself in this window. */
export const useOpenInApp: ChatHost["useOpenInApp"] = () => {
	const navigate = useNavigate();
	return useCallback(
		(link) => {
			switch (link.kind) {
				case "automation":
					void navigate({
						to: "/automations/$automationId",
						params: { automationId: link.automationId },
					});
					return;
				case "plugin":
					void navigate({
						to: "/plugins/$pluginName",
						params: { pluginName: link.pluginName },
					});
					return;
				case "workspace":
					void navigate({
						to: "/v2-workspace/$workspaceId",
						params: { workspaceId: link.workspaceId },
					});
					return;
				case "chat":
					void navigateToV2Workspace(link.workspaceId, navigate, {
						search: {
							sessionId: link.sessionId,
							focusRequestId: crypto.randomUUID(),
						},
					});
			}
		},
		[navigate],
	);
};
