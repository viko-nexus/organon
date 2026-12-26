import { describe, expect, it } from "bun:test";
import {
	browserTabsOn,
	isTabName,
	type TabChildPort,
	TabOpeners,
	TabTargetSession,
} from "./cdp-tab-targets";
import { shimIds } from "./cdp-target-shim";

function fakeTimers() {
	const timers = new Map<number, () => void>();
	let next = 1;
	return {
		timers: {
			setTimeout: (fn: () => void) => {
				const id = next++;
				timers.set(id, fn);
				return id;
			},
			clearTimeout: (id: unknown) => {
				timers.delete(id as number);
			},
		},
		fireAll: () => {
			for (const [id, fn] of [...timers]) {
				timers.delete(id);
				fn();
			}
		},
		pending: () => timers.size,
	};
}

describe("browserTabsOn", () => {
	it("is on unless the off file exists in the home dir", () => {
		const seen: string[] = [];
		const exists = (p: string) => {
			seen.push(p);
			return p === "/home/x/next-browser-tabs-off";
		};
		expect(browserTabsOn({ homeDir: "/home/x", exists })).toBe(false);
		expect(browserTabsOn({ homeDir: "/home/y", exists })).toBe(true);
		expect(seen).toEqual([
			"/home/x/next-browser-tabs-off",
			"/home/y/next-browser-tabs-off",
		]);
	});
});

describe("isTabName", () => {
	it("accepts page names and rejects empty and reserved names", () => {
		expect(isTabName("report")).toBe(true);
		expect(isTabName("")).toBe(false);
		expect(isTabName("_blank")).toBe(false);
		expect(isTabName(undefined)).toBe(false);
	});
});

describe("TabOpeners", () => {
	it("forgets a pane that never registers after the TTL", () => {
		const t = fakeTimers();
		const openers = new TabOpeners(t.timers, 50);
		openers.record("c1", { opener: "root", viaCdp: false });
		openers.record("c2", { opener: "root", viaCdp: false });
		openers.registered("c2");
		expect(t.pending()).toBe(1);
		t.fireAll();
		expect(openers.get("c1")).toBeUndefined();
		expect(openers.get("c2")?.opener).toBe("root");
	});

	it("drops a closed pane's entry and hands its children to its opener", () => {
		const t = fakeTimers();
		const openers = new TabOpeners(t.timers);
		openers.record("c1", { opener: "root", viaCdp: false });
		openers.record("g1", { opener: "c1", viaCdp: false, name: "x" });
		expect(openers.reaches("g1", "root")).toBe(true);

		openers.removed("c1");
		expect(openers.get("c1")).toBeUndefined();
		expect(openers.get("g1")).toMatchObject({
			opener: "root",
			name: undefined,
		});
		expect(openers.reaches("g1", "root")).toBe(true);

		openers.removed("root");
		expect(openers.size).toBe(0);
		expect(t.pending()).toBe(0);
	});

	it("does not loop on a cycle and does not reach an unrelated root", () => {
		const openers = new TabOpeners(fakeTimers().timers);
		openers.record("a", { opener: "b", viaCdp: false });
		openers.record("b", { opener: "a", viaCdp: false });
		expect(openers.reaches("a", "root")).toBe(false);
	});

	it("finds a named tab only for the same opener and while it is live", () => {
		const openers = new TabOpeners(fakeTimers().timers);
		openers.record("c1", { opener: "root", viaCdp: false, name: "report" });
		openers.record("c2", { opener: "other", viaCdp: false, name: "report" });
		expect(openers.findNamed("root", "report", () => true)).toBe("c1");
		expect(openers.findNamed("root", "report", () => false)).toBeUndefined();
		expect(openers.findNamed("root", "nope", () => true)).toBeUndefined();
	});
});

interface FakePort extends TabChildPort {
	attached: Set<string>;
	busy: Set<string>;
	closed: string[];
	opened: Array<{ url: string; background: boolean }>;
	openResult: () => Promise<string>;
}

function setup() {
	const events: Array<{ method: string; params: Record<string, unknown> }> = [];
	const port: FakePort = {
		attached: new Set(),
		busy: new Set(),
		closed: [],
		opened: [],
		openResult: () => Promise.reject(new Error("unset")),
		info: (pane) => ({ url: `https://example.com/${pane}`, title: pane }),
		attach: (pane) => {
			if (port.busy.has(pane)) return false;
			port.attached.add(pane);
			return true;
		},
		detach: (pane) => {
			port.attached.delete(pane);
		},
		open: (url, background) => {
			port.opened.push({ url, background });
			return port.openResult();
		},
		close: async (pane) => {
			if (pane === "stuck") throw new Error("The tab did not close in time");
			port.closed.push(pane);
		},
	};
	const session = new TabTargetSession(
		{
			ids: shimIds("root"),
			info: () => ({ url: "https://example.com/root", title: "Root" }),
		},
		port,
		(event) =>
			events.push(event as { method: string; params: Record<string, unknown> }),
	);
	return { session, port, events };
}

