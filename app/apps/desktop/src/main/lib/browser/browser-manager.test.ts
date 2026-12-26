import {
	afterAll,
	afterEach,
	beforeAll,
	beforeEach,
	describe,
	expect,
	mock,
	test,
} from "bun:test";
import { runInThisContext } from "node:vm";
import { webContents } from "electron";
import {
	type PaneLayoutRendererRequest,
	paneLayoutRequests,
} from "main/lib/pane-layout/pane-layout-requests";
import { PROTOCOL_SCHEME } from "shared/constants";
import { browserManager, CdpBusyError } from "./browser-manager";

const wcById = new Map<number, FakeWebContents>();

const fromIdMock = webContents.fromId as unknown as ReturnType<typeof mock>;
const preloadFromId = fromIdMock.getMockImplementation();

beforeAll(() => {
	fromIdMock.mockImplementation((id: number) => wcById.get(id) ?? null);
	// Never stat the real home dir for the phase 24 flag file.
	browserManager.tabsEnabled = () => false;
});

afterAll(() => {
	fromIdMock.mockImplementation(preloadFromId ?? (() => null));
});

interface FakeImage {
	isEmpty: () => boolean;
	toPNG: () => Buffer;
	toJPEG: (quality: number) => Buffer;
	toBitmap: () => Buffer;
	getSize: () => { width: number; height: number };
}

const PNG_IMAGE: FakeImage = {
	isEmpty: () => false,
	toPNG: () => Buffer.from("png"),
	toJPEG: () => Buffer.from("jpeg"),
	toBitmap: () => Buffer.from([0, 0, 0, 255]),
	getSize: () => ({ width: 1, height: 1 }),
};

type WindowOpenHandler = (
	details: Electron.HandlerDetails,
) => Electron.WindowOpenHandlerResponse;

type WcListener = (...args: unknown[]) => void;

interface FakeWebContents {
	throttlingCalls: boolean[];
	isDestroyed: () => boolean;
	isCrashed: () => boolean;
	setBackgroundThrottling: (allowed: boolean) => void;
	setWindowOpenHandler: (handler: WindowOpenHandler) => void;
	windowOpen: WindowOpenHandler | null;
	listeners: Map<string, WcListener[]>;
	on: (event: string, listener: WcListener) => void;
	off: (event: string, listener: WcListener) => void;
	getURL: () => string;
	getTitle: () => string;
	isLoading: () => boolean;
	capturePage: ReturnType<typeof mock>;
	debugger: {
		attach: () => void;
		detach: () => void;
		on: () => void;
		off: () => void;
		sendCommand: ReturnType<typeof mock>;
	};
}

let nextId = 1;

function makeWc(): { wc: FakeWebContents; id: number } {
	const throttlingCalls: boolean[] = [];
	const wc: FakeWebContents = {
		throttlingCalls,
		isDestroyed: () => false,
		isCrashed: () => false,
		setBackgroundThrottling: (allowed: boolean) => {
			throttlingCalls.push(allowed);
		},
		setWindowOpenHandler: (handler: WindowOpenHandler) => {
			wc.windowOpen = handler;
		},
		windowOpen: null,
		listeners: new Map(),
		on: (event, listener) => {
			wc.listeners.set(event, [...(wc.listeners.get(event) ?? []), listener]);
		},
		off: (event, listener) => {
			wc.listeners.set(
				event,
				(wc.listeners.get(event) ?? []).filter((l) => l !== listener),
			);
		},
		getURL: () => "https://example.com",
		getTitle: () => "Example",
		isLoading: () => false,
		capturePage: mock(async () => PNG_IMAGE),
		debugger: {
			attach: () => {},
			detach: () => {},
			on: () => {},
			off: () => {},
			sendCommand: mock(async () => ({})),
		},
	};
	const id = nextId++;
	wcById.set(id, wc);
	return { wc, id };
}

const registered: string[] = [];

function register(paneId: string): FakeWebContents {
	const { wc, id } = makeWc();
	browserManager.register(paneId, id, "ws-1");
	registered.push(paneId);
	return wc;
}

afterEach(() => {
	for (const paneId of registered.splice(0)) {
		browserManager.unregister(paneId);
	}
	wcById.clear();
});

describe("agent wake throttling", () => {
	test("register keeps background throttling enabled by default", () => {
		const wc = register("pane-default");
		expect(wc.throttlingCalls).toEqual([true]);
	});

	test("attachCdp disables throttling for the session and restores on detach", () => {
		const wc = register("pane-cdp");
		const session = browserManager.attachCdp(
			"pane-cdp",
			"ws-1",
			() => {},
			() => {},
		);
		expect(wc.throttlingCalls).toEqual([true, false]);
		session.detach();
		expect(wc.throttlingCalls).toEqual([true, false, true]);
	});

	test("screenshot wakes the pane, retries a failed capture, then re-throttles", async () => {
		const wc = register("pane-shot");
		wc.capturePage
			.mockImplementationOnce(async () => {
				throw new Error("UnknownVizError");
			})
			.mockImplementationOnce(async () => PNG_IMAGE);

		const base64 = await browserManager.capturePng("pane-shot", "ws-1");

		expect(Buffer.from(base64, "base64").toString()).toBe("png");
		expect(wc.capturePage).toHaveBeenCalledTimes(2);
		expect(wc.throttlingCalls).toEqual([true, false, true]);
	});

	test("overlapping wakes are ref-counted: screenshot inside a CDP session does not re-throttle", async () => {
		const wc = register("pane-overlap");
		const session = browserManager.attachCdp(
			"pane-overlap",
			"ws-1",
			() => {},
			() => {},
		);
		await browserManager.capturePng("pane-overlap", "ws-1");
		// Only the CDP attach toggled throttling; the screenshot rode along.
		expect(wc.throttlingCalls).toEqual([true, false]);
		session.detach();
		expect(wc.throttlingCalls).toEqual([true, false, true]);
	});
});

