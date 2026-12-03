import { expect, test } from "bun:test";
import { pickerPillLabel } from "./pickerPillLabel";

test("the pill names the provider before the model", () => {
	expect(
		pickerPillLabel({
			agentLabel: "Claude",
			modelLabel: "Default (recommended)",
		}),
	).toBe("Claude · Default (recommended)");
	expect(
		pickerPillLabel({
			agentLabel: "Claude",
			via: "9Router",
			modelLabel: "Opus",
		}),
	).toBe("Claude · 9Router · Opus");
	expect(pickerPillLabel({ agentLabel: "Codex", modelLabel: "Codex" })).toBe(
		"Codex",
	);
	expect(pickerPillLabel({ modelLabel: "Opus" })).toBe("Opus");
	expect(
		pickerPillLabel({
			agentLabel: "9Router",
			via: "9Router",
			modelLabel: "Default (recommended)",
		}),
	).toBe("9Router · Default (recommended)");
	expect(
		pickerPillLabel({
			agentLabel: "9Router · OpenAI Codex",
			via: "9Router",
			modelLabel: "codex",
		}),
	).toBe("9Router · OpenAI Codex · codex");
});
