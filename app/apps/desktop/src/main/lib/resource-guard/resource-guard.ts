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

/** A paused process, kept on disk so a later launch can resume it. */
export interface PausedRecord {
	pid: number;
	/** Start time and name, so a reused pid is never signalled. */
	identity: string;
}

export interface ResourceGuardDeps {
	enabled: () => boolean;
	/** Null where the platform gives no pressure level. */
	readLevel: () => Promise<PressureLevel | null>;
	readProcesses: () => Promise<GuardProcess[]>;
	/** Null when the process is gone. */
	identify: (pid: number) => Promise<string | null>;
	signal: (pid: number, signal: GuardSignal) => void;
	loadPaused: () => PausedRecord[];
	savePaused: (records: PausedRecord[]) => void;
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
	const identities = new Map<number, string>();
	let timer: ReturnType<typeof setInterval> | null = null;
	let checking = false;
	let stopped = false;

	const view = (): ResourceGuardView => ({
		enabled: deps.enabled(),
		level: state?.level ?? null,
		paused: state?.paused ?? [],
	});
	const publish = () => deps.onState(view());
	const save = () =>
		deps.savePaused(
			[...identities].map(([pid, identity]) => ({ pid, identity })),
		);

	const forget = (pid: number) => {
		identities.delete(pid);
		if (state) state = forgetProcess(state, pid);
	};

	/** Signals `pid` only while it is still the process that was paused. */
	const signalSame = async (pid: number, signal: GuardSignal) => {
		const expected = identities.get(pid);
		if (expected === undefined || (await deps.identify(pid)) !== expected) {
			return false;
		}
		deps.signal(pid, signal);
		return true;
	};

	const resumeAll = async () => {
		for (const pid of [...identities.keys()]) {
			await signalSame(pid, "SIGCONT");
			identities.delete(pid);
		}
		save();
	};

	const letGo = async () => {
		if (!state) return;
		const holding = state.holding;
		await resumeAll();
		if (holding) deps.releaseAutomations();
		state = undefined;
	};

	const dropGone = async () => {
		for (const [pid, identity] of [...identities]) {
			if ((await deps.identify(pid)) !== identity) forget(pid);
		}
	};

	const apply = async (actions: GuardAction[]) => {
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
				case "pause": {
					const { pid } = action.process;
					const identity = await deps.identify(pid);
					if (!identity) {
						forget(pid);
						break;
					}
					identities.set(pid, identity);
					save();
					deps.signal(pid, "SIGSTOP");
					deps.notify(action);
					break;
				}
				case "resume":
					await resumeAll();
					break;
				case "pressure":
				case "recovered":
					deps.notify(action);
					break;
			}
		}
	};

	const check = async (): Promise<void> => {
		if (checking || stopped) return;
		checking = true;
		try {
			if (!deps.enabled()) {
				if (state) {
					await letGo();
					publish();
				}
				return;
			}
			const level = await deps.readLevel();
			if (!level) return;
			const processes = level === "normal" ? [] : await deps.readProcesses();
			await dropGone();
			if (!deps.enabled() || stopped) return;
			const step = guardStep(state, { at: now(), level, processes });
			state = step.state;
			await apply(step.actions);
			if (step.actions.length > 0 || level !== "normal") publish();
		} finally {
			checking = false;
		}
	};

	return {
		check,
		view,
		/** Resumes what an earlier run paused and did not get to resume. */
		async recover(): Promise<void> {
			for (const record of deps.loadPaused()) {
				if ((await deps.identify(record.pid)) === record.identity) {
					deps.signal(record.pid, "SIGCONT");
				}
			}
			deps.savePaused([]);
		},
		start(intervalMs: number): void {
			if (timer) return;
			stopped = false;
			timer = setInterval(() => {
				void check().catch((error: unknown) => {
					console.warn("[resource-guard] check failed:", error);
				});
			}, intervalMs);
			timer.unref?.();
		},
		async stop(): Promise<void> {
			stopped = true;
			if (timer) clearInterval(timer);
			timer = null;
			await letGo();
		},
		/** The owner resumed a paused process; it is not paused again for a while. */
		async resumeProcess(pid: number): Promise<boolean> {
			if (!state?.paused.some((process) => process.pid === pid)) return false;
			const done = await signalSame(pid, "SIGCONT");
			identities.delete(pid);
			save();
			state = done
				? spareProcess(state, pid, now())
				: forgetProcess(state, pid);
			publish();
			return done;
		},
		/** The owner stopped a paused process. */
		async stopProcess(pid: number): Promise<boolean> {
			if (!state?.paused.some((process) => process.pid === pid)) return false;
			const done = await signalSame(pid, "SIGTERM");
			if (done) deps.signal(pid, "SIGCONT");
			forget(pid);
			save();
			publish();
			return done;
		},
	};
}

export type ResourceGuard = ReturnType<typeof createResourceGuard>;
