/*
 * Adapted from Ferdium's recipe API (src/webview/lib/RecipeWebview.ts and
 * src/jsUtils.ts), https://github.com/ferdium/ferdium-app, Apache-2.0.
 * Changes for Organon: a subset of the API, the host drives the loop with
 * "messages-poll", badges are sent only when they change, and recipes can
 * report whether the account is signed in.
 */

import { MESSAGES_CHANNELS } from "shared/messages/channels";

export interface RecipeHost {
	sendToHost(channel: string, payload: unknown): void;
	insertCSS(css: string): void;
	runInMainWorld(func: () => void): void;
	blobToDataUrl(url: string): Promise<string | null>;
}

export interface RecipeApi {
	loop(fn: () => void): void;
	setBadge(direct?: unknown, indirect?: unknown): void;
	setSignedIn(signedIn: boolean): void;
	/** The signed-in account's own photo: an https, blob or data URL. */
	setAvatar(source: string | null | undefined): void;
	safeParseInt(text: unknown): number;
	injectCSS(css: string): void;
	/** Runs a self-contained function in the page's own JavaScript world. */
	injectMainWorld(func: () => void): void;
}

export type Recipe = (api: RecipeApi) => void;

export function safeParseInt(text: unknown): number {
	if (text === undefined || text === null) return 0;
	const parsed = Number.parseInt(String(text).trim(), 10);
	return Number.isNaN(parsed) ? 0 : Math.max(parsed, 0);
}

export function createRecipeRuntime(host: RecipeHost): {
	api: RecipeApi;
	poll(): void;
} {
	let loopFn: () => void = () => {};
	let badge = { direct: 0, indirect: 0 };
	let signedIn: boolean | null = null;
	let lastSent: string | null = null;
	let warned = false;
	let avatar: string | null = null;

	const report = () => {
		const payload = { ...badge, signedIn };
		const serialized = JSON.stringify(payload);
		if (serialized === lastSent) return;
		lastSent = serialized;
		host.sendToHost(MESSAGES_CHANNELS.badge, payload);
	};

	const api: RecipeApi = {
		loop: (fn) => {
			loopFn = fn;
		},
		setBadge: (direct = 0, indirect = 0) => {
			badge = {
				direct: safeParseInt(direct),
				indirect: safeParseInt(indirect),
			};
			report();
		},
		setSignedIn: (value) => {
			signedIn = value;
			report();
		},
		setAvatar: (source) => {
			if (!source || source === avatar) return;
			avatar = source;
			const send = (value: string | null) => {
				if (value && avatar === source) {
					host.sendToHost(MESSAGES_CHANNELS.avatar, { source: value });
				}
			};
			if (source.startsWith("blob:")) {
				void host.blobToDataUrl(source).then(send, () => {});
			} else {
				send(source);
			}
		},
		safeParseInt,
		injectCSS: (css) => host.insertCSS(css),
		injectMainWorld: (func) => host.runInMainWorld(func),
	};

	return {
		api,
		poll: () => {
			try {
				loopFn();
			} catch (error) {
				if (warned) return;
				warned = true;
				console.warn("[messages] recipe loop failed:", error);
			}
		},
	};
}
