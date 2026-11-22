import type { AutomationStore } from "./automation-store";
import type { AutomationDispatcher, DispatchOutcome } from "./dispatcher";

export const SCHEDULER_INTERVAL_MS = 30_000;
/** A run this late was due while Organon was closed or the Mac slept. */
export const MISSED_AFTER_MS = 10 * 60_000;

const floorToMinute = (ms: number) => Math.floor(ms / 60_000) * 60_000;

export interface SchedulerTickResult {
	dispatched: DispatchOutcome[];
	missed: number;
}

/**
 * Fires due schedules. Each due schedule moves to its next occurrence after
 * now before its run starts, so an overlapping tick cannot start it twice and
 * a backlog collapses into one run. The run table's unique index on
 * (automation, scheduled time) is the second guard.
 */
export function createAutomationScheduler({
	store,
	dispatcher,
	now = Date.now,
	intervalMs = SCHEDULER_INTERVAL_MS,
	missedAfterMs = MISSED_AFTER_MS,
	onWake,
}: {
	store: AutomationStore;
	dispatcher: AutomationDispatcher;
	now?: () => number;
	intervalMs?: number;
	missedAfterMs?: number;
	/** Registers a callback for wake and unlock; returns its removal. */
	onWake?: (listener: () => void) => () => void;
}) {
	let running: Promise<SchedulerTickResult> | null = null;
	let timer: ReturnType<typeof setInterval> | null = null;
	let removeWake: (() => void) | null = null;
	let heldSince: number | null = null;
	let lastHold: { from: number; to: number } | null = null;

	const heldDuring = (from: number, to: number) =>
		lastHold === null
			? 0
			: Math.max(0, Math.min(to, lastHold.to) - Math.max(from, lastHold.from));

	const runTick = async (): Promise<SchedulerTickResult> => {
		const at = now();
		const result: SchedulerTickResult = { dispatched: [], missed: 0 };
		if (heldSince !== null) return result;
		const starts: Promise<DispatchOutcome>[] = [];
		for (const due of store.dueSchedules(at)) {
			store.advanceSchedule(due.triggerId, store.nextRunAfter(due.config, at));
			let automation: ReturnType<AutomationStore["get"]>;
			try {
				automation = store.get(due.automationId);
			} catch {
				continue;
			}
			const cause = {
				triggerId: due.triggerId,
				scheduledFor: new Date(floorToMinute(due.nextRunAt)),
			};
			const late = at - due.nextRunAt - heldDuring(due.nextRunAt, at);
			if (late > missedAfterMs) {
				dispatcher.recordMissed(automation, cause);
				result.missed += 1;
				continue;
			}
			starts.push(
				dispatcher.dispatch(automation, cause).catch((error: unknown) => {
					console.error("[automations] dispatch threw:", error);
					return {
						status: "dispatch_failed",
						runId: null,
						error: String(error),
						errorCode: null,
					} satisfies DispatchOutcome;
				}),
			);
		}
		result.dispatched = await Promise.all(starts);
		return result;
	};

	const tick = (): Promise<SchedulerTickResult> => {
		if (running) return running;
		running = runTick().finally(() => {
			running = null;
		});
		return running;
	};

	const safeTick = () => {
		void tick().catch((error: unknown) => {
			console.error("[automations] scheduler tick failed:", error);
		});
	};

	return {
		tick,
		start(): void {
			if (timer) return;
			timer = setInterval(safeTick, intervalMs);
			removeWake = onWake?.(safeTick) ?? null;
			safeTick();
		},
		/** Due runs wait; the time held does not make them missed. */
		hold(): void {
			heldSince ??= now();
		},
		release(): void {
			if (heldSince === null) return;
			lastHold = { from: heldSince, to: now() };
			heldSince = null;
			if (timer) safeTick();
		},
		stop(): void {
			if (timer) clearInterval(timer);
			timer = null;
			removeWake?.();
			removeWake = null;
		},
	};
}

export type AutomationScheduler = ReturnType<typeof createAutomationScheduler>;
