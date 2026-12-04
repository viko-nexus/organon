import { expect, test } from "bun:test";
import { chatProviderLabel } from "./chatProviderLabel";

const entries = [
	{ key: "claude:/team", label: "Claude · team@example.com" },
	{ key: "9router:codex", label: "9Router · OpenAI Codex" },
	{ key: "9router:claude", label: "9Router · Claude Code" },
];
test("provider identity wins over conversation title without guessing from model", () => {
	expect(
		chatProviderLabel(
			{
				providerEntryKey: "9router:codex",
				chatTitle: "Fix login",
				chatModelId: "claude",
			},
			entries,
			[],
		),
	).toBe("9Router · OpenAI Codex");
	expect(
		chatProviderLabel({ providerEntryKey: "claude:/team" }, entries, []),
	).toBe("Claude · team@example.com");
});
test("legacy panes use their configured provider rather than conversation title", () => {
	expect(
		chatProviderLabel(
			{ agent: { id: "claude", configId: "router" }, chatTitle: "Deploy" },
			[],
			[{ id: "router", presetId: "claude", label: "9Router" }],
		),
	).toBe("9Router");
	expect(chatProviderLabel({ agent: { id: "codex" } }, [], [])).toBe("Codex");
	expect(
		chatProviderLabel(
			{
				providerEntryKey: "9router:codex",
				agent: { id: "claude", configId: "router" },
			},
			[],
			[{ id: "router", presetId: "claude", label: "9Router" }],
		),
	).toBe("9Router · codex");
});
