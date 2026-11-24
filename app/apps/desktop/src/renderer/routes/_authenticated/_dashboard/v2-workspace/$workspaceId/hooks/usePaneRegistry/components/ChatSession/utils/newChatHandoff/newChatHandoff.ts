import type { SessionSnapshot } from "@organon/chat/core";

export type NewChatHandoff =
	| { state: "waiting" }
	| { state: "failed" }
	| { state: "ready"; text: string };

/**
 * The handoff a chat wrote for its successor: the last top-level reply of
 * the turn its request (sent with `clientId`) started.
 */
export function newChatHandoff(
	snapshot: Pick<SessionSnapshot, "items" | "turns">,
	clientId: string,
): NewChatHandoff {
	let turnId: string | null = null;
	for (const { item, turnId: id } of snapshot.items.values()) {
		if (item.kind === "user_message" && item.clientId === clientId) {
			turnId = id;
			break;
		}
	}
	const turn = turnId ? snapshot.turns.get(turnId) : undefined;
	if (!turnId || !turn || turn.status === "running")
		return { state: "waiting" };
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
