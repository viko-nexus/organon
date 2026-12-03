import { describe, expect, it } from "bun:test";
import { leftFallbackKeys, markFallbackLeft } from "./leftFallbackKeys";

describe("leftFallbackKeys", () => {
	it("keeps the keys each chat left, and forgets the oldest chat past the cap", () => {
		markFallbackLeft("chat-a", "claude:");
		markFallbackLeft("chat-a", "9router");
		expect([...leftFallbackKeys("chat-a")]).toEqual(["claude:", "9router"]);
		expect(leftFallbackKeys("chat-b").size).toBe(0);
		for (let i = 0; i < 200; i++) markFallbackLeft(`other-${i}`, "codex");
		expect(leftFallbackKeys("chat-a").size).toBe(0);
		expect(leftFallbackKeys("other-199").has("codex")).toBe(true);
	});
});
