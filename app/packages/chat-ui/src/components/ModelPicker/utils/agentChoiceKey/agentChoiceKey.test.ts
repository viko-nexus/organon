import { expect, test } from "bun:test";
import { agentChoiceKey } from "./agentChoiceKey";

test("a config with a tab of its own gets a key apart from its preset", () => {
	expect(agentChoiceKey({ presetId: "claude" })).toBe("claude");
	expect(agentChoiceKey({ presetId: "claude", configId: "cfg-9" })).toBe(
		"claude:cfg-9",
	);
});