describe("forced CDP detach", () => {
	test("unregister with a live CDP session notifies the client", () => {
		register("pane-force");
		const onDetach = mock((_reason: string) => {});
		browserManager.attachCdp("pane-force", "ws-1", () => {}, onDetach);
		expect(browserManager.getAgentActivePaneIds()).toEqual(["pane-force"]);

		browserManager.unregister("pane-force");

		expect(onDetach).toHaveBeenCalledWith("pane closed");
		expect(browserManager.getAgentActivePaneIds()).toEqual([]);
	});

	test("client-initiated detach does not fire onDetach", () => {
		register("pane-client");
		const onDetach = mock((_reason: string) => {});
		const session = browserManager.attachCdp(
			"pane-client",
			"ws-1",
			() => {},
			onDetach,
		);
		session.detach();
		expect(onDetach).not.toHaveBeenCalled();
	});

	test("Page.captureScreenshot is served via capturePage, not the guest debugger", async () => {
		const wc = register("pane-shim");
		const messages: Array<{ id?: number; result?: { data?: string } }> = [];
		const session = browserManager.attachCdp(
			"pane-shim",
			"ws-1",
			(payload) => messages.push(JSON.parse(payload)),
			() => {},
		);
		const sendCommand = mock(async () => ({}));
		wc.debugger.sendCommand = sendCommand;

		session.send(
			JSON.stringify({ id: 7, method: "Page.captureScreenshot", params: {} }),
		);
		// capturePage resolves asynchronously through the retry loop.
		for (let i = 0; i < 50 && messages.length === 0; i++) {
			await new Promise((r) => setTimeout(r, 10));
		}
		session.detach();

		expect(sendCommand).not.toHaveBeenCalled();
		expect(messages).toHaveLength(1);
		expect(messages[0]?.id).toBe(7);
		expect(
			Buffer.from(messages[0]?.result?.data ?? "", "base64").toString(),
		).toBe("png");
	});

	test("captureScreenshot requests capturePage can't honor keep the native path", async () => {
		const wc = register("pane-shim-passthrough");
		const messages: unknown[] = [];
		const session = browserManager.attachCdp(
			"pane-shim-passthrough",
			"ws-1",
			(payload) => messages.push(JSON.parse(payload)),
			() => {},
		);
		const sendCommand = mock(async () => ({}));
		wc.debugger.sendCommand = sendCommand;

		const passthroughCases = [
			{ clip: { x: 0, y: 0, width: 10, height: 10, scale: 1 } },
			{ captureBeyondViewport: true },
			{ format: "webp" },
			{ fromSurface: false },
			{ optimizeForSpeed: true },
		];
		for (const params of passthroughCases) {
			session.send(
				JSON.stringify({ id: 1, method: "Page.captureScreenshot", params }),
			);
		}
		for (let i = 0; i < 50 && messages.length < passthroughCases.length; i++) {
			await new Promise((r) => setTimeout(r, 10));
		}
		session.detach();

		expect(sendCommand).toHaveBeenCalledTimes(passthroughCases.length);
		expect(wc.capturePage).not.toHaveBeenCalled();
	});

	test("a stale capture release cannot drop a wake acquired after re-registration", async () => {
		const wc1 = register("pane-stale");
		let resolveCapture!: (image: FakeImage) => void;
		wc1.capturePage.mockImplementationOnce(
			() => new Promise<FakeImage>((r) => (resolveCapture = r)),
		);
		const capture = browserManager.capturePng("pane-stale", "ws-1");

		// The pane dies and comes back while the capture is still in flight,
		// and a new CDP session acquires a fresh wake on the reincarnation.
		browserManager.unregister("pane-stale");
		const wc2 = register("pane-stale");
		const session = browserManager.attachCdp(
			"pane-stale",
			"ws-1",
			() => {},
			() => {},
		);

		resolveCapture(PNG_IMAGE);
		await capture;

		// The stale release must not clear the new session's wake.
		expect(browserManager.getAgentActivePaneIds()).toEqual(["pane-stale"]);
		expect(wc2.throttlingCalls[wc2.throttlingCalls.length - 1]).toBe(false);
		session.detach();
	});

	test("a live session forwards commands to the guest debugger", async () => {
		const wc = register("pane-live");
		const messages: Array<{ id?: number; result?: unknown }> = [];
		const session = browserManager.attachCdp(
			"pane-live",
			"ws-1",
			(payload) => messages.push(JSON.parse(payload)),
			() => {},
		);
		const sendCommand = mock(async () => ({ value: 1 }));
		wc.debugger.sendCommand = sendCommand;

		session.send(
			JSON.stringify({
				id: 3,
				method: "Runtime.evaluate",
				params: { expression: "1" },
			}),
		);
		for (let i = 0; i < 50 && messages.length === 0; i++) {
			await new Promise((r) => setTimeout(r, 10));
		}
		session.detach();

		expect(sendCommand).toHaveBeenCalledWith(
			"Runtime.evaluate",
			{ expression: "1" },
			undefined,
		);
		expect(messages).toEqual([{ id: 3, result: { value: 1 } }]);
	});

	test("a send after the guest is destroyed detaches instead of throwing", () => {
		const wc = register("pane-destroyed");
		const onDetach = mock((_reason: string) => {});
		const session = browserManager.attachCdp(
			"pane-destroyed",
			"ws-1",
			() => {},
			onDetach,
		);
		// Guest teardown mid-session: every wc.debugger touch now throws the way
		// Electron's destroyed-WebContents binding does.
		wc.isDestroyed = () => true;
		const destroyedThrow = () => {
			throw new TypeError("Object has been destroyed");
		};
		wc.debugger.off = destroyedThrow;
		wc.debugger.detach = destroyedThrow;
		wc.debugger.sendCommand = mock(destroyedThrow);

		expect(() =>
			session.send(JSON.stringify({ id: 1, method: "Runtime.enable" })),
		).not.toThrow();
		expect(onDetach).toHaveBeenCalledWith("pane closed");
		expect(wc.debugger.sendCommand).not.toHaveBeenCalled();
		expect(browserManager.getAgentActivePaneIds()).toEqual([]);

		// The session is closed now — a second late message is a no-op.
		expect(() =>
			session.send(JSON.stringify({ id: 2, method: "Runtime.enable" })),
		).not.toThrow();
		expect(onDetach).toHaveBeenCalledTimes(1);
	});

	test("forced detach after the guest is destroyed does not throw", () => {
		const wc = register("pane-destroyed-force");
		const onDetach = mock((_reason: string) => {});
		browserManager.attachCdp(
			"pane-destroyed-force",
			"ws-1",
			() => {},
			onDetach,
		);
		wc.isDestroyed = () => true;
		const destroyedThrow = () => {
			throw new TypeError("Object has been destroyed");
		};
		wc.debugger.off = destroyedThrow;
		wc.debugger.detach = destroyedThrow;

		expect(() =>
			browserManager.unregister("pane-destroyed-force"),
		).not.toThrow();
		expect(onDetach).toHaveBeenCalledWith("pane closed");
	});

	test("agent-active events track attach and detach", () => {
		register("pane-state");
		const states: string[][] = [];
		const handler = (state: { paneIds: string[] }) => {
			states.push(state.paneIds);
		};
		browserManager.on("agent-active", handler);
		const session = browserManager.attachCdp(
			"pane-state",
			"ws-1",
			() => {},
			() => {},
		);
		session.detach();
		browserManager.off("agent-active", handler);
		expect(states).toEqual([["pane-state"], []]);
	});
});

