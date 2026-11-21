import { useMessagesRuntimeStore } from "renderer/stores/messages-runtime";
import {
	MESSAGES_SERVICES,
	type MessagesInstanceKey,
	messagesPartition,
	parseMessagesInstanceKey,
} from "shared/messages/catalog";
import { shouldCleanCache } from "shared/messages/storage";
import type { MessagesWebviews } from "../messagesWebviews";

export interface MessagesStorageIpc {
	cacheBytes(partition: string): Promise<number>;
	cleanCache(partition: string): Promise<void>;
}

function getStatus(key: MessagesInstanceKey) {
	return useMessagesRuntimeStore.getState().instances[key]?.status;
}

export function createServiceActions(
	webviews: MessagesWebviews,
	storage: MessagesStorageIpc,
) {
	const partitionOf = (key: MessagesInstanceKey) => {
		const parsed = parseMessagesInstanceKey(key);
		return parsed
			? {
					partition: messagesPartition(parsed.service, parsed.account),
					url: MESSAGES_SERVICES[parsed.service].url,
				}
			: null;
	};

	const sleep = (key: MessagesInstanceKey) => {
		webviews.unload(key);
		useMessagesRuntimeStore.getState().patch(key, {
			sleptAt: Date.now(),
			status: "sleeping",
			webContentsId: null,
		});
	};

	/** Loads the account; first cleans its cache when it is over the limit. */
	const wake = (
		key: MessagesInstanceKey,
		autoCleanCacheMb: number | null = null,
	) => {
		const target = partitionOf(key);
		if (!target) return;
		const { patch, shownKey } = useMessagesRuntimeStore.getState();
		patch(key, {
			activeSince: Date.now(),
			sleptAt: null,
			backgroundWake: shownKey !== key,
		});
		const cleanFirst = async () => {
			if (autoCleanCacheMb === null || webviews.isLoaded(key)) return;
			const cacheBytes = await storage.cacheBytes(target.partition);
			if (shouldCleanCache(cacheBytes, autoCleanCacheMb)) {
				await storage.cleanCache(target.partition);
			}
		};
		void cleanFirst()
			.catch(() => {})
			.then(() => webviews.load(key, target.partition, target.url))
			.catch(() => patch(key, { status: "failed" }));
	};

	return {
		wake,
		sleep,
		reload(key: MessagesInstanceKey) {
			if (webviews.isLoaded(key) && getStatus(key) !== "failed") {
				webviews.reload(key);
				return;
			}
			webviews.unload(key);
			wake(key);
		},
		/** Cleans the cache with the page closed, then opens it again if it was open. */
		async cleanCache(key: MessagesInstanceKey) {
			const target = partitionOf(key);
			if (!target) return;
			const wasLoaded = webviews.isLoaded(key);
			if (wasLoaded) sleep(key);
			await storage.cleanCache(target.partition);
			if (wasLoaded) wake(key);
		},
	};
}
