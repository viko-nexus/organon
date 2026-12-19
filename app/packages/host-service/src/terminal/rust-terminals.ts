import type { FrontDoorConfig } from "../chat-v3";
import type { TerminalAgentBinding } from "../terminal-agents";
import type { TerminalSessionError } from "./terminal";

/**
 * The Rust host's terminal layer, for this process's own callers while the
 * Rust host runs terminals (phase 13, 6-4d-4b-2). Each call answers what the
 * function of the same name here returns.
 */
export interface RustTerminals {
	create(input: {
		terminalId: string;
		workspaceId: string;
		initialCommand?: string;
		cwd?: string;
		colors?: unknown;
		themeType?: string;
		listed?: boolean;
	}): Promise<{ terminalId: string; status: "active" } | TerminalSessionError>;
	/** `runTeardown`'s hidden session, run to its end or killed at `timeoutMs`. */
	run(input: {
		terminalId: string;
		workspaceId: string;
		initialCommand: string;
		cwd?: string;
		timeoutMs: number;
	}): Promise<
		| {
				exitCode: number | null;
				signal: number | null;
				timedOut: boolean;
				output: string;
		  }
		| TerminalSessionError
	>;
	dispose(terminalId: string): Promise<void>;
	disposeAndWait(terminalId: string): Promise<{
		terminalId: string;
		daemonCloseAttempted: boolean;
		daemonCloseSucceeded: boolean;
	}>;
	disposeWorkspace(
		workspaceId: string,
	): Promise<{ terminated: number; failed: number }>;
	list(input: {
		workspaceId?: string;
		includeExited?: boolean;
	}): Promise<Array<Record<string, unknown> & { terminalId: string }>>;
	alive(terminalId: string, workspaceId: string): Promise<boolean>;
	sendAgent(input: {
		terminalId: string;
		workspaceId: string;
		text: string;
		submit: boolean;
		expectedAgent?: TerminalAgentBinding;
	}): Promise<{ success: true } | TerminalSessionError>;
	recordEvent(input: {
		terminalId: string;
		workspaceId: string;
		eventType: string;
		agentId?: string;
		agentSessionId?: string;
		definitionId?: string;
		launchId?: string;
		account?: unknown;
		occurredAt: number;
		chatSessionId?: string;
	}): Promise<void>;
	updateChat(
		terminalId: string,
		patch: {
			account?: unknown;
			backgroundTasks?: unknown[];
			queuedPrompts?: number;
		},
	): Promise<void>;
	endChat(terminalId: string): Promise<void>;
	markDisposed(terminalId: string): Promise<void>;
	markExited(terminalId: string): Promise<void>;
	findActive(
		workspaceId: string,
		agentId: string,
		definitionId?: string,
	): Promise<TerminalAgentBinding | undefined>;
	portsUpsert(
		terminalId: string,
		workspaceId: string,
		pid: number | null,
	): Promise<void>;
	portsUnregister(terminalId: string): Promise<void>;
	portsHint(terminalId: string, text: string): Promise<void>;
	portsChat(terminalId: string, chat: boolean): Promise<void>;
	invalidateLabels(workspaceId?: string): Promise<void>;
}

// biome-ignore lint/suspicious/noExplicitAny: each action answers its own shape
type Answer = any;

const CALL_LIMIT_MS = 60_000;
/** A write is a quick store or scanner update. */
const WRITE_LIMIT_MS = 5_000;
/** How long a call waits for the writes made before it. */
const WRITES_WAIT_MS = 5_000;
/** `run` waits for its command, which the Rust host kills at `timeoutMs`. */
const RUN_HEADROOM_MS = 15_000;

let active: RustTerminals | null = null;

/** Hands this process's terminal callers to the Rust host's layer, or back with null. */
export function useRustTerminals(terminals: RustTerminals | null): void {
	active = terminals;
}

/** The Rust host's terminal layer when it runs this host's terminals. */
export function rustTerminals(): RustTerminals | null {
	return active;
}

export function createRustTerminals(
	{ endpoint, secret }: FrontDoorConfig,
	fetchImpl: typeof fetch = fetch,
): RustTerminals {
	// The store's and the scanner's writes go one after another, in the order
	// they were made, and every other call goes after the writes made before it:
	// a binding marked disposed must be so before its terminal is killed.
	let writes: Promise<unknown> = Promise.resolve();
	const call = async (
		action: string,
		input: object,
		limitMs = CALL_LIMIT_MS,
	): Promise<Answer> => {
		// Bounded: a stuck Rust host must not hold every later call behind its writes.
		await Promise.race([
			writes.catch(() => undefined),
			new Promise((resolve) => setTimeout(resolve, WRITES_WAIT_MS).unref?.()),
		]);
		return send(action, input, limitMs);
	};
	const send = async (
		action: string,
		input: object,
		limitMs: number,
	): Promise<Answer> => {
		const response = await fetchImpl(`${endpoint}/next/terminals/${action}`, {
			method: "POST",
			headers: {
				authorization: `Bearer ${secret}`,
				"content-type": "application/json",
			},
			body: JSON.stringify(input),
			signal: AbortSignal.timeout(limitMs),
		});
		if (!response.ok) {
			throw new Error(
				`The Rust host answered ${response.status} to terminal ${action}`,
			);
		}
		return response.json();
	};
	// A store failure comes back as a value; the store here throws it.
	const failed = (action: string, answer: unknown) => {
		if (answer && typeof answer === "object" && "kind" in answer) {
			throw new Error(
				`Terminal ${action} failed: ${(answer as { error?: string }).error}`,
			);
		}
		return answer;
	};
	const done = async (action: string, input: object): Promise<Answer> =>
		failed(action, await call(action, input));
	const write = (action: string, input: object): Promise<void> => {
		const sent = writes
			.catch(() => undefined)
			.then(() => send(action, input, WRITE_LIMIT_MS))
			.then((answer) => {
				failed(action, answer);
			});
		writes = sent;
		return sent;
	};
	return {
		create: (input) => call("create", input),
		run: (input) => call("run", input, input.timeoutMs + RUN_HEADROOM_MS),
		dispose: async (terminalId) => {
			await done("dispose", { terminalId });
		},
		disposeAndWait: (terminalId) => call("disposeAndWait", { terminalId }),
		disposeWorkspace: (workspaceId) =>
			call("disposeWorkspace", { workspaceId }),
		list: (input) => call("list", input),
		alive: async (terminalId, workspaceId) =>
			(await call("alive", { terminalId, workspaceId })).alive === true,
		sendAgent: (input) => call("sendAgent", input),
		recordEvent: (input) => write("recordEvent", input),
		updateChat: (terminalId, patch) =>
			write("updateChat", { terminalId, ...patch }),
		endChat: (terminalId) => write("endChat", { terminalId }),
		markDisposed: (terminalId) => write("markDisposed", { terminalId }),
		markExited: (terminalId) => write("markExited", { terminalId }),
		findActive: async (workspaceId, agentId, definitionId) =>
			(await done("findActive", { workspaceId, agentId, definitionId }))
				.binding ?? undefined,
		portsUpsert: (terminalId, workspaceId, pid) =>
			write("portsUpsert", { terminalId, workspaceId, pid }),
		portsUnregister: (terminalId) => write("portsUnregister", { terminalId }),
		portsHint: (terminalId, text) => write("portsHint", { terminalId, text }),
		portsChat: (terminalId, chat) => write("portsChat", { terminalId, chat }),
		invalidateLabels: (workspaceId) =>
			write("invalidateLabels", { workspaceId }),
	};
}
