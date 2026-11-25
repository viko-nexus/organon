import { create } from "zustand";

export interface FilesPaneRequest {
	/** Also open a chat in the agent area when it has none (a new workspace). */
	openChat: boolean;
}

/**
 * A request, made from outside the workspace route, to show a workspace's
 * Files tab in the right sidebar once its pane layout is ready. The
 * requester navigates to the workspace; the workspace page consumes it.
 */
interface FilesPaneIntentState {
	workspaceId: string | null;
	openChat: boolean;
	request: (workspaceId: string, options?: Partial<FilesPaneRequest>) => void;
	/** Moves a pending request to the id the server gave the workspace. */
	retarget: (fromWorkspaceId: string, toWorkspaceId: string) => void;
	consume: (workspaceId: string) => FilesPaneRequest | null;
}

export const useFilesPaneIntent = create<FilesPaneIntentState>((set, get) => ({
	workspaceId: null,
	openChat: false,
	request: (workspaceId, options) =>
		set({ workspaceId, openChat: options?.openChat ?? false }),
	retarget: (fromWorkspaceId, toWorkspaceId) => {
		if (get().workspaceId === fromWorkspaceId) {
			set({ workspaceId: toWorkspaceId });
		}
	},
	consume: (workspaceId) => {
		const { workspaceId: pending, openChat } = get();
		if (pending !== workspaceId) return null;
		set({ workspaceId: null, openChat: false });
		return { openChat };
	},
}));
