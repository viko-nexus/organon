import { expect, test } from "bun:test";
import { agentChatPane } from "./agentChatPane";

const configs = [
	{ id: "claude-cfg", presetId: "claude", parentId: null },
	{ id: "custom-cfg", presetId: "claude", parentId: null },
	{ id: "role-cfg", presetId: "claude", parentId: "claude-cfg" },
];
const profile = {
	id: "a1",
	name: "VI-QA",
	provider: "custom-cfg",
	model: "opus",
	reasoningEffort: "high",
};

test("an agent's chat runs on its provider config, model and effort, named after it", () => {
	const pane = agentChatPane(profile, configs, { id: "codex" });
	expect(pane.titleOverride).toBe("VI-QA");
	expect(pane.data.agent).toEqual({ id: "claude", configId: "custom-cfg" });
	expect(pane.data.agentProfileId).toBe("a1");
	expect(pane.data.chatModelId).toBe("opus");
	expect(pane.data.chatEffortId).toBe("high");
});

test("with no provider, or one gone, it runs on the current chat's provider and its own model is not forced", () => {
	for (const provider of [null, "gone", "role-cfg"]) {
		const pane = agentChatPane({ ...profile, provider }, configs, {
			id: "codex",
		});
		expect(pane.data.agent).toEqual({ id: "codex" });
		expect(pane.data.chatModelId).toBeUndefined();
		expect(pane.data.chatEffortId).toBeUndefined();
	}
});
