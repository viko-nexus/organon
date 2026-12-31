import type { ChatHost } from "@organon/chat-ui/ChatHost";
import { useNavigate } from "@tanstack/react-router";
import { useCallback } from "react";

/** Opens Settings › Account; an agent signs in again from a terminal. */
export const useOpenAgentSignIn: ChatHost["useOpenAgentSignIn"] = () => {
	const navigate = useNavigate();
	return useCallback(
		() => void navigate({ to: "/settings/account" }),
		[navigate],
	);
};
