/**
 * Browser tabs over a pane's CDP endpoint (phase 24, behind the
 * `next-browser-tabs` file). Panes opened from the endpoint's pane, by a
 * `window.open` / `target="_blank"` in its page or by `Target.createTarget`,
 * show up as extra `page` targets of the same endpoint, each with its own
 * flatten session. Free of Electron imports; `browser-manager.ts` wires it.
 */
import path from "node:path";
import { handleTargetCommand, type ShimIds, shimIds } from "./cdp-target-shim";

export const NEXT_BROWSER_TABS_OFF_FILE = "next-browser-tabs-off";

/** On by default; the `next-browser-tabs-off` file turns it off. */
export function browserTabsOn({
	homeDir,
	exists,
}: {
	homeDir: string;
	exists: (filePath: string) => boolean;
}): boolean {
	return !exists(path.join(homeDir, NEXT_BROWSER_TABS_OFF_FILE));
}

/** HTML reserves names that start with `_` (`_blank`, `_self`, …). */
export function isTabName(name: string | undefined): name is string {
	return typeof name === "string" && name !== "" && !name.startsWith("_");
}

export interface TabOpener {
	opener: string;
	viaCdp: boolean;
	/** Grows with each recorded pane, so a session can tell what opened after it started. */
	order: number;
	name?: string;
}

interface Timers {
	setTimeout: (fn: () => void, ms: number) => unknown;
	clearTimeout: (timer: unknown) => void;
}

const realTimers: Timers = {
	setTimeout: (fn, ms) => setTimeout(fn, ms),
	clearTimeout: (timer) => clearTimeout(timer as ReturnType<typeof setTimeout>),
};

/** A pane that never registers (its tab was never made) is forgotten after this. */
export const PENDING_TAB_TTL_MS = 60_000;

/**
 * Which pane opened which. An entry lives while its pane is registered, or up
 * to `PENDING_TAB_TTL_MS` before it registers, so the map cannot grow past the
 * live panes.
 */
export class TabOpeners {
	private entries = new Map<string, TabOpener>();
	private pending = new Map<string, unknown>();
	private recorded = 0;

	constructor(
		private timers: Timers = realTimers,
		private pendingTtlMs = PENDING_TAB_TTL_MS,
	) {}

	record(child: string, entry: Omit<TabOpener, "order">): void {
		this.recorded += 1;
		this.entries.set(child, { ...entry, order: this.recorded });
		this.pending.set(
			child,
			this.timers.setTimeout(() => this.removed(child), this.pendingTtlMs),
		);
	}

	registered(pane: string): void {
		const timer = this.pending.get(pane);
		if (timer === undefined) return;
		this.timers.clearTimeout(timer);
		this.pending.delete(pane);
	}

	/** The pane closed: forget it, and hand its children to its own opener. */
	removed(pane: string): void {
		this.registered(pane);
		const gone = this.entries.get(pane);
		this.entries.delete(pane);
		for (const [child, entry] of this.entries) {
			if (entry.opener !== pane) continue;
			if (gone) {
				this.entries.set(child, {
					...entry,
					opener: gone.opener,
					name: undefined,
				});
			} else {
				this.registered(child);
				this.entries.delete(child);
			}
		}
	}

	get(child: string): TabOpener | undefined {
		return this.entries.get(child);
	}

	/** True when `root` opened `pane`, directly or through other panes. */
	reaches(pane: string, root: string): boolean {
		const seen = new Set<string>();
		let current = this.entries.get(pane)?.opener;
		while (current !== undefined && !seen.has(current)) {
			if (current === root) return true;
			seen.add(current);
			current = this.entries.get(current)?.opener;
		}
		return false;
	}

	findNamed(
		opener: string,
		name: string,
		isLive: (pane: string) => boolean,
	): string | undefined {
		for (const [child, entry] of this.entries) {
			if (entry.opener === opener && entry.name === name && isLive(child)) {
				return child;
			}
		}
		return undefined;
	}

	get lastOrder(): number {
		return this.recorded;
	}

	get size(): number {
		return this.entries.size;
	}
}

/** What the session needs from the live panes. */
export interface TabChildPort {
	info: (paneId: string) => { url: string; title: string } | null;
	/** Attach the pane's debugger. False when another CDP session holds it. */
	attach: (paneId: string) => boolean;
	detach: (paneId: string) => void;
	/** Open a new tab next to the endpoint's pane; resolves its pane id once it registered. */
	open: (url: string, background: boolean) => Promise<string>;
	/** Resolves once the pane really closed. */
	close: (paneId: string) => Promise<void>;
}

type ChildState = "detached" | "attached" | "busy";

