// Types only: host-service no longer runs (phase 13 R6). The Rust host runs the
// pty daemon (D-133) and answers these calls; the router keeps their types.

import type { SessionInfo } from "@organon/pty-daemon/protocol";
import { notServed } from "../terminal/not-served.ts";

export interface DaemonHealth {
	reachable: boolean;
	/** 0 while reachable. */
	unreachableForMs: number;
}

export interface DaemonAutoUpdateFailure {
	id: string;
	reason: string;
	failedAt: number;
}

export interface DaemonUpdateStatus {
	pending: boolean;
	running: string;
	expected: string;
	autoUpdateFailure: DaemonAutoUpdateFailure | null;
}

interface DaemonSupervisor {
	getUpdateStatus(organizationId: string): DaemonUpdateStatus | null;
	getHealth(organizationId: string): DaemonHealth | null;
	listSessions(organizationId: string): Promise<SessionInfo[] | null>;
	restart(organizationId: string): Promise<{ success: true }>;
	update(
		organizationId: string,
	): Promise<
		{ ok: true; successorPid: number } | { ok: false; reason: string }
	>;
}

export const getSupervisor: () => DaemonSupervisor = notServed;
export const waitForDaemonReady: (organizationId: string) => Promise<void> =
	notServed;
