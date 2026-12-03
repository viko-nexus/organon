import { describe, expect, test } from "bun:test";
import { isSameChat } from "./sameChat";

const pane = (sessionId: string | null, agentSessionId?: string) => ({
	terminalId: `t-${sessionId}`,
	sessionId,
	agent: {
		id: "claude",
		...(agentSessionId ? { sessionId: agentSessionId } : {}),
	},
});

describe("isSameChat", () => {
	test("matches one session or one agent conversation", () => {
		expect(isSameChat(pane("s1"), pane("s1"))).toBe(true);
		expect(isSameChat(pane("s1", "conv"), pane("s2", "conv"))).toBe(true);
	});

	test("keeps different chats apart", () => {
		expect(isSameChat(pane("s1", "a"), pane("s2", "b"))).toBe(false);
		expect(isSameChat(pane(null), pane(null))).toBe(false);
	});
});