describe("CDP session on a crashed guest renderer", () => {
	test("viewport resizes are refused instead of forwarded", () => {
		const wc = register("pane-crashed");
		wc.isCrashed = () => true;
		const messages: Array<{ id?: number; error?: unknown }> = [];
		const session = browserManager.attachCdp(
			"pane-crashed",
			"ws-1",
			(payload) => messages.push(JSON.parse(payload)),
			() => {},
		);
		const sendCommand = mock(async () => ({}));
		wc.debugger.sendCommand = sendCommand;

		session.send(
			JSON.stringify({
				id: 1,
				method: "Emulation.setDeviceMetricsOverride",
				params: {
					width: 400,
					height: 300,
					deviceScaleFactor: 1,
					mobile: false,
				},
			}),
		);
		session.send(
			JSON.stringify({
				id: 2,
				method: "Emulation.setVisibleSize",
				params: { width: 400, height: 300 },
			}),
		);
		session.detach();

		expect(sendCommand).not.toHaveBeenCalled();
		expect(messages.map((m) => [m.id, m.error !== undefined])).toEqual([
			[1, true],
			[2, true],
		]);
	});

	test("navigation is still forwarded, and a live guest still gets viewport resizes", () => {
		const crashed = register("pane-crashed-navigate");
		crashed.isCrashed = () => true;
		const crashedSend = mock(async (_method: string) => ({}));
		crashed.debugger.sendCommand = crashedSend;
		const crashedSession = browserManager.attachCdp(
			"pane-crashed-navigate",
			"ws-1",
			() => {},
			() => {},
		);
		crashedSession.send(
			JSON.stringify({
				id: 1,
				method: "Page.navigate",
				params: { url: "https://example.com" },
			}),
		);

		const live = register("pane-live-emulation");
		const liveSend = mock(async () => ({}));
		live.debugger.sendCommand = liveSend;
		const liveSession = browserManager.attachCdp(
			"pane-live-emulation",
			"ws-1",
			() => {},
			() => {},
		);
		const metrics = {
			width: 400,
			height: 300,
			deviceScaleFactor: 1,
			mobile: false,
		};
		liveSession.send(
			JSON.stringify({
				id: 2,
				method: "Emulation.setDeviceMetricsOverride",
				params: metrics,
			}),
		);
		crashedSession.detach();
		liveSession.detach();

		expect(crashedSend.mock.calls.map((call) => call[0])).toEqual([
			"Page.navigate",
		]);
		expect(liveSend).toHaveBeenCalledWith(
			"Emulation.setDeviceMetricsOverride",
			metrics,
			undefined,
		);
	});
});

describe("host window key forwarding", () => {
	type BeforeInput = (
		event: { preventDefault: () => void },
		input: Record<string, unknown>,
	) => void;

	function makeHostWindow(focusedFrame: { parent: object | null } | null) {
		let handler: BeforeInput | null = null;
		const wc = {
			id: 4242,
			focusedFrame,
			on: (event: string, listener: BeforeInput) => {
				if (event === "before-input-event") handler = listener;
			},
		};
		browserManager.registerHostWindow(wc as unknown as Electron.WebContents);
		const press = (input: Record<string, unknown>) => {
			const event = { preventDefault: mock(() => {}) };
			handler?.(event, { type: "keyDown", ...input });
			return event.preventDefault.mock.calls.length > 0;
		};
		return { wc, press };
	}

	const cmdW = {
		key: "w",
		code: "KeyW",
		meta: true,
		control: false,
		alt: false,
		shift: false,
	};

	test("suppresses and forwards a forwardable chord while a subframe has focus", () => {
		browserManager.setForwardableChords(["meta+w"]);
		const { wc, press } = makeHostWindow({ parent: {} });
		const forwarded: unknown[] = [];
		const listener = (key: unknown) => forwarded.push(key);
		browserManager.on(`host-key-forward:${wc.id}`, listener);
		try {
			expect(press(cmdW)).toBe(true);
			expect(forwarded).toEqual([cmdW]);
			// Not a forwardable chord: the page keeps it.
			expect(press({ ...cmdW, key: "c", code: "KeyC" })).toBe(false);
			expect(forwarded).toHaveLength(1);
		} finally {
			browserManager.off(`host-key-forward:${wc.id}`, listener);
			browserManager.setForwardableChords([]);
		}
	});

	test("leaves keystrokes alone while the top frame (or nothing) has focus", () => {
		browserManager.setForwardableChords(["meta+w"]);
		try {
			expect(makeHostWindow({ parent: null }).press(cmdW)).toBe(false);
			expect(makeHostWindow(null).press(cmdW)).toBe(false);
		} finally {
			browserManager.setForwardableChords([]);
		}
	});
});

