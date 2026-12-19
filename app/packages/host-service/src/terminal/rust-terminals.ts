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

const CALL_LIMIT_MS = 60_000;

export function createRustTerminals(
	{ endpoint, secret }: FrontDoorConfig,
	fetchImpl: typeof fetch = fetch,
): RustTerminals {
	// biome-ignore lint/suspicious/noExplicitAny: each action answers its own shape
	const call = async (action: string, input: object): Promise<any> => {
		const response = await fetchImpl(`${endpoint}/next/terminals/${action}`, {
			method: "POST",
			headers: {
				authorization: `Bearer ${secret}`,
				"content-type": "application/json",
			},
			body: JSON.stringify(input),
			signal: AbortSignal.timeout(CALL_LIMIT_MS),
		});
		if (!response.ok) {
			throw new Error(
				`The Rust host answered ${response.status} to terminal ${action}`,
			);
		}
		return response.json();
	};
	// A store failure comes back as a value; the store here throws it.
	const done = async (action: string, input: object) => {
		const answer = await call(action, input);
		if (answer && typeof answer === "object" && "kind" in answer) {
			throw new Error(`Terminal ${action} failed: ${answer.error}`);
		}
		return answer;
	};
	return {
		create: (input) => call("create", input),
		dispose: (terminalId) => done("dispose", { terminalId }),
		disposeAndWait: (terminalId) => call("disposeAndWait", { terminalId }),
		disposeWorkspace: (workspaceId) =>
			call("disposeWorkspace", { workspaceId }),
		list: (input) => call("list", input),
		alive: async (terminalId, workspaceId) =>
			(await call("alive", { terminalId, workspaceId })).alive === true,
		sendAgent: (input) => call("sendAgent", input),
		recordEvent: (input) => done("recordEvent", input),
		updateChat: (terminalId, patch) =>
			done("updateChat", { terminalId, ...patch }),
		endChat: (terminalId) => done("endChat", { terminalId }),
		markDisposed: (terminalId) => done("markDisposed", { terminalId }),
		markExited: (terminalId) => done("markExited", { terminalId }),
		findActive: async (workspaceId, agentId, definitionId) =>
			(await done("findActive", { workspaceId, agentId, definitionId }))
				.binding ?? undefined,
		portsUpsert: (terminalId, workspaceId, pid) =>
			done("portsUpsert", { terminalId, workspaceId, pid }),
		portsUnregister: (terminalId) => done("portsUnregister", { terminalId }),
		portsHint: (terminalId, text) => done("portsHint", { terminalId, text }),
		portsChat: (terminalId, chat) => done("portsChat", { terminalId, chat }),
		invalidateLabels: (workspaceId) =>
			done("invalidateLabels", { workspaceId }),
	};
}
