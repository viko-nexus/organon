import { expect, test } from "bun:test";
import { pickNewChatEntry } from "./pickNewChatEntry";

const entry = (key: string, presetId: string, exhausted = false) => ({
	key,
	label: key,
	iconId: presetId,
	exhausted,
	launch: { presetId },
});

test("the default provider's entry goes first, unless it has no quota left", () => {
	const entries = [
		entry("claude", "claude"),
		entry("codex", "codex"),
		entry("amp", "amp"),
	];
	expect(pickNewChatEntry(entries, "codex")?.key).toBe("codex");
	expect(pickNewChatEntry(entries)?.key).toBe("claude");
	expect(pickNewChatEntry(entries, "amp")?.key).toBe("claude");
	expect(
		pickNewChatEntry(
			[entry("claude", "claude"), entry("codex", "codex", true)],
			"codex",
		)?.key,
	).toBe("claude");
});

test("a custom provider is never picked on its own", () => {
	expect(
		pickNewChatEntry([entry("custom:c-1", "claude"), entry("codex", "codex")])
			?.key,
	).toBe("codex");
	expect(pickNewChatEntry([entry("custom:c-1", "claude")])).toBeUndefined();
});