describe("window.open handling", () => {
	function openDetails(
		overrides: Partial<Electron.HandlerDetails>,
	): Electron.HandlerDetails {
		return {
			url: "https://accounts.google.com/o/oauth2/auth",
			frameName: "",
			features: "",
			disposition: "foreground-tab",
			referrer: { url: "", policy: "default" },
			...overrides,
		} as Electron.HandlerDetails;
	}

	test("a real popup opens natively, so it keeps its opener and cookie jar", () => {
		const wc = register("pane-popup");
		const result = wc.windowOpen?.(
			openDetails({
				disposition: "new-window",
				features: "width=500,height=600",
			}),
		);
		expect(result?.action).toBe("allow");
		// A sign-in popup must not outlive the page that opened it.
		expect(result?.outlivesOpener).toBe(false);
	});

	test("geometry is left to Electron's own parse of the features string", () => {
		const wc = register("pane-geometry");
		const opts = wc.windowOpen?.(
			openDetails({
				disposition: "new-window",
				features: "width=500,height=600",
			}),
		)?.overrideBrowserWindowOptions;
		// These options outrank Electron's features parse, so re-deriving the
		// geometry here would override Chromium rather than defer to it.
		expect(opts).not.toHaveProperty("width");
		expect(opts).not.toHaveProperty("height");
	});

	test("a popup pins no webPreferences, so it inherits the opener's", () => {
		const wc = register("pane-partition");
		const result = wc.windowOpen?.(openDetails({ disposition: "new-window" }));
		// Inheritance already guarantees no-Node and context isolation. Pinning
		// a value that later diverges from the guest (sandbox especially) makes
		// Electron isolate the child in its own process, which nulls
		// window.opener and silently breaks the sign-in handshake. Not setting
		// a partition is part of the same rule: the popup shares the pane's jar.
		expect(
			result?.overrideBrowserWindowOptions?.webPreferences,
		).toBeUndefined();
	});

	test("an about:blank popup is allowed — auth flows open one then navigate it", () => {
		const wc = register("pane-blank-popup");
		const emitted: string[] = [];
		browserManager.on("new-window:pane-blank-popup", (url: string) => {
			emitted.push(url);
		});
		const result = wc.windowOpen?.(
			openDetails({ url: "about:blank", disposition: "new-window" }),
		);
		expect(result?.action).toBe("allow");
		expect(emitted).toEqual([]);
	});

	test("a target=_blank link is handed to the renderer as a new tab", () => {
		const wc = register("pane-link");
		const emitted: unknown[] = [];
		browserManager.on(
			"new-window:pane-link",
			(url: string, options: { background: boolean }) => {
				emitted.push([url, options]);
			},
		);
		const result = wc.windowOpen?.(
			openDetails({ url: "https://example.com/docs", frameName: "_blank" }),
		);
		expect(result?.action).toBe("deny");
		expect(emitted).toEqual([
			["https://example.com/docs", { background: false }],
		]);
	});

	test("a Cmd+click or middle click asks for a background tab", () => {
		const wc = register("pane-background-link");
		const emitted: unknown[] = [];
		browserManager.on(
			"new-window:pane-background-link",
			(url: string, options: { background: boolean }) => {
				emitted.push([url, options]);
			},
		);
		const result = wc.windowOpen?.(
			openDetails({
				url: "https://example.com/docs",
				disposition: "background-tab",
			}),
		);
		expect(result?.action).toBe("deny");
		expect(emitted).toEqual([
			["https://example.com/docs", { background: true }],
		]);
	});

	test("a bare about:blank open is allowed, not denied as an empty tab", () => {
		// window.open("about:blank") passes no features, so Chromium reports a
		// tab. Denying it returns null to the caller, which auth libraries that
		// open-then-navigate read as a blocked popup.
		const wc = register("pane-blank-tab");
		const emitted: string[] = [];
		browserManager.on("new-window:pane-blank-tab", (url: string) => {
			emitted.push(url);
		});
		expect(wc.windowOpen?.(openDetails({ url: "about:blank" }))?.action).toBe(
			"allow",
		);
		expect(emitted).toEqual([]);
	});

	test("an opened popup is announced, so extensions can hold it as a tab", () => {
		const wc = register("pane-popup-tab");
		const announced: unknown[] = [];
		const listener = ({ window }: { window: unknown }) =>
			announced.push(window);
		browserManager.on("popup-created", listener);
		try {
			const popup = { webContents: makeWc().wc, on: () => {} };
			const nested = { webContents: makeWc().wc, on: () => {} };
			for (const created of wc.listeners.get("did-create-window") ?? [])
				created(popup);
			// Google opens a consent window from inside the sign-in popup; it is
			// a tab of its own too.
			for (const created of popup.webContents.listeners.get(
				"did-create-window",
			) ?? [])
				created(nested);

			expect(announced).toEqual([popup, nested]);
		} finally {
			browserManager.off("popup-created", listener);
		}
	});

	test("a disallowed scheme is denied outright, popup or not", () => {
		const wc = register("pane-scheme");
		const emitted: string[] = [];
		browserManager.on("new-window:pane-scheme", (url: string) => {
			emitted.push(url);
		});
		expect(
			wc.windowOpen?.(openDetails({ url: "file:///etc/passwd" }))?.action,
		).toBe("deny");
		expect(
			wc.windowOpen?.(
				openDetails({ url: "file:///etc/passwd", disposition: "new-window" }),
			)?.action,
		).toBe("deny");
		expect(emitted).toEqual([]);
	});
});

describe("deep links from guest pages", () => {
	function navigate(wc: FakeWebContents, url: string): boolean {
		const event = {
			defaultPrevented: false,
			preventDefault() {
				this.defaultPrevented = true;
			},
		};
		for (const listener of wc.listeners.get("will-navigate") ?? []) {
			listener(event, url);
		}
		return event.defaultPrevented;
	}

	function collectDeepLinks(): { urls: string[]; stop: () => void } {
		const urls: string[] = [];
		const listener = (url: string) => {
			urls.push(url);
		};
		browserManager.on("deep-link", listener);
		return { urls, stop: () => browserManager.off("deep-link", listener) };
	}

	test("a superset:// link click is cancelled in the guest and handed to the app", () => {
		const wc = register("pane-deep-link");
		const { urls, stop } = collectDeepLinks();
		expect(navigate(wc, "organon://pages/my-page")).toBe(true);
		expect(urls).toEqual(["organon://pages/my-page"]);
		stop();
	});

	test("the instance's own registered scheme is handled the same way", () => {
		const wc = register("pane-deep-link-own");
		const { urls, stop } = collectDeepLinks();
		const url = `${PROTOCOL_SCHEME}://tasks/my-task`;
		expect(navigate(wc, url)).toBe(true);
		expect(urls).toEqual([url]);
		stop();
	});

	test("a target=_blank organon:// link is denied as a window and handed to the app", () => {
		const wc = register("pane-deep-link-blank");
		const { urls, stop } = collectDeepLinks();
		const result = wc.windowOpen?.({
			url: "organon://pages/my-page",
			frameName: "_blank",
			features: "",
			disposition: "foreground-tab",
			referrer: { url: "", policy: "default" },
		} as Electron.HandlerDetails);
		expect(result?.action).toBe("deny");
		expect(urls).toEqual(["organon://pages/my-page"]);
		stop();
	});

	test("other disallowed schemes are still cancelled without a deep link", () => {
		const wc = register("pane-deep-link-file");
		const { urls, stop } = collectDeepLinks();
		expect(navigate(wc, "file:///etc/passwd")).toBe(true);
		expect(urls).toEqual([]);
		stop();
	});

	test("ordinary web navigation is untouched", () => {
		const wc = register("pane-deep-link-http");
		const { urls, stop } = collectDeepLinks();
		expect(navigate(wc, "https://example.com/docs")).toBe(false);
		expect(urls).toEqual([]);
		stop();
	});
});

