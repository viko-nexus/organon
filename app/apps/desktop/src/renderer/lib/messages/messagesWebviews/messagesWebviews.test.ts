import { afterEach, describe, expect, mock, test } from "bun:test";
import { MESSAGES_CHANNELS } from "shared/messages/channels";
import {
	MessagesWebviews,
	type MessagesWebviewsHandlers,
} from "./messagesWebviews";

type FakeWebview = HTMLElement & {
	send: ReturnType<typeof mock>;
	getWebContentsId: () => number;
	reload: ReturnType<typeof mock>;
};

function makeHandlers(): MessagesWebviewsHandlers {
	return {
		onStatus: mock(() => {}),
		onBadge: mock(() => {}),
		onNotification: mock(() => {}),
		onWebContents: mock(() => {}),
		onAvatar: mock(() => {}),
	};
}

function makeRegistry(handlers = makeHandlers()) {
	const prepare = mock(async (_partition: string) => {});
	const registry = new MessagesWebviews(prepare, () => {
		const element = document.createElement("webview") as unknown as FakeWebview;
		element.send = mock(() => {});
		element.getWebContentsId = () => 42;
		element.reload = mock(() => {});
		return element as unknown as Electron.WebviewTag;
	});
	registry.setHandlers(handlers);
	return { registry, prepare, handlers };
}

function dispatch(webview: Element, type: string, props: object = {}) {
	webview.dispatchEvent(Object.assign(new Event(type), props));
}

const webviewOf = () => document.querySelector("webview") as FakeWebview;

afterEach(() => {
	document.body.innerHTML = "";
});

