import type { OutboxEntry, SessionSnapshot } from "@organon/chat/core";

export type NewChatHandoff =
	/** `started`: the request reached the agent and has a turn. */
	| { state: "waiting"; started: boolean }
	| { state: "failed" }
	| { state: "ready"; text: string };

const pending = new Map<string, string>();

/** Kept outside the view, so a remount while the agent writes keeps the request. */
export function rememberNewChatHandoff(sessionId: string, clientId: string) {
	pending.set(sessionId, clientId);
}

export function pendingNewChatHandoff(sessionId: string): string | null {
	return pending.get(sessionId) ?? null;
}

export function forgetNewChatHandoff(sessionId: string) {
	pending.delete(sessionId);
}

/**
 * The handoff a chat wrote for its successor: the last top-level reply of
 * the turn its request (sent with `clientId`) started.
 */
export function newChatHandoff(
	snapshot: Pick<SessionSnapshot, "items" | "turns">,
	clientId: string,
	outbox: readonly OutboxEntry[] = [],
): NewChatHandoff {
	let turnId: string | null = null;
	for (const { item, turnId: id } of snapshot.items.values()) {
		if (item.kind === "user_message" && item.clientId === clientId) {
			turnId = id;
			break;
		}
	}
	const turn = turnId ? snapshot.turns.get(turnId) : undefined;
	if (!turnId || !turn) {
		const unsent = outbox.some(
			(entry) => entry.clientId === clientId && entry.state === "failed",
		);
		return unsent ? { state: "failed" } : { state: "waiting", started: false };
	}
	if (turn.status === "running") return { state: "waiting", started: true };
	if (turn.status !== "completed") return { state: "failed" };
	let last: { text: string; at: number } | null = null;
	for (const { item, turnId: id } of snapshot.items.values()) {
		if (id !== turnId || item.kind !== "agent_message" || item.parentItemId) {
			continue;
		}
		const text = typeof item.text === "string" ? item.text : "";
		if (!last || item.startedAtMs >= last.at) {
			last = { text, at: item.startedAtMs };
		}
	}
	const text = last?.text.trim();
	return text ? { state: "ready", text } : { state: "failed" };
}
