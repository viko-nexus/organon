import { describe, expect, it } from "bun:test";
import { emptySnapshot, type SessionSnapshot } from "@organon/chat/core";
import { earlierChatMessages } from "./earlierChatMessages";

function snapshotOf(items: Array<Record<string, unknown>>): SessionSnapshot {
	return {
		...emptySnapshot(),
		items: new Map(items.map((item) => [item.id as string, { item } as never])),
	};
}

describe("earlierChatMessages", () => {
	it("lists the user and agent messages in order, without tool calls", () => {
		const snapshot = snapshotOf([
			{ id: "a2", kind: "agent_message", startedAtMs: 3, text: "Done." },
			{
				id: "u1",
				kind: "user_message",
				startedAtMs: 1,
				content: [{ type: "text", text: "Fix the login" }],
			},
			{ id: "t1", kind: "tool_call", startedAtMs: 2, title: "Edit" },
			{
				id: "u2",
				kind: "user_message",
				startedAtMs: 4,
				content: [{ type: "text", text: "   " }],
			},
			{
				id: "u3",
				kind: "user_message",
				startedAtMs: 5,
				queued: true,
				content: [{ type: "text", text: "never sent here" }],
			},
		]);
		expect(earlierChatMessages(snapshot)).toEqual([
			{ id: "u1", role: "user", text: "Fix the login" },
			{ id: "a2", role: "agent", text: "Done." },
		]);
	});
});
