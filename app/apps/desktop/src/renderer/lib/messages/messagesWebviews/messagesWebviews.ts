import { pointerPassthrough } from "renderer/lib/pointer-passthrough";
import {
	RAISED_LAYER_SELECTOR,
	RAISED_WEBVIEW_Z,
} from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/BrowserPane/constants";
import {
	clippingAncestorRects,
	visibleClipPath,
} from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/BrowserPane/utils/visibleClipPath";
import type { MessagesInstanceKey } from "shared/messages/catalog";
import { MESSAGES_CHANNELS } from "shared/messages/channels";

// PageLayerShell's layer: wrapper > panel > [page, resize handle].
function layerHandle(layer: Element | null): Element | undefined {
	for (const panel of layer?.children ?? []) {
		for (const child of panel.children) {
			if (child.getAttribute("role") === "separator") return child;
		}
	}
}

export type MessagesWebviewStatus = "loading" | "ready" | "failed" | "sleeping";

export interface MessagesBadgeReport {
	direct: number;
	indirect: number;
	signedIn: boolean | null;
}

export interface MessagesNotificationReport {
	id: number;
	title: string;
	body: string;
}

export interface MessagesWebviewsHandlers {
	onStatus(key: MessagesInstanceKey, status: MessagesWebviewStatus): void;
	onBadge(key: MessagesInstanceKey, badge: MessagesBadgeReport): void;
	onNotification(
		key: MessagesInstanceKey,
		notification: MessagesNotificationReport,
	): void;
	onWebContents(key: MessagesInstanceKey, webContentsId: number): void;
	onAvatar(key: MessagesInstanceKey, source: string): void;
}

interface Entry {
	webview: Electron.WebviewTag;
	ready: boolean;
	removeListeners: () => void;
}

const ROOT_ID = "messages-runtime-root";
const ABORTED_LOAD = -3;

const isRecord = (value: unknown): value is Record<string, unknown> =>
	typeof value === "object" && value !== null;

function asBadge(value: unknown): MessagesBadgeReport | null {
	if (!isRecord(value)) return null;
	const { direct, indirect, signedIn } = value;
	if (typeof direct !== "number" || typeof indirect !== "number") return null;
	return {
		direct,
		indirect,
		signedIn: typeof signedIn === "boolean" ? signedIn : null,
	};
}

function asNotification(value: unknown): MessagesNotificationReport | null {
	if (!isRecord(value) || typeof value.id !== "number") return null;
	return {
		id: value.id,
		title: String(value.title ?? ""),
		body: String(value.body ?? ""),
	};
}

/**
 * Keeps one <webview> per Messages account in a body-level container, so a
 * page survives route changes. A shown webview is laid over its placeholder,
 * as the browser panes are.
 */
export class MessagesWebviews {
	private entries = new Map<MessagesInstanceKey, Entry>();
	private loading = new Map<MessagesInstanceKey, Promise<void>>();
	private placeholders = new Map<MessagesInstanceKey, HTMLElement>();
	private observers = new Map<MessagesInstanceKey, ResizeObserver>();
	/** Keys whose page is covered by the app's own loading or error view. */
	private covered = new Set<MessagesInstanceKey>();
	private handlers: MessagesWebviewsHandlers | null = null;
	private globalListenersInstalled = false;

	constructor(
		private readonly prepare: (partition: string) => Promise<void>,
		private readonly createWebview: () => Electron.WebviewTag = () =>
			document.createElement("webview") as Electron.WebviewTag,
	) {}

	setHandlers(handlers: MessagesWebviewsHandlers | null): void {
		this.handlers = handlers;
	}

	isLoaded(key: MessagesInstanceKey): boolean {
		return this.entries.has(key) || this.loading.has(key);
	}

	loadedKeys(): Set<MessagesInstanceKey> {
		return new Set([...this.entries.keys(), ...this.loading.keys()]);
	}

	unloadAll(): void {
		for (const key of this.loadedKeys()) this.unload(key);
	}

	load(
		key: MessagesInstanceKey,
		partition: string,
		url: string,
	): Promise<void> {
		if (this.entries.has(key)) return Promise.resolve();
		const pending = this.loading.get(key);
		if (pending) return pending;
		const promise = this.prepare(partition)
			.then(() => {
				if (this.loading.get(key) !== promise) return;
				this.create(key, partition, url);
			})
			.finally(() => {
				if (this.loading.get(key) === promise) this.loading.delete(key);
			});
		this.loading.set(key, promise);
		this.handlers?.onStatus(key, "loading");
		return promise;
	}

	unload(key: MessagesInstanceKey): void {
		this.loading.delete(key);
		const entry = this.entries.get(key);
		if (entry) {
			entry.removeListeners();
			entry.webview.remove();
			this.entries.delete(key);
		}
		this.handlers?.onStatus(key, "sleeping");
	}

	reload(key: MessagesInstanceKey): void {
		const entry = this.entries.get(key);
		if (!entry) return;
		entry.ready = false;
		this.handlers?.onStatus(key, "loading");
		entry.webview.reload();
	}

	attach(key: MessagesInstanceKey, placeholder: HTMLElement): void {
		this.detach(key);
		this.placeholders.set(key, placeholder);
		const observer = new ResizeObserver(() => this.layout(key));
		observer.observe(placeholder);
		this.observers.set(key, observer);
		this.layout(key);
	}