const methods = (events: Array<{ method: string }>) =>
	events.map((e) => e.method);

describe("TabTargetSession", () => {
	it("lists children as page targets in the endpoint's browser context", async () => {
		const { session } = setup();
		session.add("c1", { openerPaneId: "root", closable: false });
		session.add("c2", { closable: true });

		const res = await session.handle("Target.getTargets", {}, undefined);
		const infos = (
			res as { result: { targetInfos: Record<string, unknown>[] } }
		).result.targetInfos;
		expect(infos.map((i) => i.targetId)).toEqual([
			"pane-root",
			"pane-c1",
			"pane-c2",
		]);
		expect(new Set(infos.map((i) => i.browserContextId))).toEqual(
			new Set(["pane-context-root"]),
		);
		expect(infos[1]).toMatchObject({
			type: "page",
			url: "https://example.com/c1",
			openerId: "pane-root",
			attached: false,
		});
		expect(infos[2]?.openerId).toBeUndefined();
	});

	it("auto-attach attaches the root first, then each child with its own session", async () => {
		const { session, port, events } = setup();
		session.add("c1", { openerPaneId: "root", closable: false });

		await session.handle(
			"Target.setAutoAttach",
			{ autoAttach: true, waitForDebuggerOnStart: true, flatten: true },
			undefined,
		);
		expect(methods(events)).toEqual([
			"Target.attachedToTarget",
			"Target.attachedToTarget",
		]);
		expect(events[0]?.params.sessionId).toBe("pane-session-root");
		expect(events[1]?.params).toMatchObject({
			sessionId: "pane-session-c1",
			waitingForDebugger: false,
			targetInfo: {
				targetId: "pane-c1",
				openerId: "pane-root",
				attached: true,
			},
		});
		expect(session.childForSession("pane-session-c1")).toBe("c1");
		expect(session.rootSessionId).toBe("pane-session-root");

		session.add("c2", { openerPaneId: "c1", closable: true });
		expect(events.at(-1)?.params).toMatchObject({
			sessionId: "pane-session-c2",
			targetInfo: { openerId: "pane-c1" },
		});
		expect([...port.attached]).toEqual(["c1", "c2"]);
	});

	it("a page-session setAutoAttach does not touch the children", async () => {
		const { session, port } = setup();
		session.add("c1", { closable: false });
		await session.handle(
			"Target.attachToTarget",
			{ targetId: "pane-root" },
			undefined,
		);
		await session.handle(
			"Target.setAutoAttach",
			{ autoAttach: true },
			"pane-session-root",
		);
		expect(port.attached.size).toBe(0);
	});

	it("lists a busy child as attached and refuses to attach it", async () => {
		const { session, port } = setup();
		port.busy.add("c1");
		session.add("c1", { closable: false });
		await session.handle(
			"Target.setAutoAttach",
			{ autoAttach: true },
			undefined,
		);

		const targets = await session.handle("Target.getTargets", {}, undefined);
		expect(
			(targets as { result: { targetInfos: Record<string, unknown>[] } }).result
				.targetInfos[1],
		).toMatchObject({ targetId: "pane-c1", attached: true });
		expect(
			await session.handle(
				"Target.attachToTarget",
				{ targetId: "pane-c1" },
				undefined,
			),
		).toEqual({ error: "Target is in use by another CDP session" });
		expect(session.childForSession("pane-session-c1")).toBeUndefined();
	});

	it("createTarget answers the new tab's id after its attachedToTarget", async () => {
		const { session, port, events } = setup();
		await session.handle(
			"Target.setAutoAttach",
			{ autoAttach: true },
			undefined,
		);
		port.openResult = async () => {
			session.add("c9", { closable: true });
			return "c9";
		};

		const res = await session.handle(
			"Target.createTarget",
			{ url: "", background: true },
			undefined,
		);
		expect(port.opened).toEqual([{ url: "about:blank", background: true }]);
		expect(res).toEqual({ result: { targetId: "pane-c9" } });
		expect(events.at(-1)?.params.sessionId).toBe("pane-session-c9");
	});

	it("createTarget reports a failed or timed-out open", async () => {
		const { session, port } = setup();
		port.openResult = () =>
			Promise.reject(new Error("Timed out waiting for the new tab"));
		expect(
			await session.handle(
				"Target.createTarget",
				{ url: "https://a.test" },
				undefined,
			),
		).toEqual({ error: "Timed out waiting for the new tab" });
	});

	it("refuses a target id that is neither the root nor a child", async () => {
		const { session, port } = setup();
		for (const method of [
			"Target.attachToTarget",
			"Target.closeTarget",
			"Target.getTargetInfo",
		]) {
			expect(
				await session.handle(method, { targetId: "pane-elsewhere" }, undefined),
			).toEqual({ error: "No target with given id found" });
		}
		expect(session.rootSessionId).toBeNull();
		expect(port.closed).toEqual([]);
	});

	it("closeTarget answers success only once the tab really closed", async () => {
		const { session } = setup();
		session.add("stuck", { closable: true });
		expect(
			await session.handle(
				"Target.closeTarget",
				{ targetId: "pane-stuck" },
				undefined,
			),
		).toEqual({ error: "The tab did not close in time" });
	});

	it("closeTarget closes only a closable child and keeps the root", async () => {
		const { session, port, events } = setup();
		session.add("old", { closable: false });
		session.add("new", { closable: true });
		await session.handle(
			"Target.setAutoAttach",
			{ autoAttach: true },
			undefined,
		);
		events.length = 0;

		expect(
			await session.handle(
				"Target.closeTarget",
				{ targetId: "pane-new" },
				undefined,
			),
		).toEqual({ result: { success: true } });
		expect(
			await session.handle(
				"Target.closeTarget",
				{ targetId: "pane-old" },
				undefined,
			),
		).toHaveProperty("error");
		expect(
			await session.handle(
				"Target.closeTarget",
				{ targetId: "pane-root" },
				undefined,
			),
		).toHaveProperty("error");
		expect(port.closed).toEqual(["new"]);
		// A refused close still detaches, so a waiting client sees the page go.
		expect(
			events
				.filter((e) => e.method === "Target.detachedFromTarget")
				.map((e) => e.params.sessionId),
		).toEqual(["pane-session-old", "pane-session-root"]);
		expect(session.has("old")).toBe(true);
	});

	it("a removed child detaches and, with discovery on, is destroyed", async () => {
		const { session, port, events } = setup();
		await session.handle(
			"Target.setDiscoverTargets",
			{ discover: true },
			undefined,
		);
		session.add("c1", { closable: true });
		await session.handle(
			"Target.attachToTarget",
			{ targetId: "pane-c1" },
			undefined,
		);
		session.changed("c1");
		session.remove("c1");

		expect(methods(events)).toEqual([
			"Target.targetCreated",
			"Target.targetCreated",
			"Target.attachedToTarget",
			"Target.targetInfoChanged",
			"Target.detachedFromTarget",
			"Target.targetDestroyed",
		]);
		expect(port.attached.size).toBe(0);
		expect(session.has("c1")).toBe(false);
	});

	it("answers Target.* on a child session for that child, without root side effects", async () => {
		const { session, events } = setup();
		session.add("c1", { closable: true });
		await session.handle(
			"Target.attachToTarget",
			{ targetId: "pane-c1" },
			undefined,
		);
		events.length = 0;

		const info = await session.handle(
			"Target.getTargetInfo",
			{},
			"pane-session-c1",
		);
		expect(info).toMatchObject({
			result: { targetInfo: { targetId: "pane-c1" } },
		});
		expect(
			await session.handle(
				"Target.setAutoAttach",
				{ autoAttach: true },
				"pane-session-c1",
			),
		).toEqual({ result: {} });
		expect(events).toEqual([]);
		expect(session.rootSessionId).toBeNull();
	});

	it("detaches a child by session id, and dispose lets go of all without events", async () => {
		const { session, port, events } = setup();
		session.add("c1", { closable: true });
		session.add("c2", { closable: true });
		await session.handle(
			"Target.setAutoAttach",
			{ autoAttach: true },
			undefined,
		);
		await session.handle(
			"Target.detachFromTarget",
			{ sessionId: "pane-session-c1" },
			undefined,
		);
		expect(events.at(-1)).toMatchObject({
			method: "Target.detachedFromTarget",
			params: { sessionId: "pane-session-c1" },
		});
		const count = events.length;
		session.dispose();
		expect(port.attached.size).toBe(0);
		expect(events.length).toBe(count);
		expect(port.closed).toEqual([]);
	});
});
