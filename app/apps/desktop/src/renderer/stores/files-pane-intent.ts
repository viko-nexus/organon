import { create } from "zustand";

/**
 * A request, made from outside the workspace route, to show a workspace's
 * Files tab in the right sidebar once its pane layout is ready. The
 * requester navigates to the workspace; the workspace page consumes it.
 */
interface FilesPaneIntentState {
	workspaceId: string | null;
	request: (workspaceId: string) => void;
	consume: (workspaceId: string) => boolean;
}

export const useFilesPaneIntent = create<FilesPaneIntentState>((set, get) => ({
	workspaceId: null,
	request: (workspaceId) => set({ workspaceId }),
	consume: (workspaceId) => {
		if (get().workspaceId !== workspaceId) return false;
		set({ workspaceId: null });
		return true;
	},
}));
