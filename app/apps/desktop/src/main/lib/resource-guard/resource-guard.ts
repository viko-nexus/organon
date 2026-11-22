import {
	forgetProcess,
	type GuardAction,
	type GuardProcess,
	type GuardState,
	guardStep,
	type PausedProcess,
	type PressureLevel,
	spareProcess,
} from "shared/resource-guard/policy";

export type GuardSignal = "SIGSTOP" | "SIGCONT" | "SIGTERM";

export interface ResourceGuardView {
	enabled: boolean;
	level: PressureLevel | null;
	paused: PausedProcess[];
}

export interface ResourceGuardDeps {
	enabled: () => boolean;
	/** Null where the platform gives no pressure level. */
	readLevel: () => Promise<PressureLevel | null>;
	readProcesses: () => Promise<GuardProcess[]>;
	/** False when the process is gone. */
	signal: (pid: number, signal: GuardSignal) => boolean;
	sleepMessages: () => void;
	holdAutomations: () => void;
	releaseAutomations: () => void;
	notify: (action: GuardAction) => void;
	onState: (view: ResourceGuardView) => void;
	now?: () => number;
}

/**
 * Reads memory pressure and acts on it by the rules in
 * shared/resource-guard/policy: sleeps Messages, holds automations, and
 * pauses heavy agent processes until memory is normal again.
 */
export function createResourceGuard(deps: ResourceGuardDeps) {
	const now = deps.now ?? Date.now;
	let state: GuardState | undefined;
	let timer: ReturnType<typeof setInterval> | null = null;
	let checking = false;

	const view = (): ResourceGuardView => ({
		enabled: deps.enabled(),
		level: state?.level ?? null,
		paused: state?.paused ?? [],
	});
	const publish = () => deps.onState(view());

	const letGo = () => {
		if (!state) return;
		for (const process of state.paused) deps.signal(process.pid, "SIGCONT");
		if (state.holding) deps.releaseAutomations();
		state = undefined;
	};

	const apply = (actions: GuardAction[]) => {
		for (const action of actions) {
			switch (action.kind) {
				case "sleep_messages":
					deps.sleepMessages();
					break;
				case "hold_automations":
					deps.holdAutomations();
					break;
				case "release_automations":
					deps.releaseAutomations();
					break;
				case "pause":
					if (!deps.signal(action.process.pid, "SIGSTOP")) {
						if (state) state = forgetProcess(state, action.process.pid);
						continue;
					}
					deps.notify(action);
					break;
				case "resume":
					for (const pid of action.pids) deps.signal(pid, "SIGCONT");
					break;
				case "pressure":
				case "recovered":
					deps.notify(action);
					break;
			}
		}
	};

	const check = async (): Promise<void> => {
		if (checking) return;
		checking = true;
		try {
			if (!deps.enabled()) {
				if (state) {
					letGo();
					publish();
				}
				return;
			}
			const level = await deps.readLevel();
			if (!level) return;
			const processes = level === "normal" ? [] : await deps.readProcesses();
			const step = guardStep(state, { at: now(), level, processes });
			state = step.state;
			apply(step.actions);
			if (step.actions.length > 0 || level !== "normal") publish();
		} finally {
			checking = false;
		}
	};

	return {
		check,
		view,
		start(intervalMs: number): void {
			if (timer) return;
			timer = setInterval(() => {
				void check().catch((error: unknown) => {
					console.warn("[resource-guard] check failed:", error);
				});
			}, intervalMs);
			timer.unref?.();
		},
		stopTimer(): void {
			if (timer) clearInterval(timer);
			timer = null;
			letGo();
		},
		/** The owner resumed a paused process; it is not paused again for a while. */
		resume(pid: number): boolean {
			if (!state?.paused.some((process) => process.pid === pid)) return false;
			deps.signal(pid, "SIGCONT");
			state = spareProcess(state, pid, now());
			publish();
			return true;
		},
		/** The owner stopped a paused process. */
		stop(pid: number): boolean {
			if (!state?.paused.some((process) => process.pid === pid)) return false;
			deps.signal(pid, "SIGTERM");
			deps.signal(pid, "SIGCONT");
			state = forgetProcess(state, pid);
			publish();
			return true;
		},
	};
}

export type ResourceGuard = ReturnType<typeof createResourceGuard>;
