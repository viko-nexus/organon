import type { ChatHost } from "@organon/chat-ui/ChatHost";
import { useWorkspaceEvent } from "renderer/hooks/host-service/useWorkspaceEvent";

/** The workspace's git changes, from its host's event bus. */
export const useGitChanged: ChatHost["useGitChanged"] = (
	workspaceId,
	onChange,
	enabled,
) => useWorkspaceEvent("git:changed", workspaceId, onChange, enabled);