	detach(key: MessagesInstanceKey): void {
		this.observers.get(key)?.disconnect();
		this.observers.delete(key);
		this.placeholders.delete(key);
		const entry = this.entries.get(key);
		if (entry) entry.webview.style.visibility = "hidden";
	}

	/** Hides an attached page while the app shows its own view in its place. */
	setCovered(key: MessagesInstanceKey, covered: boolean): void {
		if (covered) this.covered.add(key);
		else this.covered.delete(key);
		this.layout(key);
	}

	/** Runs on each frame while the sidebar slides. */
	relayout(): void {
		for (const key of this.placeholders.keys()) this.layout(key);
	}

	pollAll(): void {
		for (const entry of this.entries.values()) {
			if (entry.ready) entry.webview.send(MESSAGES_CHANNELS.poll);
		}
	}

	notificationClicked(key: MessagesInstanceKey, notificationId: number): void {
		const entry = this.entries.get(key);
		if (entry?.ready) {
			entry.webview.send(MESSAGES_CHANNELS.notificationClick, notificationId);
		}
	}

	private root(): HTMLElement {
		const existing = document.getElementById(ROOT_ID);
		if (existing) return existing;
		const root = document.createElement("div");
		root.id = ROOT_ID;
		root.style.width = "0";
		root.style.height = "0";
		root.style.pointerEvents = "none";
		document.body.appendChild(root);
		this.installGlobalListeners();
		return root;
	}

	private installGlobalListeners(): void {
		if (this.globalListenersInstalled) return;
		this.globalListenersInstalled = true;
		window.addEventListener("resize", () => this.relayout());
		pointerPassthrough.subscribe((active) => {
			for (const key of this.placeholders.keys()) {
				const entry = this.entries.get(key);
				if (entry) entry.webview.style.pointerEvents = active ? "none" : "auto";
			}
		});
	}

	private create(key: MessagesInstanceKey, partition: string, url: string) {
		const webview = this.createWebview();
		webview.setAttribute("partition", partition);
		webview.setAttribute("allowpopups", "");
		Object.assign(webview.style, {
			position: "fixed",
			top: "0px",
			left: "0px",
			width: `${window.innerWidth}px`,
			height: `${window.innerHeight}px`,
			margin: "0",
			padding: "0",
			border: "none",
			visibility: "hidden",
			pointerEvents: "auto",
		});
		webview.setAttribute("src", url);
		const entry: Entry = { webview, ready: false, removeListeners: () => {} };

		const onDomReady = () => {
			if (entry.ready) return;
			entry.ready = true;
			this.handlers?.onStatus(key, "ready");
			this.handlers?.onWebContents(key, webview.getWebContentsId());
		};
		const onIpcMessage = (event: Event) => {
			const { channel, args } = event as Electron.IpcMessageEvent;
			onDomReady();
			if (channel === MESSAGES_CHANNELS.badge) {
				const badge = asBadge(args[0]);
				if (badge) this.handlers?.onBadge(key, badge);
			} else if (channel === MESSAGES_CHANNELS.avatar) {
				const source = isRecord(args[0]) ? args[0].source : undefined;
				if (typeof source === "string") this.handlers?.onAvatar(key, source);
			} else if (channel === MESSAGES_CHANNELS.notification) {
				const notification = asNotification(args[0]);
				if (notification) this.handlers?.onNotification(key, notification);
			}
		};
		const onGone = () => {
			entry.ready = false;
			this.handlers?.onStatus(key, "failed");
		};
		const onFailLoad = (event: Event) => {
			const { isMainFrame, errorCode } = event as Electron.DidFailLoadEvent;
			if (isMainFrame && errorCode !== ABORTED_LOAD) onGone();
		};
		webview.addEventListener("dom-ready", onDomReady);
		webview.addEventListener("ipc-message", onIpcMessage);
		webview.addEventListener("render-process-gone", onGone);
		webview.addEventListener("did-fail-load", onFailLoad);
		entry.removeListeners = () => {
			webview.removeEventListener("dom-ready", onDomReady);
			webview.removeEventListener("ipc-message", onIpcMessage);
			webview.removeEventListener("render-process-gone", onGone);
			webview.removeEventListener("did-fail-load", onFailLoad);
		};

		this.entries.set(key, entry);
		this.root().appendChild(webview);
		this.layout(key);
	}

	private layout(key: MessagesInstanceKey): void {
		const entry = this.entries.get(key);
		const placeholder = this.placeholders.get(key);
		if (!entry || !placeholder) return;
		const rect = placeholder.getBoundingClientRect();
		const style = entry.webview.style;
		style.top = `${rect.top}px`;
		style.left = `${rect.left}px`;
		style.width = `${rect.width}px`;
		style.height = `${rect.height}px`;
		// In the page layer, the page must sit above the layer's background,
		// but leave uncovered the layer's resize handle, which reaches into it.
		const layer = placeholder.closest(RAISED_LAYER_SELECTOR);
		const handle = layerHandle(layer);
		style.clipPath = visibleClipPath(
			rect,
			clippingAncestorRects(placeholder),
			handle ? [handle.getBoundingClientRect()] : [],
		);
		style.zIndex = layer ? RAISED_WEBVIEW_Z : "";
		const hidden =
			this.covered.has(key) ||
			getComputedStyle(placeholder).visibility === "hidden";
		style.visibility = hidden ? "hidden" : "visible";
		style.pointerEvents = pointerPassthrough.active ? "none" : "auto";
	}
}