interface Child {
	paneId: string;
	ids: ShimIds;
	openerTargetId?: string;
	closable: boolean;
	state: ChildState;
}

export type TabCommandResult =
	| { result: Record<string, unknown> }
	| { error: string };

type CdpEvent = Record<string, unknown>;

const TARGETED_METHODS = new Set([
	"Target.attachToTarget",
	"Target.closeTarget",
	"Target.getTargetInfo",
]);

interface TargetParams {
	targetId?: unknown;
	sessionId?: unknown;
	url?: unknown;
	background?: unknown;
	autoAttach?: unknown;
	discover?: unknown;
}

/**
 * The `Target.*` side of one CDP session with tabs on. The endpoint's own pane
 * keeps the single-pane emulation of `cdp-target-shim`; each child pane is a
 * further `page` target in the same browser context.
 */
export class TabTargetSession {
	rootSessionId: string | null = null;
	private rootAutoAttachEmitted = false;
	private autoAttach = false;
	private discover = false;
	private children = new Map<string, Child>();
	private bySession = new Map<string, string>();

	constructor(
		private root: { ids: ShimIds; info: () => { url: string; title: string } },
		private port: TabChildPort,
		private emit: (event: CdpEvent) => void,
	) {}

	has(paneId: string): boolean {
		return this.children.has(paneId);
	}

	/** The child pane a client sessionId belongs to, if it is an attached child. */
	childForSession(sessionId: string | undefined): string | undefined {
		return sessionId ? this.bySession.get(sessionId) : undefined;
	}

	add(
		paneId: string,
		{ openerPaneId, closable }: { openerPaneId?: string; closable: boolean },
	): void {
		if (this.children.has(paneId)) return;
		const child: Child = {
			paneId,
			ids: shimIds(paneId),
			openerTargetId: openerPaneId ? shimIds(openerPaneId).targetId : undefined,
			closable,
			state: "detached",
		};
		this.children.set(paneId, child);
		if (this.discover) {
			this.emit({
				method: "Target.targetCreated",
				params: { targetInfo: this.info(child) },
			});
		}
		if (this.autoAttach) this.attach(child);
	}

	remove(paneId: string): void {
		const child = this.children.get(paneId);
		if (!child) return;
		this.detach(child);
		this.children.delete(paneId);
		if (this.discover) {
			this.emit({
				method: "Target.targetDestroyed",
				params: { targetId: child.ids.targetId },
			});
		}
	}

	/** The child's debugger detached on its own (DevTools opened, renderer gone). */
	childDetached(paneId: string): void {
		const child = this.children.get(paneId);
		if (child?.state !== "attached") return;
		this.forgetSession(child);
	}

	changed(paneId: string): void {
		const child = this.children.get(paneId);
		if (!child || !this.discover) return;
		this.emit({
			method: "Target.targetInfoChanged",
			params: { targetInfo: this.info(child) },
		});
	}

	/** The client went away: let go of every child debugger, close nothing. */
	dispose(): void {
		for (const child of this.children.values()) {
			if (child.state === "attached") this.port.detach(child.paneId);
		}
		this.children.clear();
		this.bySession.clear();
	}