describe("CDP session and browser extensions", () => {
	test("an agent cannot see, run code in, or debug an extension's world", async () => {
		const wc = register("pane-extension-worlds");
		let emit: WcListener = () => {};
		wc.debugger.on = ((event: string, listener: WcListener) => {
			if (event === "message") emit = listener;
		}) as () => void;
		const sendCommand = mock(async (_method: string, _params?: object) => ({}));
		wc.debugger.sendCommand = sendCommand;
		const messages: { id?: number; method?: string; error?: unknown }[] = [];
		const session = browserManager.attachCdp(
			"pane-extension-worlds",
			"ws-1",
			(raw) => messages.push(JSON.parse(raw)),
			() => {},
		);
		const context = (id: number, origin: string) => ({
			context: {
				id,
				origin,
				uniqueId: `u${id}`,
				auxData: { type: "isolated" },
			},
		});
		emit(
			{},
			"Runtime.executionContextCreated",
			context(1, "https://example.com"),
		);
		emit(
			{},
			"Runtime.executionContextCreated",
			context(7, "chrome-extension://hdokiejnpimakedhajhdlcegeplioahd"),
		);
		emit({}, "Runtime.consoleAPICalled", {
			type: "log",
			args: [],
			executionContextId: 7,
		});
		emit({}, "Runtime.consoleAPICalled", {
			type: "log",
			args: [],
			executionContextId: 1,
		});

		const commands: [string, object][] = [
			["Runtime.evaluate", { expression: "1", contextId: 7 }],
			["Runtime.evaluate", { expression: "1", uniqueContextId: "u7" }],
			[
				"Runtime.callFunctionOn",
				{ functionDeclaration: "()=>1", executionContextId: 7 },
			],
			["Debugger.enable", {}],
			["HeapProfiler.takeHeapSnapshot", {}],
			["Runtime.evaluate", { expression: "1", contextId: 9 }],
			["Runtime.evaluate", { expression: "1", contextId: 1 }],
		];
		commands.forEach(([method, params], index) => {
			session.send(JSON.stringify({ id: index + 1, method, params }));
		});
		await Promise.resolve();
		session.detach();

		expect(sendCommand.mock.calls.map((call) => call.slice(0, 2))).toEqual([
			["Runtime.evaluate", { expression: "1", contextId: 1 }],
		]);
		expect(
			messages.map((m) => m.method ?? [m.id, m.error !== undefined]),
		).toEqual([
			"Runtime.executionContextCreated",
			"Runtime.consoleAPICalled",
			[1, true],
			[2, true],
			[3, true],
			[4, true],
			[5, true],
			[6, true],
			[7, false],
		]);
	});
});

describe("right-click menu", () => {
	const { Menu } = require("electron") as typeof import("electron");
	const build = Menu.buildFromTemplate as unknown as ReturnType<typeof mock>;
	const popup = mock();
	const params = {
		linkURL: "",
		pageURL: "https://example.com",
		selectionText: "bonjour",
		editFlags: { canCopy: true, canPaste: false, canSelectAll: false },
	};
	const rightClick = (paneId: string) => {
		const wc = Object.assign(register(paneId), {
			canGoBack: () => false,
			canGoForward: () => false,
		});
		for (const listener of wc.listeners.get("context-menu") ?? []) {
			listener({}, params);
		}
		return wc;
	};

	beforeEach(() => {
		popup.mockClear();
		build.mockImplementation(() => ({ popup }));
	});
	afterEach(() => {
		browserManager.setExtensionMenuItems(() => []);
		build.mockImplementation(() => ({}));
	});

	test("lists the items extensions add, and only for the pane they asked about", () => {
		const translate = { label: "Google Translate" } as Electron.MenuItem;
		const asked: Electron.WebContents[] = [];
		browserManager.setExtensionMenuItems((contents) => {
			asked.push(contents);
			return [translate];
		});

		const wc = rightClick("pane-context-menu");

		const template = build.mock.calls.at(-1)?.[0] as unknown[];
		expect(template).toContain(translate);
		expect(asked).toEqual([wc as unknown as Electron.WebContents]);
		expect(popup).toHaveBeenCalled();
	});

	test("still opens when an extension's items throw", () => {
		browserManager.setExtensionMenuItems(() => {
			throw new Error("broken extension");
		});

		rightClick("pane-context-menu-broken");

		expect(popup).toHaveBeenCalled();
	});
});

describe("guest focus forwarding", () => {
	test("a page that replaces Promise (zone.js) does not spin the mousedown wait", async () => {
		const { wc, id } = makeWc();
		// Main world: zone.js's ZoneAwarePromise isn't a native promise, so
		// executeJavaScript resolves at once with the serialized object.
		const mainWorld = mock(async () => ({ __zone_symbol__state: null }));
		const isolatedWorld = mock(
			(_worldId: number, _scripts: unknown[]) => new Promise(() => {}),
		);
		Object.assign(wc, {
			executeJavaScript: mainWorld,
			executeJavaScriptInIsolatedWorld: isolatedWorld,
		});
		let focused = 0;
		const onFocused = () => {
			focused += 1;
		};
		browserManager.on("pane-focused", onFocused);
		try {
			browserManager.register("pane-zone", id, "ws-1");
			registered.push("pane-zone");
			await new Promise((resolve) => setTimeout(resolve, 20));
			expect(focused).toBe(0);
			expect(mainWorld).not.toHaveBeenCalled();
			// One wait for the next mousedown, still pending: no spin.
			const waits = isolatedWorld.mock.calls.filter(
				(call: unknown[]) => call[0] === 1998,
			);
			expect(waits).toHaveLength(1);
		} finally {
			browserManager.off("pane-focused", onFocused);
		}
	});

	test("a click is forwarded once and a failed wait backs off instead of spinning", async () => {
		const { wc, id } = makeWc();
		const results: unknown[] = [true, undefined, undefined];
		const isolatedWorld = mock((worldId: number, _scripts: unknown[]) =>
			worldId === 1998 && results.length > 0
				? Promise.resolve(results.shift())
				: new Promise(() => {}),
		);
		Object.assign(wc, { executeJavaScriptInIsolatedWorld: isolatedWorld });
		let focused = 0;
		const onFocused = () => {
			focused += 1;
		};
		browserManager.on("pane-focused", onFocused);
		try {
			browserManager.register("pane-click", id, "ws-1");
			registered.push("pane-click");
			await new Promise((resolve) => setTimeout(resolve, 50));
			expect(focused).toBe(1);
			// true, then undefined: two calls, the third waits out the 100 ms back-off.
			const waits = isolatedWorld.mock.calls.filter(
				(call: unknown[]) => call[0] === 1998,
			);
			expect(waits).toHaveLength(2);
		} finally {
			browserManager.off("pane-focused", onFocused);
		}
	});
});

