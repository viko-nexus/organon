import { describe, expect, it } from "bun:test";
import { switchableChatPresets } from "./switchableChatPresets";

const all = ["claude", "codex", "opencode", "pi", "agy"];

describe("switchableChatPresets", () => {
	it("keeps only the agents whose CLI is installed", () => {
		expect(switchableChatPresets(all, ["claude", "agy"], "claude")).toEqual([
			"claude",
			"agy",
		]);
	});

	it("keeps the chat's own agent even when its CLI is gone", () => {
		expect(switchableChatPresets(all, ["agy"], "codex")).toEqual([
			"codex",
			"agy",
		]);
	});

	it("shows every agent while the host has not answered", () => {
		expect(switchableChatPresets(all, undefined, "claude")).toEqual(all);
	});
});
