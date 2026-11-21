import type { MessagesInstanceKey } from "shared/messages/catalog";
import type { MessagesBadge } from "shared/messages/unread";
import { create } from "zustand";

export type MessagesInstanceStatus =
	| "sleeping"
	| "loading"
	| "ready"
	| "failed";

export interface MessagesInstanceRuntime {
	status: MessagesInstanceStatus;
	badge: MessagesBadge;
	signedIn: boolean | null;
	/** Last time it was shown or woke up. */
	activeSince: number | null;
	/** When it went to sleep in this run. */
	sleptAt: number | null;
	/** It woke on its own to check for messages and was not shown since. */
	backgroundWake: boolean;
	webContentsId: number | null;
	/** The account's own photo as a small data URL. */
	avatar: string | null;
}

export const EMPTY_MESSAGES_RUNTIME: MessagesInstanceRuntime = Object.freeze({
	status: "sleeping",
	badge: Object.freeze({ direct: 0, indirect: 0 }),
	signedIn: null,
	activeSince: null,
	sleptAt: null,
	backgroundWake: false,
	webContentsId: null,
	avatar: null,
}) as MessagesInstanceRuntime;

export interface MessagesRuntimeState {
	/** This window runs the Messages webviews. */
	isOwner: boolean;
	/** The service on screen now, if any. */
	shownKey: MessagesInstanceKey | null;
	instances: Record<MessagesInstanceKey, MessagesInstanceRuntime>;
	setOwner: (isOwner: boolean) => void;
	setShownKey: (key: MessagesInstanceKey | null) => void;
	patch: (
		key: MessagesInstanceKey,
		changes: Partial<MessagesInstanceRuntime>,
	) => void;
	forget: (key: MessagesInstanceKey) => void;
}

export const useMessagesRuntimeStore = create<MessagesRuntimeState>((set) => ({
	isOwner: false,
	shownKey: null,
	instances: {},
	setOwner: (isOwner) => set({ isOwner }),
	setShownKey: (shownKey) => set({ shownKey }),
	patch: (key, changes) =>
		set((state) => ({
			instances: {
				...state.instances,
				[key]: {
					...(state.instances[key] ?? EMPTY_MESSAGES_RUNTIME),
					...changes,
				},
			},
		})),
	forget: (key) =>
		set((state) => {
			const { [key]: _removed, ...instances } = state.instances;
			return { instances };
		}),
}));

export function getMessagesRuntime(
	key: MessagesInstanceKey,
): MessagesInstanceRuntime {
	return (
		useMessagesRuntimeStore.getState().instances[key] ?? EMPTY_MESSAGES_RUNTIME
	);
}
