import { describe, expect, it } from "bun:test";
import {
	exhaustedProviders,
	nextFallbackProvider,
} from "./nextFallbackProvider";

const ORDER = ["claude", "codex", "9router", "agy"];
const candidates = [
	{ key: "claude", presetId: "claude", label: "Claude" },
	{ key: "codex", presetId: "codex", label: "Codex" },
	{ key: "9router", presetId: "claude", configId: "cfg-9", label: "9Router" },
	{ key: "agy", presetId: "agy", label: "Antigravity" },
];

describe("nextFallbackProvider", () => {
	it("moves to the next provider in the order", () => {
		expect(
			nextFallbackProvider(ORDER, "claude", candidates, new Set())?.key,
		).toBe("codex");
		expect(
			nextFallbackProvider(ORDER, "codex", candidates, new Set()),
		).toMatchObject({
			presetId: "claude",
			configId: "cfg-9",
		});
	});

	it("skips providers that are not set up or already out of quota", () => {
		expect(
			nextFallbackProvider(
				ORDER,
				"claude",
				candidates.filter((c) => c.key !== "9router"),
				new Set(["codex"]),
			)?.key,
		).toBe("agy");
	});

	it("never wraps back to the start, and leaves chats outside the order alone", () => {
		expect(
			nextFallbackProvider(ORDER, "agy", candidates, new Set()),
		).toBeNull();
		expect(
			nextFallbackProvider(ORDER, "opencode", candidates, new Set()),
		).toBeNull();
	});
});

describe("exhaustedProviders", () => {
	it("is out of quota when every working login of the provider is at its limit", () => {
		const window = (usedPercent: number) => ({ id: "five_hour", usedPercent });
		const out = exhaustedProviders([
			{ agent: "codex", status: "ok", windows: [window(100)] },
			{ agent: "claude", status: "ok", windows: [window(100)] },
			{ agent: "claude", status: "ok", windows: [window(40)] },
			{ agent: "agy", status: "token_expired", windows: [] },
		]);
		expect([...out]).toEqual(["codex"]);
	});
});