describe("evaluateJS on pages that replace Promise", () => {
	const SCRIPT_FAILED =
		"Script failed to execute, this normally means an error was thrown. Check the renderer console for the error.";
	// Like Electron: awaits only a native promise, and reports a parse or
	// synchronous error with the same generic message.
	const electronLikeExecute = mock(async (code: string) => {
		let value: unknown;
		try {
			value = runInThisContext(code);
		} catch {
			throw new Error(SCRIPT_FAILED);
		}
		const result = value instanceof Promise ? await value : value;
		// Crosses IPC as data: a thenable's `then` is dropped.
		return result === undefined
			? undefined
			: JSON.parse(JSON.stringify(result));
	});
	const g = globalThis as Record<string, unknown>;

	function registerEval(paneId: string) {
		const { wc, id } = makeWc();
		Object.assign(wc, { executeJavaScript: electronLikeExecute });
		browserManager.register(paneId, id, "ws-1");
		registered.push(paneId);
	}

	test("waits for a zone.js-style thenable", async () => {
		registerEval("pane-eval-zone");
		g.zoneLikeFetch = () => ({
			// biome-ignore lint/suspicious/noThenProperty: a ZoneAwarePromise stand-in
			then: (resolve: (value: number) => void) => resolve(5),
		});
		expect(
			await browserManager.evaluateJS("pane-eval-zone", "zoneLikeFetch()"),
		).toBe(5);
	});

	test("statements still run, once", async () => {
		registerEval("pane-eval-statements");
		g.evalRuns = 0;
		expect(
			await browserManager.evaluateJS(
				"pane-eval-statements",
				"globalThis.evalRuns += 1; var evalQ = 2; evalQ * 3",
			),
		).toBe(6);
		expect(g.evalRuns).toBe(1);
	});

	test("an expression that throws keeps its message and runs once", async () => {
		registerEval("pane-eval-throws");
		g.evalRuns = 0;
		await expect(
			browserManager.evaluateJS(
				"pane-eval-throws",
				"(globalThis.evalRuns += 1, missingName.x)",
			),
		).rejects.toThrow("missingName is not defined");
		expect(g.evalRuns).toBe(1);
	});
});

