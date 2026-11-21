/*
 * Adapted from the WhatsApp recipe 3.5.8 (recipes/whatsapp/webview.js,
 * webview-unsafe.js and service.css), https://github.com/ferdium/ferdium-recipes,
 * MIT, Copyright (c) 2022 Ferdium Contributors.
 * Changes for Organon: TypeScript, a pure count function, a missing
 * muteExpiration counts as not muted, the account photo is reported, and the
 * dialog title and dark mode hooks are left out.
 */
import type { Recipe } from "../recipe-runtime";

export interface WhatsAppChat {
	unreadCount?: number;
	archive?: boolean;
	muteExpiration?: number;
	isAutoMuted?: boolean;
}

export function countWhatsAppChats(chats: WhatsAppChat[]): {
	direct: number;
	indirect: number;
} {
	let direct = 0;
	let indirect = 0;
	for (const chat of chats) {
		const unread = chat.unreadCount ?? 0;
		if (unread <= 0 || chat.archive) continue;
		if ((chat.muteExpiration ?? 0) !== 0 || chat.isAutoMuted)
			indirect += unread;
		else direct += unread;
	}
	return { direct, indirect };
}

const WHATSAPP_CSS = `
.app-wrapper-web .app,
.app-wrapper-web .two,
.app-wrapper-web .three,
.app-wrapper-web .h70RQ {
	width: 100% !important;
	height: 100% !important;
	top: 0 !important;
}
.app-wrapper-web ._aigs {
	max-width: none !important;
}`;

/** WhatsApp Web calls pushState in bursts; at most one call goes through per 5 s. */
export function throttlePushState(): void {
	const original = window.history.pushState;
	let count = 0;
	window.history.pushState = (...args) => {
		if (count >= 1) return;
		original.apply(window.history, args);
		count += 1;
		setTimeout(() => {
			count = 0;
		}, 5000);
	};
}

/** The photo on the profile button at the foot of WhatsApp's navigation rail. */
export function findWhatsAppAvatar(): string | null {
	const images = document.querySelectorAll<HTMLImageElement>(
		'[data-testid="navbar-footer-section"] button[data-navbar-item] img[src^="https://"]',
	);
	return images[images.length - 1]?.src ?? null;
}

export const whatsappRecipe: Recipe = (api) => {
	let db: IDBDatabase | null = null;
	let opening = false;

	const readCounts = () => {
		if (!db) return;
		const query = db
			.transaction("chat", "readonly")
			.objectStore("chat")
			.getAll();
		query.onsuccess = () => {
			const { direct, indirect } = countWhatsAppChats(query.result);
			api.setBadge(direct, indirect);
		};
	};

	const openDatabase = async () => {
		if (opening) return;
		opening = true;
		try {
			const databases = await indexedDB.databases();
			if (!databases.some((entry) => entry.name === "model-storage")) return;
			const request = indexedDB.open("model-storage");
			request.onsuccess = () => {
				db = request.result;
				db.onversionchange = () => {
					db?.close();
					db = null;
				};
			};
		} finally {
			opening = false;
		}
	};

	api.injectMainWorld(throttlePushState);
	api.injectCSS(WHATSAPP_CSS);
	api.loop(() => {
		if (db) readCounts();
		else void openDatabase();
		api.setAvatar(findWhatsAppAvatar());
	});
};