	async handle(
		method: string,
		params: unknown,
		sessionId: string | undefined,
	): Promise<TabCommandResult> {
		const p = (params ?? {}) as TargetParams;
		const sessionChild = this.childForSession(sessionId);
		if (sessionChild) {
			const child = this.children.get(sessionChild);
			if (child && method === "Target.getTargetInfo") {
				return { result: { targetInfo: this.info(child) } };
			}
			return { result: {} };
		}
		const browserLevel = sessionId === undefined;
		const target =
			typeof p.targetId === "string" ? this.byTarget(p.targetId) : undefined;
		if (
			TARGETED_METHODS.has(method) &&
			typeof p.targetId === "string" &&
			!target &&
			p.targetId !== this.root.ids.targetId
		) {
			return { error: "No target with given id found" };
		}

		switch (method) {
			case "Target.getTargets": {
				const rootResult = this.rootCommand(method, params);
				const rootInfos = (rootResult.targetInfos as unknown[]) ?? [];
				return {
					result: {
						targetInfos: [
							...rootInfos,
							...[...this.children.values()].map((c) => this.info(c)),
						],
					},
				};
			}
			case "Target.getTargetInfo":
				if (target) return { result: { targetInfo: this.info(target) } };
				break;
			case "Target.attachToTarget":
				if (target) {
					return this.attach(target)
						? { result: { sessionId: target.ids.sessionId } }
						: { error: "Target is in use by another CDP session" };
				}
				break;
			case "Target.createTarget":
				return this.createTarget(p);
			case "Target.setAutoAttach": {
				const rootResult = this.rootCommand(method, params);
				if (!browserLevel) return { result: rootResult };
				this.autoAttach = p.autoAttach === true;
				for (const child of this.children.values()) {
					if (this.autoAttach) this.attach(child);
					else this.detach(child);
				}
				return { result: rootResult };
			}
			case "Target.setDiscoverTargets":
				if (!browserLevel) break;
				if (p.discover === true && !this.discover) {
					this.discover = true;
					const rootInfo = this.rootCommand(
						"Target.getTargetInfo",
						{},
					).targetInfo;
					this.emit({
						method: "Target.targetCreated",
						params: { targetInfo: rootInfo },
					});
					for (const child of this.children.values()) {
						this.emit({
							method: "Target.targetCreated",
							params: { targetInfo: this.info(child) },
						});
					}
				} else if (p.discover !== true) {
					this.discover = false;
				}
				return { result: {} };
			case "Target.detachFromTarget": {
				const bySession =
					typeof p.sessionId === "string"
						? this.bySession.get(p.sessionId)
						: undefined;
				const child =
					target ?? (bySession ? this.children.get(bySession) : undefined);
				if (child) {
					this.detach(child);
					return { result: {} };
				}
				break;
			}
			case "Target.closeTarget":
				// A refused close still detaches the target: a client such as
				// Playwright ignores the error and waits for the detach.
				if (p.targetId === this.root.ids.targetId) {
					this.rootCommand("Target.detachFromTarget", {});
					return {
						error:
							"Organon does not close the pane this CDP endpoint belongs to",
					};
				}
				if (target) {
					if (!target.closable) {
						this.detach(target);
						return {
							error:
								"Organon does not close a tab that was open before this CDP session",
						};
					}
					try {
						await this.port.close(target.paneId);
					} catch (err) {
						return { error: err instanceof Error ? err.message : String(err) };
					}
					return { result: { success: true } };
				}
				break;
		}
		return { result: this.rootCommand(method, params) };
	}

	private async createTarget(p: TargetParams): Promise<TabCommandResult> {
		const url =
			typeof p.url === "string" && p.url !== "" ? p.url : "about:blank";
		let paneId: string;
		try {
			paneId = await this.port.open(url, p.background === true);
		} catch (err) {
			return { error: err instanceof Error ? err.message : String(err) };
		}
		const child = this.children.get(paneId);
		if (!child) return { error: "The new tab did not join this CDP session" };
		return { result: { targetId: child.ids.targetId } };
	}

	/** The endpoint pane's own target, through the single-pane shim. */
	private rootCommand(
		method: string,
		params: unknown,
	): Record<string, unknown> {
		const { url, title } = this.root.info();
		const res = handleTargetCommand(method, params, {
			ids: this.root.ids,
			url,
			title,
			flatSessionId: this.rootSessionId,
			autoAttachEmitted: this.rootAutoAttachEmitted,
		});
		if (!res) return {};
		this.rootSessionId = res.flatSessionId;
		this.rootAutoAttachEmitted = res.autoAttachEmitted;
		for (const event of res.events) this.emit(event);
		return res.result;
	}

	private byTarget(targetId: string): Child | undefined {
		for (const child of this.children.values()) {
			if (child.ids.targetId === targetId) return child;
		}
		return undefined;
	}

	private attach(child: Child): boolean {
		if (child.state === "attached") return true;
		if (!this.port.attach(child.paneId)) {
			child.state = "busy";
			return false;
		}
		child.state = "attached";
		this.bySession.set(child.ids.sessionId, child.paneId);
		this.emit({
			method: "Target.attachedToTarget",
			params: {
				sessionId: child.ids.sessionId,
				targetInfo: this.info(child),
				waitingForDebugger: false,
			},
		});
		return true;
	}

	private detach(child: Child): void {
		if (child.state === "busy") child.state = "detached";
		if (child.state !== "attached") return;
		this.port.detach(child.paneId);
		this.forgetSession(child);
	}

	private forgetSession(child: Child): void {
		this.bySession.delete(child.ids.sessionId);
		child.state = "detached";
		this.emit({
			method: "Target.detachedFromTarget",
			params: { sessionId: child.ids.sessionId, targetId: child.ids.targetId },
		});
	}

	private info(child: Child) {
		const { url, title } = this.port.info(child.paneId) ?? {
			url: "",
			title: "",
		};
		return {
			targetId: child.ids.targetId,
			type: "page",
			title,
			url,
			// A busy child is listed as attached so the client sees it exists.
			attached: child.state !== "detached",
			canAccessOpener: false,
			...(child.openerTargetId ? { openerId: child.openerTargetId } : {}),
			browserContextId: this.root.ids.browserContextId,
		};
	}
}
