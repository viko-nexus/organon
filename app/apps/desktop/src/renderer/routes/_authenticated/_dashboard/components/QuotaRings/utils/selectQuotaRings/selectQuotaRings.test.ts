import { describe, expect, it } from "bun:test";
import type {
	UsageAccount,
	UsageQuotaWindow,
} from "renderer/hooks/host-service/useHostUsageQuota";
import { selectQuotaRings } from "./selectQuotaRings";

function quotaWindow(id: string, usedPercent: number): UsageQuotaWindow {
	return { id, label: id, usedPercent, resetsAt: null };
}

function account(overrides: Partial<UsageAccount>): UsageAccount {
	return {
		agent: "claude",
		credentialKind: "subscription",
		accountKey: "default",
		sourceLabel: "~/.claude",
		email: null,
		plan: null,
		status: "ok",
		statusDetail: null,
		windows: [quotaWindow("five_hour", 10), quotaWindow("seven_day", 40)],
		creditsBalance: null,
		extraUsage: null,
		selection: null,
		isDefault: true,
		fetchedAt: new Date(0),
		...overrides,
	};
}

describe("selectQuotaRings", () => {
	it("shows every readable subscription login, the default first", () => {
		const entries = selectQuotaRings([
			account({ accountKey: "other", isDefault: false }),
			account({ accountKey: "main" }),
			account({ agent: "codex", accountKey: "api", credentialKind: "api_key" }),
			account({
				agent: "codex",
				accountKey: "expired",
				status: "token_expired",
			}),
			account({ accountKey: "empty", isDefault: false, windows: [] }),
		]);
		expect(entries.map((entry) => entry.key)).toEqual(["main", "other"]);
	});

	it("drops model-scoped windows and keeps the two tightest of the rest in host order", () => {
		const [claude, agy] = selectQuotaRings([
			account({
				windows: [
					quotaWindow("five_hour", 10),
					quotaWindow("seven_day", 40),
					quotaWindow("seven_day_sonnet", 99),
					quotaWindow("weekly_scoped:Fable", 99),
				],
			}),
			account({
				agent: "agy",
				accountKey: "agy",
				windows: [
					quotaWindow("gemini-5h", 5),
					quotaWindow("gemini-weekly", 60),
					quotaWindow("3p-5h", 80),
					quotaWindow("3p-weekly", 20),
				],
			}),
		]);
		expect(claude?.rings.map((ring) => ring.id)).toEqual([
			"five_hour",
			"seven_day",
		]);
		expect(agy?.rings.map((ring) => ring.id)).toEqual([
			"gemini-weekly",
			"3p-5h",
		]);
	});

	it("keeps Antigravity's last reading while its token waits to be renewed, marked stale", () => {
		const entries = selectQuotaRings([
			account({}),
			account({
				agent: "agy",
				accountKey: "agy",
				status: "token_stale",
				windows: [quotaWindow("gemini-weekly", 40)],
			}),
		]);
		expect(entries.map((entry) => [entry.agent, entry.stale])).toEqual([
			["claude", false],
			["agy", true],
		]);
	});

	it("shows no ring for a stale login with no reading", () => {
		const entries = selectQuotaRings([
			account({ agent: "agy", status: "token_stale", windows: [] }),
		]);
		expect(entries).toEqual([]);
	});

	it("shows one login once when the host lists it twice", () => {
		const entries = selectQuotaRings([
			account({ accountKey: "keychain", quotaIdentity: "me" }),
			account({ accountKey: "file", quotaIdentity: "me", isDefault: false }),
		]);
		expect(entries.map((entry) => entry.key)).toEqual(["keychain"]);
	});

	it("lists every login in the order of Settings › Providers, then 9Router's accounts", () => {
		const entries = selectQuotaRings(
			[
				...(["opencode", "agy", "grok", "codex"] as const).map((agent) =>
					account({
						agent,
						accountKey: agent,
						windows: [quotaWindow("weekly", 1)],
					}),
				),
				account({ accountKey: "team", isDefault: false }),
				account({ accountKey: "max" }),
			],
			{
				state: "ok",
				readAt: 0,
				accounts: [
					{
						id: "c1",
						provider: "claude",
						providerLabel: "Claude Code",
						label: "router@example.com",
						plan: null,
						message: null,
						windows: [
							{
								id: "session",
								label: "Session",
								usedPercent: 30,
								resetsAt: "2026-12-03T10:00:00.000Z",
							},
						],
					},
					{
						id: "g1",
						provider: "glm",
						providerLabel: "Zai GLM",
						label: "glm",
						plan: null,
						message: "No quota",
						windows: [],
					},
				],
			},
		);
		expect(entries.map((entry) => entry.key)).toEqual([
			"max",
			"team",
			"codex",
			"grok",
			"agy",
			"opencode",
			"9router:c1",
		]);
		const nineRouter = entries.at(-1);
		expect(nineRouter?.agent).toBeUndefined();
		expect(nineRouter?.label).toBe("9Router · Claude Code");
		expect(nineRouter?.fallbackKey).toBe("9router:claude");
		expect(nineRouter?.rings[0]?.resetsAt).toEqual(
			new Date("2026-12-03T10:00:00.000Z"),
		);
	});

	it("shows no 9Router ring when its usage could not be read", () => {
		expect(
			selectQuotaRings([], { state: "unreachable", message: "down" }),
		).toEqual([]);
	});

	it("follows the provider fallback order when given", () => {
		const entries = selectQuotaRings(
			[
				account({ accountKey: "max", isDefault: true }),
				account({
					accountKey: "team",
					selection: "/team",
					isDefault: false,
				}),
				account({ agent: "codex", accountKey: "codex" }),
				account({ agent: "agy", accountKey: "agy" }),
			],
			undefined,
			["claude:/team", "claude:", "agy", "codex"],
		);
		expect(entries.map((entry) => entry.key)).toEqual([
			"team",
			"max",
			"agy",
			"codex",
		]);
	});

	it("places each 9Router upstream at its own entry, else at 9Router's", () => {
		const router = (id: string, provider: string) => ({
			id,
			provider,
			providerLabel: provider,
			label: id,
			plan: null,
			message: null,
			windows: [
				{ id: "session", label: "Session", usedPercent: 5, resetsAt: null },
			],
		});
		const rings = (order: string[]) =>
			selectQuotaRings(
				[account({ accountKey: "max" })],
				{
					state: "ok",
					readAt: 0,
					accounts: [router("c1", "claude"), router("x1", "codex")],
				},
				order,
			).map((entry) => entry.key);
		expect(rings(["9router:codex", "claude", "9router:claude"])).toEqual([
			"9router:x1",
			"max",
			"9router:c1",
		]);
		expect(rings(["claude", "9router"])).toEqual([
			"max",
			"9router:c1",
			"9router:x1",
		]);
	});
});
