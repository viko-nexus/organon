import type { ChatHost } from "@organon/chat-ui/ChatHost";
import { workspaceTrpc } from "@organon/workspace-client";

/** The workspace's checkout folder, from its host. */
export const useWorktreePath: ChatHost["useWorktreePath"] = (workspaceId) =>
	workspaceTrpc.workspace.get.useQuery({ id: workspaceId }).data?.worktreePath;
