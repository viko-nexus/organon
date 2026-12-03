import { describe, expect, test } from "bun:test";
import { chatConversationKey } from "./sameChat";

describe("chatConversationKey", () => {
	test("needs both the preset and the agent's session id", () => {
		expect(chatConversationKey("claude", "conv")).toBe("claude:conv");
		expect(chatConversationKey("claude", null)).toBeNull();
		expect(chatConversationKey(undefined, "conv")).toBeNull();
	});
});
