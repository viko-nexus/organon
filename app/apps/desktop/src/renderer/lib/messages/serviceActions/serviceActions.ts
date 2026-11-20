import { useMessagesRuntimeStore } from "renderer/stores/messages-runtime";
import {
	MESSAGES_SERVICES,
	type MessagesInstanceKey,
	messagesPartition,
	parseMessagesInstanceKey,
} from "shared/messages/catalog";
import type { MessagesWebviews } from "../messagesWebviews";

export function createServiceActions(webviews: MessagesWebviews) {
	const wake = (key: MessagesInstanceKey) => {
		const parsed = parseMessagesInstanceKey(key);
		if (!parsed) return;
		const { patch } = useMessagesRuntimeStore.getState();
		patch(key, { activeSince: Date.now(), sleptAt: null });
		void webviews
			.load(
				key,
				messagesPartition(parsed.service, parsed.account),
				MESSAGES_SERVICES[parsed.service].url,
			)
			.catch(() => patch(key, { status: "failed" }));
	};

	return {
		wake,
		sleep(key: MessagesInstanceKey) {
			webviews.unload(key);
			useMessagesRuntimeStore.getState().patch(key, {
				sleptAt: Date.now(),
				status: "sleeping",
				webContentsId: null,
			});
		},
		reload(key: MessagesInstanceKey) {
			if (webviews.isLoaded(key) && getStatus(key) !== "failed") {
				webviews.reload(key);
				return;
			}
			webviews.unload(key);
			wake(key);
		},
	};
}

function getStatus(key: MessagesInstanceKey) {
	return useMessagesRuntimeStore.getState().instances[key]?.status;
}
