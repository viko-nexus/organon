// Types only: host-service no longer runs (phase 13 R6). The Rust host serves
// terminals; the routers that call these keep their types from here.

import type { TerminalColors } from "@organon/shared/terminal-colors";
import type { HostDb } from "../db/index.ts";
import type { EventBus } from "../events/index.ts";
import type { TerminalAgentStore } from "../terminal-agents/store.ts";
import type { TerminalAgentBinding } from "../terminal-agents/types.ts";
import { notServed } from "./not-served.ts";

interface PtyDataDisposer {
	dispose(): void;
}

interface TerminalSession {
	terminalId: string;
	pty: {
		onData(cb: (data: string) => void): PtyDataDisposer;
		onExit(
			cb: (info: { exitCode: number; signal: number }) => void,
		): PtyDataDisposer;
		kill(signal?: NodeJS.Signals): Promise<void>;
	};
}

export interface TerminalSessionSummary {
	terminalId: string;
	workspaceId: string;
	createdAt: number;
	exited: boolean;
	exitCode: number;
	attached: boolean;
	title: string | null;
	customTitle: string | null;
}

export type TerminalSessionErrorKind =
	| "SESSION_NOT_FOUND"
	| "SESSION_WRONG_WORKSPACE"
	| "SESSION_EXITED"
	| "SESSION_NOT_ACTIVE"
	| "WORKSPACE_NOT_FOUND"
	| "WORKTREE_GONE"
	| "WORKTREE_INACCESSIBLE"
	| "DAEMON_UNAVAILABLE"
	| "TERMINAL_START_FAILED"
	| "CHAT_NEEDS_SUBMITTED_TEXT";

export type TerminalSessionError = {
	inputStaged?: true;
	kind: TerminalSessionErrorKind;
	error: string;
	transient?: boolean;
};

export interface TerminalSnapshot {
	cols: number;
	rows: number;
	/** Plain text of the emulator buffer (alt-screen for TUI agents). */
	text: string;
}

export interface TerminalTranscript {
	text: string;
	source: "harness" | "stream" | "screen";
	streamBytes: number;
}

export interface DisposeSessionResult {
	terminalId: string;
	daemonCloseAttempted: boolean;
	daemonCloseSucceeded: boolean;
}

interface SessionMessageInput {
	terminalId: string;
	workspaceId: string;
	text: string;
	submit: boolean;
	db: HostDb;
	eventBus?: EventBus;
	signal?: AbortSignal;
}

interface CreateTerminalSessionOptions {
	terminalId: string;
	workspaceId: string;
	themeType?: "dark" | "light";
	colors?: TerminalColors;
	db: HostDb;
	eventBus?: EventBus;
	initialCommand?: string;
	cwd?: string;
	listed?: boolean;
	cols?: number;
	rows?: number;
	adoptOnly?: boolean;
	restoredNotice?: boolean;
}

export const parseThemeType: (
	value: string | null | undefined,
) => "dark" | "light" | undefined = notServed;
export const sessionHasRunningProcess: (
	terminalId: string,
	workspaceId: string,
) => boolean = notServed;
export const listTerminalSessionsAsync: (options?: {
	workspaceId?: string;
	includeExited?: boolean;
}) => Promise<TerminalSessionSummary[]> = notServed;
export const listLiveTerminalSessions: (
	db: HostDb,
	options?: { workspaceId?: string },
) => Promise<TerminalSessionSummary[]> = notServed;
export const writeInputToSession: (input: {
	terminalId: string;
	workspaceId: string;
	data: string;
}) => { success: true } | TerminalSessionError = notServed;
export const writeFramedInputToSession: (
	input: SessionMessageInput,
) => Promise<TerminalSessionError | { success: true }> = notServed;
export const sendAgentMessage: (
	input: SessionMessageInput & {
		terminalAgentStore: Pick<TerminalAgentStore, "get">;
		expectedAgent?: TerminalAgentBinding;
		acquireDelivery?: () => Promise<{ isValid: () => boolean } | null>;
	},
) => Promise<{ success: true } | TerminalSessionError> = notServed;
export const snapshotSession: (input: {
	terminalId: string;
	workspaceId: string;
	maxLines?: number;
	db: HostDb;
	eventBus?: EventBus;
}) => Promise<({ success: true } & TerminalSnapshot) | TerminalSessionError> =
	notServed;
export const transcriptSession: (input: {
	terminalId: string;
	workspaceId: string;
	maxChars?: number;
	db: HostDb;
	eventBus?: EventBus;
}) => Promise<({ success: true } & TerminalTranscript) | TerminalSessionError> =
	notServed;
export const renameTerminalSession: (input: {
	terminalId: string;
	customTitle: string | null;
	db: HostDb;
}) => void = notServed;
export const disposeSession: (terminalId: string, db: HostDb) => void =
	notServed;
export const disposeSessionAndWait: (
	terminalId: string,
	db: HostDb,
) => Promise<DisposeSessionResult> = notServed;
export const disposeSessionsByWorkspaceId: (
	workspaceId: string,
	db: HostDb,
) => Promise<{ terminated: number; failed: number }> = notServed;
export const disposeSessionsByWorktreePath: (
	worktreePath: string,
	db: HostDb,
) => Promise<{ terminated: number; failed: number }> = notServed;
export const getPendingTerminalWorkspaceId: (
	terminalId: string,
) => string | undefined = notServed;
export const createTerminal: (
	options: CreateTerminalSessionOptions,
) => Promise<{ terminalId: string } | TerminalSessionError> = notServed;
export const createTerminalSessionInternal: (
	options: CreateTerminalSessionOptions,
) => Promise<TerminalSession | TerminalSessionError> = notServed;