describe("browser tabs over CDP (phase 24)", () => {
	// A stand-in for the window's pane layout handler. It does what the real
	// one leads to: a tab opens (the test registers its pane on new-window),
	// and a closed pane unregisters.
	const RENDERER_ID = 9_999;
	const renderer = {
		ops: [] as PaneLayoutRendererRequest["op"][],
		fail: null as string | null,
		unregisterOnClose: true,
	};
	const onLayoutRequest = (req: PaneLayoutRendererRequest) => {
		renderer.ops.push(req.op);
		if (renderer.fail) {
			paneLayoutRequests.respond(
				{ requestId: req.requestId, error: { message: renderer.fail } },
				req.targetWebContentsId,
			);
			return;
		}
		paneLayoutRequests.respond(
			{
				requestId: req.requestId,
				result: { paneId: null, tabId: null, layout: {} as never },
			},
			req.targetWebContentsId,
		);
		const { op } = req;
		if (op.type === "openBrowserTab") {
			browserManager.emit(`new-window:${op.openerPaneId}`, op.url, {
				background: op.background,
				paneId: op.paneId,
			});
		} else if (op.type === "close") {
			browserManager.emit(`close-pane:${op.paneId}`);
			if (renderer.unregisterOnClose) browserManager.unregister(op.paneId);
		}
	};
	beforeEach(() => {
		browserManager.tabsEnabled = () => true;
		renderer.ops = [];
		renderer.fail = null;
		renderer.unregisterOnClose = true;
		paneLayoutRequests.addSubscriber(RENDERER_ID);
		paneLayoutRequests.on("request", onLayoutRequest);
	});
	afterEach(() => {
		browserManager.tabsEnabled = () => false;
		paneLayoutRequests.removeSubscriber(RENDERER_ID);
		paneLayoutRequests.off("request", onLayoutRequest);
	});

	const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

	const tabDetails = (
		overrides: Partial<Electron.HandlerDetails>,
	): Electron.HandlerDetails =>
		({
			url: "https://example.com/child",
			frameName: "",
			features: "",
			disposition: "foreground-tab",
			referrer: { url: "", policy: "default" },
			...overrides,
		}) as Electron.HandlerDetails;

	function withDebugger(wc: FakeWebContents) {
		const listeners = new Map<string, WcListener>();
		wc.debugger.on = ((event: string, listener: WcListener) => {
			listeners.set(event, listener);
		}) as () => void;
		const attach = mock(() => {});
		wc.debugger.attach = attach;
		return {
			emit: (...args: unknown[]) => listeners.get("message")?.(...args),
			attach,
		};
	}

	type Message = {
		id?: number;
		method?: string;
		params?: Record<string, unknown>;
		result?: Record<string, unknown>;
		error?: { message: string };
		sessionId?: string;
	};

	test("a tab the page opens joins the session as its own target", async () => {
		const root = register("pane-tabs-root");
		withDebugger(root);
		const opened: Array<{ url: string; options: Record<string, unknown> }> = [];
		browserManager.on("new-window:pane-tabs-root", (url: string, options) =>
			opened.push({ url, options }),
		);
		const messages: Message[] = [];
		const session = browserManager.attachCdp(
			"pane-tabs-root",
			"ws-1",
			(raw) => messages.push(JSON.parse(raw)),
			() => {},
		);
		session.send(
			JSON.stringify({
				id: 1,
				method: "Target.setAutoAttach",
				params: { autoAttach: true, flatten: true },
			}),
		);
		await flush();

		root.windowOpen?.(tabDetails({}));
		const childId = opened[0]?.options.paneId as string;
		expect(childId).toMatch(/^pane-[0-9a-f-]{36}$/);

		const { wc: child, id: childWcId } = makeWc();
		const childDebugger = withDebugger(child);
		browserManager.register(childId, childWcId, "ws-1");
		registered.push(childId);
		const attachedEvents = messages.filter(
			(m) => m.method === "Target.attachedToTarget",
		);
		expect(attachedEvents.map((m) => m.params?.sessionId)).toEqual([
			"pane-session-pane-tabs-root",
			`pane-session-${childId}`,
		]);
		expect(attachedEvents[1]?.params?.targetInfo).toMatchObject({
			openerId: "pane-pane-tabs-root",
			browserContextId: "pane-context-pane-tabs-root",
		});
		expect(childDebugger.attach).toHaveBeenCalledTimes(1);
		expect(() =>
			browserManager.attachCdp(
				childId,
				"ws-1",
				() => {},
				() => {},
			),
		).toThrow(CdpBusyError);

		const childSend = mock(async () => ({ value: 2 }));
		child.debugger.sendCommand = childSend;
		const rootSend = mock(async () => ({}));
		root.debugger.sendCommand = rootSend;
		session.send(
			JSON.stringify({
				id: 2,
				method: "Runtime.evaluate",
				params: { expression: "1+1" },
				sessionId: `pane-session-${childId}`,
			}),
		);
		await flush();
		expect(childSend).toHaveBeenCalledWith(
			"Runtime.evaluate",
			{ expression: "1+1" },
			undefined,
		);
		expect(rootSend).not.toHaveBeenCalled();
		expect(messages.find((m) => m.id === 2)).toMatchObject({
			result: { value: 2 },
			sessionId: `pane-session-${childId}`,
		});

		childDebugger.emit({}, "Page.loadEventFired", { timestamp: 1 });
		expect(messages.at(-1)).toMatchObject({
			method: "Page.loadEventFired",
			sessionId: `pane-session-${childId}`,
		});

		browserManager.unregister(childId);
		expect(messages.at(-1)).toMatchObject({
			method: "Target.detachedFromTarget",
			params: { sessionId: `pane-session-${childId}` },
		});
		session.detach();
		browserManager.removeAllListeners("new-window:pane-tabs-root");
	});

	test("createTarget opens a pane and answers once it registered; only such tabs close", async () => {
		register("pane-create-root");
		let childId = "";
		browserManager.on(
			"new-window:pane-create-root",
			(_url: string, options) => {
				childId = options.paneId;
				queueMicrotask(() => register(childId));
			},
		);
		const closes: string[] = [];
		const messages: Message[] = [];
		const session = browserManager.attachCdp(
			"pane-create-root",
			"ws-1",
			(raw) => messages.push(JSON.parse(raw)),
			() => {},
		);
		session.send(
			JSON.stringify({
				id: 1,
				method: "Target.createTarget",
				params: { url: "https://example.com/new" },
			}),
		);
		await flush();
		expect(messages.find((m) => m.id === 1)?.result).toEqual({
			targetId: `pane-${childId}`,
		});

		browserManager.on(`close-pane:${childId}`, () => closes.push(childId));
		session.send(
			JSON.stringify({
				id: 2,
				method: "Target.closeTarget",
				params: { targetId: `pane-${childId}` },
			}),
		);
		await flush();
		expect(closes).toEqual([childId]);

		session.send(
			JSON.stringify({
				id: 3,
				method: "Target.createTarget",
				params: { url: "file:///etc/passwd" },
			}),
		);
		await flush();
		expect(messages.find((m) => m.id === 3)?.error?.message).toContain(
			"not allowed",
		);
		session.detach();
		browserManager.removeAllListeners("new-window:pane-create-root");
		browserManager.removeAllListeners(`close-pane:${childId}`);
	});

	test("createTarget gives up when the tab never registers", async () => {
		register("pane-create-timeout");
		browserManager.createTargetTimeoutMs = 5;
		const messages: Message[] = [];
		const session = browserManager.attachCdp(
			"pane-create-timeout",
			"ws-1",
			(raw) => messages.push(JSON.parse(raw)),
			() => {},
		);
		session.send(
			JSON.stringify({ id: 1, method: "Target.createTarget", params: {} }),
		);
		await new Promise((resolve) => setTimeout(resolve, 20));
		browserManager.createTargetTimeoutMs = 10_000;
		expect(messages.find((m) => m.id === 1)?.error?.message).toBe(
			"Timed out waiting for the new tab",
		);
		session.detach();
	});

	test("window.open with a known name reuses that tab instead of opening another", () => {
		const root = register("pane-named-root");
		const ids: string[] = [];
		browserManager.on("new-window:pane-named-root", (_url: string, options) =>
			ids.push(options.paneId),
		);
		root.windowOpen?.(tabDetails({ frameName: "report" }));
		const child = register(ids[0] as string) as FakeWebContents & {
			loadURL?: ReturnType<typeof mock>;
		};
		child.loadURL = mock(async () => {});

		root.windowOpen?.(
			tabDetails({ frameName: "report", url: "https://example.com/v2" }),
		);
		expect(ids).toHaveLength(1);
		expect(child.loadURL).toHaveBeenCalledWith("https://example.com/v2");

		root.windowOpen?.(tabDetails({ frameName: "_blank" }));
		expect(ids).toHaveLength(2);

		browserManager.unregister(ids[0] as string);
		root.windowOpen?.(tabDetails({ frameName: "report" }));
		expect(ids).toHaveLength(3);
		browserManager.removeAllListeners("new-window:pane-named-root");
	});

	test("the opener map forgets panes as they close", () => {
		const root = register("pane-leak-root");
		const ids: string[] = [];
		browserManager.on("new-window:pane-leak-root", (_url: string, options) =>
			ids.push(options.paneId),
		);
		const openers = (
			browserManager as unknown as { tabOpeners: { size: number } }
		).tabOpeners;
		const before = openers.size;
		root.windowOpen?.(tabDetails({}));
		register(ids[0] as string);
		expect(openers.size).toBe(before + 1);
		browserManager.unregister(ids[0] as string);
		expect(openers.size).toBe(before);
		browserManager.removeAllListeners("new-window:pane-leak-root");
	});

	test("a later session cannot close a tab an earlier session created", async () => {
		register("pane-two-root");
		let childId = "";
		browserManager.on("new-window:pane-two-root", (_url: string, options) => {
			childId = options.paneId;
			queueMicrotask(() => register(childId));
		});
		const first = browserManager.attachCdp(
			"pane-two-root",
			"ws-1",
			() => {},
			() => {},
		);
		first.send(
			JSON.stringify({ id: 1, method: "Target.createTarget", params: {} }),
		);
		await flush();
		first.detach();

		const closes: string[] = [];
		browserManager.on(`close-pane:${childId}`, () => closes.push(childId));
		const messages: Message[] = [];
		const second = browserManager.attachCdp(
			"pane-two-root",
			"ws-1",
			(raw) => messages.push(JSON.parse(raw)),
			() => {},
		);
		second.send(
			JSON.stringify({
				id: 2,
				method: "Target.closeTarget",
				params: { targetId: `pane-${childId}` },
			}),
		);
		await flush();
		expect(messages.find((m) => m.id === 2)?.error).toBeDefined();
		expect(closes).toEqual([]);
		second.detach();
		browserManager.removeAllListeners("new-window:pane-two-root");
		browserManager.removeAllListeners(`close-pane:${childId}`);
	});

	test("an unrelated pane and another workspace's pane are never targets", async () => {
		const root = register("pane-scope-root");
		register("pane-scope-unrelated");
		const ids: string[] = [];
		browserManager.on("new-window:pane-scope-root", (_url: string, options) =>
			ids.push(options.paneId),
		);
		root.windowOpen?.(tabDetails({}));
		const { id: otherWcId } = makeWc();
		browserManager.register(ids[0] as string, otherWcId, "ws-2");
		registered.push(ids[0] as string);

		const messages: Message[] = [];
		const session = browserManager.attachCdp(
			"pane-scope-root",
			"ws-1",
			(raw) => messages.push(JSON.parse(raw)),
			() => {},
		);
		session.send(JSON.stringify({ id: 1, method: "Target.getTargets" }));
		let id = 2;
		for (const pane of ["pane-scope-unrelated", ids[0] as string]) {
			for (const method of ["Target.attachToTarget", "Target.closeTarget"]) {
				session.send(
					JSON.stringify({
						id: id++,
						method,
						params: { targetId: `pane-${pane}` },
					}),
				);
			}
		}
		await flush();
		const infos = messages.find((m) => m.id === 1)?.result?.targetInfos as {
			targetId: string;
		}[];
		expect(infos.map((i) => i.targetId)).toEqual(["pane-pane-scope-root"]);
		for (let i = 2; i < id; i++) {
			expect(messages.find((m) => m.id === i)?.error?.message).toBe(
				"No target with given id found",
			);
		}
		session.detach();
		browserManager.removeAllListeners("new-window:pane-scope-root");
	});

	test("tabs open and close through the pane layout channel, not the opener's own subscription", async () => {
		const root = register("pane-channel-root");
		const ids: string[] = [];
		browserManager.on("new-window:pane-channel-root", (_url: string, options) =>
			ids.push(options.paneId),
		);
		root.windowOpen?.(tabDetails({ disposition: "background-tab" }));
		await flush();
		expect(renderer.ops).toEqual([
			{
				type: "openBrowserTab",
				openerPaneId: "pane-channel-root",
				url: "https://example.com/child",
				background: true,
				paneId: ids[0] as string,
			},
		]);
		browserManager.removeAllListeners("new-window:pane-channel-root");
	});

	test("createTarget reports a tab the window could not open", async () => {
		register("pane-open-fails");
		renderer.fail = "No pane pane-open-fails in this workspace";
		const messages: Message[] = [];
		const session = browserManager.attachCdp(
			"pane-open-fails",
			"ws-1",
			(raw) => messages.push(JSON.parse(raw)),
			() => {},
		);
		session.send(
			JSON.stringify({ id: 1, method: "Target.createTarget", params: {} }),
		);
		await flush();
		expect(messages.find((m) => m.id === 1)?.error?.message).toBe(
			"No pane pane-open-fails in this workspace",
		);
		session.detach();
	});

	test("closeTarget fails when the pane does not really close", async () => {
		register("pane-close-stuck");
		let childId = "";
		browserManager.on(
			"new-window:pane-close-stuck",
			(_url: string, options) => {
				childId = options.paneId;
				register(childId);
			},
		);
		browserManager.closeTargetTimeoutMs = 5;
		const messages: Message[] = [];
		const session = browserManager.attachCdp(
			"pane-close-stuck",
			"ws-1",
			(raw) => messages.push(JSON.parse(raw)),
			() => {},
		);
		session.send(
			JSON.stringify({ id: 1, method: "Target.createTarget", params: {} }),
		);
		await flush();
		renderer.unregisterOnClose = false;
		session.send(
			JSON.stringify({
				id: 2,
				method: "Target.closeTarget",
				params: { targetId: `pane-${childId}` },
			}),
		);
		await new Promise((resolve) => setTimeout(resolve, 20));
		browserManager.closeTargetTimeoutMs = 5_000;
		expect(messages.find((m) => m.id === 2)?.error?.message).toBe(
			"The tab did not close in time",
		);
		session.detach();
		browserManager.removeAllListeners("new-window:pane-close-stuck");
	});

	test("with the flag off the new-window payload carries no pane id", () => {
		browserManager.tabsEnabled = () => false;
		const root = register("pane-flag-off");
		const payloads: unknown[] = [];
		browserManager.on("new-window:pane-flag-off", (_url: string, options) =>
			payloads.push(options),
		);
		root.windowOpen?.(tabDetails({ frameName: "report" }));
		expect(payloads).toEqual([{ background: false }]);
		browserManager.removeAllListeners("new-window:pane-flag-off");
	});
});
