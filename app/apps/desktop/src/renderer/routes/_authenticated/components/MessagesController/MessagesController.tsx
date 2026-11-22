import { useLingui } from "@lingui/react/macro";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useRef } from "react";
import { useMessagesSettings } from "renderer/hooks/useMessagesSettings";
import { electronTrpc } from "renderer/lib/electron-trpc";
import {
	messagesServiceActions,
	messagesWebviews,
	notificationContent,
	planRuntimeActions,
} from "renderer/lib/messages";
import { electronTrpcClient } from "renderer/lib/trpc-client";
import { useMessagesRuntimeStore } from "renderer/stores/messages-runtime";
import { serviceDisplayName, serviceKey } from "shared/messages/settings";
import { messagesBadgeState } from "shared/messages/unread";

const TICK_MS = 10_000;
const POLL_MS = 2_000;

/**
 * Runs the Messages webviews in the one window that owns them: loads and
 * sleeps services, polls their badges, shows their notifications, and reports
 * the unread total for the sidebar and the dock.
 */
export function MessagesController() {
	const { t } = useLingui();
	const navigate = useNavigate();
	const utils = electronTrpc.useUtils();
	const { settings, isLoaded } = useMessagesSettings();
	const isOwner = useMessagesRuntimeStore((state) => state.isOwner);
	const shownKey = useMessagesRuntimeStore((state) => state.shownKey);
	const instances = useMessagesRuntimeStore((state) => state.instances);
	const settingsRef = useRef(settings);
	settingsRef.current = settings;
	const returnedAtRef = useRef<number | null>(null);
	const tickRef = useRef<(() => void) | null>(null);
	const hiddenBodyRef = useRef("");
	hiddenBodyRef.current = t({ message: "New message" });

	useEffect(() => {
		let cancelled = false;
		const claim = () =>
			electronTrpcClient.messages.claimRuntime
				.mutate()
				.then(({ owner }) => {
					if (!cancelled) useMessagesRuntimeStore.getState().setOwner(owner);
				})
				.catch(() => {});
		void claim();
		const interval = setInterval(claim, TICK_MS);
		return () => {
			cancelled = true;
			clearInterval(interval);
		};
	}, []);

	electronTrpc.messages.events.useSubscription(undefined, {
		onData: (event) => {
			if (event.type === "settings") {
				void utils.messages.getSettings.invalidate();
			} else if (event.type === "unread") {
				utils.messages.unread.setData(undefined, event.total);
			} else if (event.type === "returned") {
				returnedAtRef.current = Date.now();
				tickRef.current?.();
			} else if (event.type === "pressure") {
				const runtime = useMessagesRuntimeStore.getState();
				if (!runtime.isOwner) return;
				for (const key of messagesWebviews.loadedKeys()) {
					const service = settingsRef.current.services.find(
						(item) => serviceKey(item) === key,
					);
					if (key !== runtime.shownKey && service?.mode === "saver") {
						messagesServiceActions.sleep(key);
					}
				}
			} else if (useMessagesRuntimeStore.getState().isOwner) {
				void navigate({ to: "/messages", search: { service: event.key } });
				if (event.notificationId !== null) {
					messagesWebviews.notificationClicked(event.key, event.notificationId);
				}
			}
		},
	});

	useEffect(() => {
		if (!isOwner) return;
		const { patch } = useMessagesRuntimeStore.getState();
		messagesWebviews.setHandlers({
			onStatus: (key, status) => patch(key, { status }),
			onWebContents: (key, webContentsId) => patch(key, { webContentsId }),
			onAvatar: (key, source) => {
				void electronTrpcClient.messages.saveAvatar
					.mutate({ key, source })
					.then((avatar) => {
						if (avatar) patch(key, { avatar });
					})
					.catch(() => {});
			},
			onBadge: (key, badge) =>
				patch(key, {
					badge: { direct: badge.direct, indirect: badge.indirect },
					signedIn: badge.signedIn,
				}),
			onNotification: (key, notification) => {
				const service = settingsRef.current.services.find(
					(item) => serviceKey(item) === key,
				);
				if (!service) return;
				const content = notificationContent(service, notification, {
					serviceName: serviceDisplayName(service),
					hiddenBody: hiddenBodyRef.current,
				});
				if (!content) return;
				void electronTrpcClient.messages.notify
					.mutate({ key, notificationId: notification.id, ...content })
					.catch(() => {});
			},
		});
		const poll = setInterval(() => messagesWebviews.pollAll(), POLL_MS);
		return () => {
			clearInterval(poll);
			messagesWebviews.setHandlers(null);
			messagesWebviews.unloadAll();
		};
	}, [isOwner]);

	useEffect(() => {
		if (!isOwner || !isLoaded) return;
		const tick = () => {
			const store = useMessagesRuntimeStore.getState();
			const now = Date.now();
			if (shownKey) {
				store.patch(shownKey, { activeSince: now, backgroundWake: false });
			}
			const plan = planRuntimeActions({
				settings,
				instances: useMessagesRuntimeStore.getState().instances,
				loadedKeys: messagesWebviews.loadedKeys(),
				shownKey,
				now,
				returnedAt: returnedAtRef.current,
			});
			for (const { key, action } of plan) {
				const enabled = settings.services.some(
					(service) => serviceKey(service) === key && service.enabled,
				);
				if (action === "load") {
					messagesServiceActions.wake(key, settings.autoCleanCacheMb);
				} else if (enabled) {
					messagesServiceActions.sleep(key);
				} else {
					messagesWebviews.unload(key);
					store.forget(key);
				}
			}
		};
		tickRef.current = tick;
		tick();
		const interval = setInterval(tick, TICK_MS);
		return () => {
			tickRef.current = null;
			clearInterval(interval);
		};
	}, [isOwner, isLoaded, settings, shownKey]);

	const accountKeys = settings.services
		.filter((service) => service.enabled)
		.map(serviceKey)
		.join(",");
	useEffect(() => {
		if (!isOwner || !accountKeys) return;
		let cancelled = false;
		void electronTrpcClient.messages.avatars
			.query({ keys: accountKeys.split(",") })
			.then((avatars) => {
				if (cancelled) return;
				const store = useMessagesRuntimeStore.getState();
				for (const [key, avatar] of Object.entries(avatars)) {
					if (!store.instances[key]?.avatar) store.patch(key, { avatar });
				}
			})
			.catch(() => {});
		return () => {
			cancelled = true;
		};
	}, [isOwner, accountKeys]);

	const unread = messagesBadgeState(
		settings,
		Object.fromEntries(
			Object.entries(instances).map(([key, runtime]) => [key, runtime.badge]),
		),
	);
	useEffect(() => {
		if (!isOwner) return;
		void electronTrpcClient.messages.reportUnread
			.mutate({ count: unread.count, dot: unread.dot })
			.catch(() => {});
	}, [isOwner, unread.count, unread.dot]);

	return null;
}
