import { contextBridge, ipcRenderer, webFrame } from "electron";
import { MESSAGES_CHANNELS } from "shared/messages/channels";
import { installNotificationShim } from "./messages-guest/notification-shim";
import { createNotificationsHandler } from "./messages-guest/notifications";
import { createRecipeRuntime } from "./messages-guest/recipe-runtime";
import { recipeForHost } from "./messages-guest/recipes";

const BRIDGE_NAME = "organonMessages";

const MAX_AVATAR_BYTES = 512 * 1024;

async function blobToDataUrl(url: string): Promise<string | null> {
	const blob = await (await fetch(url)).blob();
	if (!blob.type.startsWith("image/") || blob.size > MAX_AVATAR_BYTES) {
		return null;
	}
	return new Promise((resolve) => {
		const reader = new FileReader();
		reader.onload = () =>
			resolve(typeof reader.result === "string" ? reader.result : null);
		reader.onerror = () => resolve(null);
		reader.readAsDataURL(blob);
	});
}

function start(): void {
	const recipe = recipeForHost(location.hostname);
	if (!recipe) return;

	const notifications = createNotificationsHandler((channel, payload) =>
		ipcRenderer.sendToHost(channel, payload),
	);
	contextBridge.exposeInMainWorld(BRIDGE_NAME, {
		displayNotification: (title: unknown, options: unknown) =>
			notifications.display(title, options),
	});
	contextBridge.executeInMainWorld({
		func: installNotificationShim,
		args: [BRIDGE_NAME],
	});
	ipcRenderer.on(MESSAGES_CHANNELS.notificationClick, (_event, id: unknown) => {
		if (typeof id === "number") notifications.clicked(id);
	});

	const runtime = createRecipeRuntime({
		sendToHost: (channel, payload) => ipcRenderer.sendToHost(channel, payload),
		insertCSS: (css) => webFrame.insertCSS(css),
		runInMainWorld: (func) => contextBridge.executeInMainWorld({ func }),
		blobToDataUrl,
	});
	ipcRenderer.on(MESSAGES_CHANNELS.poll, () => runtime.poll());

	const runRecipe = () => {
		recipe.run(runtime.api);
		ipcRenderer.sendToHost(MESSAGES_CHANNELS.ready);
	};
	if (document.readyState === "loading") {
		document.addEventListener("DOMContentLoaded", runRecipe, { once: true });
	} else {
		runRecipe();
	}
}

if (window === window.top) start();
