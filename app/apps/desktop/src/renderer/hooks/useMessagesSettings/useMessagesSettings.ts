import { useCallback } from "react";
import { electronTrpc } from "renderer/lib/electron-trpc";
import type { MessagesInstanceKey } from "shared/messages/catalog";
import {
	DEFAULT_MESSAGES_SETTINGS,
	type MessagesServiceSettings,
	type MessagesSettings,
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

	return {
		settings: data ?? DEFAULT_MESSAGES_SETTINGS,
		isLoaded: data !== undefined,
		update,
		updateService,
	};
}
