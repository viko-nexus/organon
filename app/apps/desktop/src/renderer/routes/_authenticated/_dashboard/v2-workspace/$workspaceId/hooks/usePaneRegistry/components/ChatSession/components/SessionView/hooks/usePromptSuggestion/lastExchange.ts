import { type SessionSnapshot, userMessageText } from "@organon/chat/core";

export interface ChatExchange {
	/** The agent reply's id: one suggestion per reply. */
	key: string;
	/** The turn the reply belongs to. */
	turnId: string;
	/** When the reply started, by the host's clock. */
	startedAtMs: number;
	userMessage: string;
	agentMessage: string;
}

/**
 * The last thing the user said and the agent's last reply after it, from the
 * main chat only (no subagent or parent-agent messages). Null while the last
 * user message has no reply yet.
 */
export function lastExchange(
	items: SessionSnapshot["items"],
): ChatExchange | null {
	let agent: {
		id: string;
		text: string;
		turnId: string;
		startedAtMs: number;
	} | null = null;
	let user: string | null = null;
	for (const { item, turnId } of items.values()) {
		const raw = item as {
			id: string;
			kind: string;
			parentItemId?: string;
			from?: string;
			text?: string;
			startedAtMs?: number;
		};
		if (raw.parentItemId) continue;
		if (raw.kind === "user_message" && raw.from !== "parent") {
			user = userMessageText(item as Parameters<typeof userMessageText>[0]);
			agent = null;
		} else if (raw.kind === "agent_message" && raw.text?.trim()) {
			agent = {
				id: raw.id,
				text: raw.text,
				turnId,
				startedAtMs: raw.startedAtMs ?? 0,
			};
		}
	}
	if (!agent || user === null) return null;
	return {
		key: agent.id,
		turnId: agent.turnId,
		startedAtMs: agent.startedAtMs,
		userMessage: user,
		agentMessage: agent.text,
	};
}
