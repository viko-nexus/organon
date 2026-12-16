import { describe, expect, it } from "bun:test";
import type { ChatPaneData } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import { followedChatPaneData } from "./followedChatPaneData";

const chat: ChatPaneData = {
	terminalId: "t1",
	sessionId: "rust:1",
	agent: { id: "claude", sessionId: "h1" },
	chatModelId: "opus",
	chatTitle: "Fix login",
	queuedPrompts: [[{ type: "text", text: "next" }]],
};
const move = {
	from: "Claude",
	to: "Claude · work",
	reason: "usage_limit" as const,
};

describe("followedChatPaneData", () => {
	it("keeps the settings on another login of the same agent", () => {
		const next = followedChatPaneData(
			chat,
			{
				sessionId: "rust:2",
				key: "claude:/work",
				from: "claude:",
				agent: "claude",
				keepsHistory: true,
			},
			move,
			5,
		);
		expect(next).toEqual({
			...chat,
			sessionId: "rust:2",
			agent: { id: "claude" },
			providerEntryKey: "claude:/work",
			lastMove: move,
			moves: [{ ...move, at: 5 }],
		});
	});

	it("drops them for another agent, and lists the chat it cannot show itself", () => {
		const next = followedChatPaneData(
			chat,
			{
				sessionId: "node",
				key: "9router:codex",
				from: "claude:",
				agent: "claude",
				configId: "router",
				keepsHistory: false,
			},
			move,
			5,
		);
		expect(next.agent).toEqual({ id: "claude", configId: "router" });
		expect(next.chatModelId).toBeUndefined();
		expect(next.chatTitle).toBe("Fix login");
		expect(next.queuedPrompts).toEqual(chat.queuedPrompts);
		expect(next.earlierChats).toEqual([
			{ sessionId: "rust:1", label: "Claude" },
		]);
	});
});
