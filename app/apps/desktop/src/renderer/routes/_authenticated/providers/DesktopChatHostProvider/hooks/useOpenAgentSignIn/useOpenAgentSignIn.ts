import type { ChatHost } from "@organon/chat-ui/ChatHost";
import { useNavigate } from "@tanstack/react-router";
import { useCallback } from "react";

/** Opens Settings › Agent accounts. */
export const useOpenAgentSignIn: ChatHost["useOpenAgentSignIn"] = () => {
	const navigate = useNavigate();
	return useCallback(
		() => void navigate({ to: "/settings/agent-accounts" }),
		[navigate],
	);
};
