import { useCallback } from "react";
import { electronTrpc } from "renderer/lib/electron-trpc";
import type {
	MessagesInstanceKey,
	MessagesServiceId,
} from "shared/messages/catalog";
import {
	addMessagesAccount,
	DEFAULT_MESSAGES_SETTINGS,
	type MessagesServiceSettings,
	type MessagesSettings,
	removeMessagesAccount,
	serviceKey,
} from "shared/messages/settings";

export function useMessagesSettings() {
	const utils = electronTrpc.useUtils();
	const { data } = electronTrpc.messages.getSettings.useQuery(undefined, {
		staleTime: Number.POSITIVE_INFINITY,
	});
	const { mutate } = electronTrpc.messages.setSettings.useMutation({
		onSuccess: (saved) => utils.messages.getSettings.setData(undefined, saved),
		onError: () => utils.messages.getSettings.invalidate(),
	});

	const update = useCallback(
		(change: (current: MessagesSettings) => MessagesSettings) => {
			const current =
				utils.messages.getSettings.getData() ?? DEFAULT_MESSAGES_SETTINGS;
			const next = change(current);
			utils.messages.getSettings.setData(undefined, next);
			mutate(next);
		},
		[mutate, utils],
	);

	const updateService = useCallback(
		(key: MessagesInstanceKey, changes: Partial<MessagesServiceSettings>) =>
			update((current) => ({
				...current,
				services: current.services.map((service) =>
					serviceKey(service) === key ? { ...service, ...changes } : service,
				),
			})),
		[update],
	);

	/** Returns the key of the account turned on, or null when there is no room. */
	const addAccount = useCallback(
		(id: MessagesServiceId): MessagesInstanceKey | null => {
			const current =
				utils.messages.getSettings.getData() ?? DEFAULT_MESSAGES_SETTINGS;
			const result = addMessagesAccount(current, id);
			if (!result) return null;
			update(() => result.settings);
			return result.key;
		},
		[update, utils],
	);

	const removeAccount = useCallback(
		(key: MessagesInstanceKey) =>
			update((current) => removeMessagesAccount(current, key)),
		[update],
	);

	return {
		settings: data ?? DEFAULT_MESSAGES_SETTINGS,
		isLoaded: data !== undefined,
		update,
		updateService,
		addAccount,
		removeAccount,
	};
}
