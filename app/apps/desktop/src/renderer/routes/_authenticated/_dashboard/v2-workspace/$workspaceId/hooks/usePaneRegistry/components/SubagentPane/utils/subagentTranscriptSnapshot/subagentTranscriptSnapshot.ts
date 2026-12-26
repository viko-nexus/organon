import {
	emptySnapshot,
	reduceMany,
	type SessionSnapshot,
} from "@organon/chat/core";
import type {
	DurableEnvelope,
	DurableEvent,
	ToolCall,
} from "@organon/chat/protocol";
import type { AppRouter } from "@organon/host-service";
import type { inferRouterOutputs } from "@trpc/server";

export type SubagentTranscriptEntry = NonNullable<
	NonNullable<
		inferRouterOutputs<AppRouter>["terminalAgents"]["subagentTranscript"]
	>["transcript"]
>["entries"][number];

/** Raw tool output as a markdown code block, so its line breaks and symbols show as they came. */
function asCodeBlock(text: string): string {
	const longestRun = Math.max(
		0,
		...(text.match(/`+/g) ?? []).map((run) => run.length),
	);
	const fence = "`".repeat(Math.max(3, longestRun + 1));
	return `${fence}\n${text}\n${fence}`;
}

/**
 * A subagent's transcript as a chat snapshot, so the chat's own transcript can draw it. Each
 * prompt starts a turn. A tool result joins its call only when both carry the same `callId`;
 * a result without a call to join shows on its own, titled `resultTitle`.
 */
export function subagentTranscriptSnapshot(
	entries: readonly SubagentTranscriptEntry[],
	{ running, resultTitle }: { running: boolean; resultTitle: string },
): SessionSnapshot {
	const events: DurableEvent[] = [];
	const calls = new Map<string, ToolCall>();
	let turn = 0;
	let turnStart = 0;
	// A record without a time takes the one before it, or the first one known.
	let lastAt =
		entries.find((entry) => entry.timestamp !== undefined)?.timestamp ?? 0;
	const endTurn = (at: number, last: boolean) => {
		if (turn === 0) return;
		events.push({
			type: "turn",
			turn: {
				id: `turn-${turn}`,
				status: last && running ? "running" : "completed",
				startedAtMs: turnStart,
				...(last && running ? {} : { completedAtMs: at }),
			},
		});
	};
	entries.forEach((entry, index) => {
		const at = entry.timestamp ?? lastAt;
		lastAt = at;
		const id = `${index}:${entry.id}`;
		if (entry.kind === "user" || turn === 0) {
			endTurn(at, false);
			turn += 1;
			turnStart = at;
		}
		const item = (() => {
			switch (entry.kind) {
				case "user":
					return {
						id,
						kind: "user_message" as const,
						startedAtMs: at,
						content: [{ type: "text" as const, text: entry.text }],
					};
				case "assistant":
					return {
						id,
						kind: "agent_message" as const,
						startedAtMs: at,
						text: entry.text,
					};
				case "thinking":
					return {
						id,
						kind: "reasoning" as const,
						startedAtMs: at,
						text: entry.text,
					};
				case "tool_call": {
					const call: ToolCall = {
						id,
						kind: "tool_call",
						startedAtMs: at,
						title: entry.text || (entry.toolName ?? ""),
						toolKind: "other",
						toolName: entry.toolName ?? "",
						// A call the subagent is still running waits for its result.
						status: running && entry.callId ? "running" : "completed",
						content: [],
					};
					if (entry.callId) calls.set(entry.callId, call);
					return call;
				}
				case "tool_result": {
					const call = entry.callId ? calls.get(entry.callId) : undefined;
					// A blank output has no body, so its row opens nothing, as a call without one.
					const content = entry.text.trim()
						? [{ type: "text" as const, text: asCodeBlock(entry.text) }]
						: [];
					const status = entry.isError
						? ("failed" as const)
						: ("completed" as const);
					if (call) {
						if (entry.callId) calls.delete(entry.callId);
						// The call's event is not reduced yet, so its item still takes the result.
						call.status = status;
						call.content = content;
						call.completedAtMs = at;
						return null;
					}
					return {
						id,
						kind: "tool_call" as const,
						startedAtMs: at,
						title: resultTitle,
						toolKind: "other" as const,
						toolName: "",
						status,
						content,
					};
				}
				default:
					return null;
			}
		})();
		if (item) events.push({ type: "item", turnId: `turn-${turn}`, item });
	});
	endTurn(lastAt, true);
	const envelopes = events.map(
		(event, seq): DurableEnvelope => ({
			v: 1,
			sessionId: "subagent",
			ts: seq,
			cursor: { epoch: "subagent", seq: seq + 1 },
			event,
		}),
	);
	return reduceMany(emptySnapshot(), envelopes);
}
