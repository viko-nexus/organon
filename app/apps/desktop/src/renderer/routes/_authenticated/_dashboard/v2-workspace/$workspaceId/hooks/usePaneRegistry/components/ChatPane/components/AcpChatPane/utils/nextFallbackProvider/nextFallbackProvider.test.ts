import { describe, expect, it } from "bun:test";
import {
	currentChatAccountKey,
	currentFallbackKey,
	nextFallbackProvider,
} from "./nextFallbackProvider";

const entry = (
	key: string,
	{ exhausted = false, runs = true } = {},
): {
	key: string;
	exhausted: boolean;
	launch: { account?: string } | null;
} => ({
	key,
	exhausted,
	launch: runs ? (key.includes(":") ? { account: key } : {}) : null,
});
const keyOf = (found: { key: string } | null) => found?.key ?? null;

describe("nextFallbackProvider", () => {
	const list = ["claude", "codex", "9router", "agy"].map((key) => entry(key));

	it("moves to the next entry in the list", () => {
		expect(keyOf(nextFallbackProvider(list, "claude"))).toBe("codex");
		expect(keyOf(nextFallbackProvider(list, "codex"))).toBe("9router");
	});

	it("skips entries that cannot run or are out of quota", () => {
		expect(
			keyOf(
				nextFallbackProvider(
					[
						entry("claude"),
						entry("codex", { exhausted: true }),
						entry("9router", { runs: false }),
						entry("agy"),
					],
					"claude",
				),
			),
		).toBe("agy");
	});

	it("moves between 9Router upstreams and logins like between providers", () => {
		const upstreams = (claudeOut: boolean) => [
			entry("9router:codex"),
			entry("9router:claude", { exhausted: claudeOut }),
			entry("claude:"),
		];
		expect(keyOf(nextFallbackProvider(upstreams(false), "9router:codex"))).toBe(
			"9router:claude",
		);
		expect(keyOf(nextFallbackProvider(upstreams(true), "9router:codex"))).toBe(
			"claude:",
		);
	});

	it("never moves a chat onto the login it is on", () => {
		expect(
			keyOf(
				nextFallbackProvider(
					[entry("claude:"), entry("claude:/team"), entry("codex")],
					"claude:",
					"claude:/team",
				),
			),
		).toBe("codex");
	});

	it("continues from the top of the list, and leaves chats outside the list alone", () => {
		expect(keyOf(nextFallbackProvider(list, "agy"))).toBe("claude");
		expect(nextFallbackProvider(list, "opencode")).toBeNull();
	});

	const owner = [
		entry("9router"),
		entry("claude:/Users/eksa/.claude-chronicle", { exhausted: true }),
		entry("claude:", { exhausted: true }),
		entry("agy", { exhausted: true }),
		entry("codex", { exhausted: true }),
	];

	it("finds an entry above the chat when every one below is out of quota", () => {
		expect(keyOf(nextFallbackProvider(owner, "claude:", "claude:"))).toBe(
			"9router",
		);
	});

	it("skips an entry the chat already moved away from", () => {
		expect(
			nextFallbackProvider(owner, "9router", undefined, new Set(["claude:"])),
		).toBeNull();
		expect(
			keyOf(
				nextFallbackProvider(
					owner.map((item) => ({ ...item, exhausted: false })),
					"claude:/Users/eksa/.claude-chronicle",
					undefined,
					new Set(["claude:", "9router"]),
				),
			),
		).toBe("agy");
	});
});

describe("currentChatAccountKey", () => {
	it("keeps a chat's recorded login when the host default changes", () => {
		expect(currentChatAccountKey("claude", undefined, "claude:/old")).toBe(
			"claude:/old",
		);
		expect(
			currentChatAccountKey(
				"claude",
				{ agent: "claude", selection: null },
				"claude:/old",
			),
		).toBe("claude:");
		expect(
			currentChatAccountKey("claude", undefined, "9router:codex"),
		).toBeUndefined();
		expect(currentChatAccountKey("claude")).toBeUndefined();
	});
});

describe("currentFallbackKey", () => {
	const order = ["9router", "claude:", "claude:/team", "codex"];

	it("uses the saved entry instead of guessing from the selected model", () => {
		expect(
			currentFallbackKey(
				["9router:codex", "9router:claude"],
				"9router",
				"9router:cx/gpt-5",
				"9router:claude",
			),
		).toBe("9router:claude");
	});

	it("is the chat's login when the order names it", () => {
		expect(currentFallbackKey(order, "claude", "claude:/team")).toBe(
			"claude:/team",
		);
	});

	it("is the provider's first login when the chat's login is not known", () => {
		expect(currentFallbackKey(order, "claude")).toBe("claude:");
	});

	it("is the provider's plain key when the order has one", () => {
		expect(currentFallbackKey(["claude", "codex"], "claude", "claude:")).toBe(
			"claude",
		);
		expect(currentFallbackKey(order, "9router", "9router:codex")).toBe(
			"9router",
		);
	});
});

describe("nextFallbackProvider for an agent's own list", () => {
	const list = [
		{ key: "codex", exhausted: false, launch: {} },
		{ key: "agy", exhausted: false, launch: {} },
	];

	it("starts from the top when the chat's provider is not in the list", () => {
		expect(
			nextFallbackProvider(list, "claude", undefined, new Set(), true)?.key,
		).toBe("codex");
	});

	it("stays put for the provider list when the chat's provider is not in it", () => {
		expect(nextFallbackProvider(list, "claude")).toBeNull();
	});
});
