import { describe, expect, it } from "bun:test";
import {
	currentFallbackKey,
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

	it("moves between logins of one provider like between providers", () => {
		const logins = [
			{ key: "claude:", presetId: "claude", account: "claude:", label: "A" },
			{
				key: "claude:/team",
				presetId: "claude",
				account: "claude:/team",
				label: "B",
			},
			...candidates,
		];
		const order = ["claude:", "claude:/team", "codex"];
		expect(
			nextFallbackProvider(order, "claude:", logins, new Set())?.account,
		).toBe("claude:/team");
		expect(
			nextFallbackProvider(order, "claude:", logins, new Set(["claude:/team"]))
				?.key,
		).toBe("codex");
	});

	it("never moves a chat onto the login it is on", () => {
		const logins = [
			{ key: "claude:", presetId: "claude", account: "claude:", label: "A" },
			{
				key: "claude:/team",
				presetId: "claude",
				account: "claude:/team",
				label: "B",
			},
			...candidates,
		];
		expect(
			nextFallbackProvider(
				["claude:", "claude:/team", "codex"],
				"claude:",
				logins,
				new Set(),
				"claude:/team",
			)?.key,
		).toBe("codex");
	});

	it("continues from the top of the order, and leaves chats outside the order alone", () => {
		expect(nextFallbackProvider(ORDER, "agy", candidates, new Set())?.key).toBe(
			"claude",
		);
		expect(
			nextFallbackProvider(ORDER, "opencode", candidates, new Set()),
		).toBeNull();
	});

	const ownerOrder = [
		"9router",
		"claude:/Users/eksa/.claude-chronicle",
		"claude:",
		"agy",
		"codex",
	];
	const ownerCandidates = [
		...candidates,
		{
			key: "claude:/Users/eksa/.claude-chronicle",
			presetId: "claude",
			account: "claude:/Users/eksa/.claude-chronicle",
			label: "Chronicle",
		},
		{ key: "claude:", presetId: "claude", account: "claude:", label: "A" },
	];
	const outOfQuota = new Set([
		"claude:/Users/eksa/.claude-chronicle",
		"claude:",
		"agy",
		"codex",
	]);

	it("finds a provider above the chat when every one below is out of quota", () => {
		expect(
			nextFallbackProvider(
				ownerOrder,
				"claude:",
				ownerCandidates,
				outOfQuota,
				"claude:",
			),
		).toMatchObject({ key: "9router", configId: "cfg-9" });
	});

	it("skips a provider the chat already moved away from", () => {
		expect(
			nextFallbackProvider(
				ownerOrder,
				"9router",
				ownerCandidates,
				new Set(["agy", "codex"]),
				undefined,
				new Set(["claude:"]),
			)?.key,
		).toBe("claude:/Users/eksa/.claude-chronicle");
		expect(
			nextFallbackProvider(
				ownerOrder,
				"claude:/Users/eksa/.claude-chronicle",
				ownerCandidates,
				new Set(["agy", "codex"]),
				undefined,
				new Set(["claude:", "9router"]),
			),
		).toBeNull();
	});

	it("has no target when every other provider is out of quota or left", () => {
		expect(
			nextFallbackProvider(
				ownerOrder,
				"9router",
				ownerCandidates,
				outOfQuota,
				undefined,
				new Set(["claude:"]),
			),
		).toBeNull();
	});
});

describe("currentFallbackKey", () => {
	const order = ["9router", "claude:", "claude:/team", "codex"];

	it("is the chat's login when the order names it", () => {
		expect(currentFallbackKey(order, "claude", "claude:/team")).toBe(
			"claude:/team",
		);
	});

	it("is the provider's first login when the chat's login is not known", () => {
		expect(currentFallbackKey(order, "claude")).toBe("claude:");
		expect(
			nextFallbackProvider(
				order,
				currentFallbackKey(order, "claude"),
				[
					{
						key: "claude:/team",
						presetId: "claude",
						account: "claude:/team",
						label: "B",
					},
				],
				new Set(),
			)?.key,
		).toBe("claude:/team");
	});

	it("is the provider's plain key when the order has one", () => {
		expect(currentFallbackKey(["claude", "codex"], "claude", "claude:")).toBe(
			"claude",
		);
	});
});

describe("exhaustedProviders", () => {
	it("is out of quota when every working login of the provider is at its limit, and names each login at a limit", () => {
		const window = (usedPercent: number) => ({ id: "five_hour", usedPercent });
		const out = exhaustedProviders([
			{ agent: "codex", selection: null, status: "ok", windows: [window(100)] },
			{
				agent: "claude",
				selection: null,
				status: "ok",
				windows: [window(100)],
			},
			{
				agent: "claude",
				selection: "/team",
				status: "ok",
				windows: [window(40)],
			},
			{ agent: "agy", selection: null, status: "token_expired", windows: [] },
		]);
		expect([...out]).toEqual(["codex", "codex:", "claude:"]);
	});
});

describe("exhaustedProviders, logins with an old reading", () => {
	it("counts a login at its limit whatever its status", () => {
		const out = exhaustedProviders([
			{
				agent: "claude",
				selection: null,
				status: "token_stale",
				windows: [{ usedPercent: 100 }],
			},
			{
				agent: "claude",
				selection: "/team",
				status: "token_expired",
				windows: [{ usedPercent: 100 }],
			},
		]);
		expect([...out]).toEqual(["claude", "claude:", "claude:/team"]);
	});
});