describe("MessagesWebviews", () => {
	test("prepares the session, then loads the service in its own partition", async () => {
		const { registry, prepare, handlers } = makeRegistry();
		await registry.load(
			"whatsapp-1",
			"persist:messages-whatsapp-1",
			"https://web.whatsapp.com/",
		);
		const webview = webviewOf();
		expect(prepare).toHaveBeenCalledWith("persist:messages-whatsapp-1");
		expect(webview.getAttribute("partition")).toBe(
			"persist:messages-whatsapp-1",
		);
		expect(webview.getAttribute("src")).toBe("https://web.whatsapp.com/");
		expect(webview.hasAttribute("allowpopups")).toBe(true);
		expect(webview.style.visibility).toBe("hidden");
		expect(handlers.onStatus).toHaveBeenCalledWith("whatsapp-1", "loading");
		expect(registry.isLoaded("whatsapp-1")).toBe(true);
	});

	test("forwards badges and notifications from the page", async () => {
		const { registry, handlers } = makeRegistry();
		await registry.load(
			"telegram-1",
			"persist:messages-telegram-1",
			"https://web.telegram.org/",
		);
		const webview = webviewOf();
		dispatch(webview, "dom-ready");
		expect(handlers.onStatus).toHaveBeenCalledWith("telegram-1", "ready");
		expect(handlers.onWebContents).toHaveBeenCalledWith("telegram-1", 42);
		const badge = { direct: 1, indirect: 2, signedIn: true };
		dispatch(webview, "ipc-message", {
			channel: MESSAGES_CHANNELS.badge,
			args: [badge],
		});
		expect(handlers.onBadge).toHaveBeenCalledWith("telegram-1", badge);
		const note = { id: 3, title: "Ana", body: "Hi" };
		dispatch(webview, "ipc-message", {
			channel: MESSAGES_CHANNELS.notification,
			args: [note],
		});
		expect(handlers.onNotification).toHaveBeenCalledWith("telegram-1", note);
	});

	test("counts a page as ready once its preload reports in", async () => {
		const { registry, handlers } = makeRegistry();
		await registry.load(
			"whatsapp-1",
			"persist:messages-whatsapp-1",
			"https://web.whatsapp.com/",
		);
		const webview = webviewOf();
		dispatch(webview, "ipc-message", {
			channel: MESSAGES_CHANNELS.ready,
			args: [],
		});
		expect(handlers.onStatus).toHaveBeenLastCalledWith("whatsapp-1", "ready");
		registry.pollAll();
		expect(webview.send).toHaveBeenCalledWith(MESSAGES_CHANNELS.poll);
	});

	test("forwards the account photo from the page", async () => {
		const { registry, handlers } = makeRegistry();
		await registry.load(
			"whatsapp-2",
			"persist:messages-whatsapp-2",
			"https://web.whatsapp.com/",
		);
		dispatch(webviewOf(), "ipc-message", {
			channel: MESSAGES_CHANNELS.avatar,
			args: [{ source: "https://pps.whatsapp.net/p.jpg" }],
		});
		dispatch(webviewOf(), "ipc-message", {
			channel: MESSAGES_CHANNELS.avatar,
			args: [{ source: 42 }],
		});
		expect(handlers.onAvatar).toHaveBeenCalledTimes(1);
		expect(handlers.onAvatar).toHaveBeenCalledWith(
			"whatsapp-2",
			"https://pps.whatsapp.net/p.jpg",
		);
	});

	test("polls only pages that are ready", async () => {
		const { registry } = makeRegistry();
		await registry.load(
			"telegram-1",
			"persist:messages-telegram-1",
			"https://web.telegram.org/",
		);
		const webview = webviewOf();
		registry.pollAll();
		expect(webview.send).not.toHaveBeenCalled();
		dispatch(webview, "dom-ready");
		registry.pollAll();
		expect(webview.send).toHaveBeenCalledWith(MESSAGES_CHANNELS.poll);
	});

	test("shows the webview over its placeholder and hides it on detach", async () => {
		const { registry } = makeRegistry();
		await registry.load(
			"googlechat-1",
			"persist:messages-googlechat-1",
			"https://chat.google.com/",
		);
		const placeholder = document.createElement("div");
		placeholder.getBoundingClientRect = () =>
			({ top: 48, left: 300, width: 800, height: 600 }) as DOMRect;
		document.body.appendChild(placeholder);
		registry.attach("googlechat-1", placeholder);
		const webview = webviewOf();
		expect(webview.style.visibility).toBe("visible");
		expect(webview.style.top).toBe("48px");
		expect(webview.style.left).toBe("300px");
		expect(webview.style.width).toBe("800px");
		registry.setCovered("googlechat-1", true);
		expect(webview.style.visibility).toBe("hidden");
		registry.setCovered("googlechat-1", false);
		expect(webview.style.visibility).toBe("visible");
		registry.detach("googlechat-1");
		expect(webview.style.visibility).toBe("hidden");
	});

	test("paints the page above the page layer it opens in", async () => {
		const { registry } = makeRegistry();
		await registry.load(
			"telegram-1",
			"persist:messages-telegram-1",
			"https://web.telegram.org/",
		);
		// The page layer is drawn over the workspace (phase 22): a page
		// shown in it must sit above the layer, not under its background.
		const layer = document.createElement("div");
		layer.setAttribute("data-browser-layer", "raised");
		const inLayer = layer.appendChild(document.createElement("div"));
		const inPage = document.createElement("div");
		document.body.append(layer, inPage);
		registry.attach("telegram-1", inLayer);
		expect(webviewOf().style.zIndex).toBe("31");
		registry.attach("telegram-1", inPage);
		expect(webviewOf().style.zIndex).toBe("");
	});

	test("leaves the page layer's resize handle uncovered", async () => {
		const { registry } = makeRegistry();
		await registry.load(
			"telegram-1",
			"persist:messages-telegram-1",
			"https://web.telegram.org/",
		);
		const box =
			(left: number, width: number, top = 0, height = 900) =>
			() =>
				({
					left,
					top,
					width,
					height,
					right: left + width,
					bottom: top + height,
				}) as DOMRect;
		// The layer: wrapper > panel > [page, handle], as PageLayerShell draws it.
		const layer = document.createElement("div");
		layer.setAttribute("data-browser-layer", "raised");
		const panel = layer.appendChild(document.createElement("div"));
		const page = panel.appendChild(document.createElement("section"));
		const handle = panel.appendChild(document.createElement("div"));
		handle.setAttribute("role", "separator");
		handle.getBoundingClientRect = box(988, 20);
		// A separator inside the page is not the layer's handle.
		const pageSeparator = page.appendChild(document.createElement("div"));
		pageSeparator.setAttribute("role", "separator");
		pageSeparator.getBoundingClientRect = box(400, 4);
		const placeholder = page.appendChild(document.createElement("div"));
		placeholder.getBoundingClientRect = box(300, 700, 90, 810);
		// The test DOM reads every ancestor as clipping: make them the window.
		for (const element of [layer, panel, page]) {
			element.getBoundingClientRect = box(0, 1470, 0, 922);
		}
		document.body.append(layer);
		registry.attach("telegram-1", placeholder);
		expect(webviewOf().style.clipPath).toBe("inset(0px 12px 0px 0px)");
		layer.remove();
	});

	test("removes the page when the service sleeps", async () => {
		const { registry, handlers } = makeRegistry();
		await registry.load(
			"whatsapp-1",
			"persist:messages-whatsapp-1",
			"https://web.whatsapp.com/",
		);
		registry.unload("whatsapp-1");
		expect(document.querySelector("webview")).toBeNull();
		expect(registry.isLoaded("whatsapp-1")).toBe(false);
		expect(handlers.onStatus).toHaveBeenLastCalledWith(
			"whatsapp-1",
			"sleeping",
		);
	});

	test("marks a crashed page as failed", async () => {
		const { registry, handlers } = makeRegistry();
		await registry.load(
			"whatsapp-1",
			"persist:messages-whatsapp-1",
			"https://web.whatsapp.com/",
		);
		dispatch(webviewOf(), "render-process-gone");
		expect(handlers.onStatus).toHaveBeenLastCalledWith("whatsapp-1", "failed");
	});
});
