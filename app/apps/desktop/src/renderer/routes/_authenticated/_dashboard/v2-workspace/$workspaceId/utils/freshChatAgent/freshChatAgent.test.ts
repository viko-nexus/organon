import { describe, expect, it } from "bun:test";
import { freshChatAgent } from "./freshChatAgent";

describe("freshChatAgent", () => {
	it("keeps the agent and its config but not the session", () => {
		expect(
			freshChatAgent({ id: "claude", configId: "c-9router", sessionId: "s" }),
		).toEqual({ id: "claude", configId: "c-9router" });
	});

	it("leaves out a config the chat does not have", () => {
		expect(freshChatAgent({ id: "codex", sessionId: "s" })).toEqual({
			id: "codex",
		});
		expect(freshChatAgent(undefined)).toBeUndefined();
	});
});
