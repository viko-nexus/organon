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
	it("picks the default readable subscription login per provider", () => {
		const entries = selectQuotaRings([
			account({ accountKey: "other", isDefault: false }),
			account({ accountKey: "main" }),
			account({ agent: "codex", accountKey: "api", credentialKind: "api_key" }),
			account({
				agent: "codex",
				accountKey: "expired",
				status: "token_expired",
			}),
		]);
		expect(entries.map((entry) => entry.account.accountKey)).toEqual(["main"]);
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

	it("shows one ring group per provider with a readable login, in a fixed order", () => {
		const entries = selectQuotaRings([
			account({ agent: "agy", windows: [quotaWindow("weekly", 0)] }),
			account({ agent: "codex", windows: [quotaWindow("primary", 5)] }),
			account({}),
		]);
		expect(entries.map((entry) => entry.account.agent)).toEqual([
			"claude",
			"codex",
			"agy",
		]);
	});

	it("keeps Antigravity's last reading while its token waits to be renewed, marked stale", () => {
		const entries = selectQuotaRings([
			account({}),
			account({
				agent: "agy",
				status: "token_stale",
				windows: [quotaWindow("gemini-weekly", 40)],
			}),
		]);
		expect(entries.map((entry) => [entry.account.agent, entry.stale])).toEqual([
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

	it("prefers a live login of a provider over its stale one", () => {
		const [entry] = selectQuotaRings([
			account({ accountKey: "stale", status: "token_stale" }),
			account({ accountKey: "live", isDefault: false }),
		]);
		expect([entry?.account.accountKey, entry?.stale]).toEqual(["live", false]);
	});

	it("has room for every provider Organon reads quota from", () => {
		const entries = selectQuotaRings(
			(["opencode", "agy", "grok", "codex", "claude"] as const).map((agent) =>
				account({ agent, windows: [quotaWindow("weekly", 1)] }),
			),
		);
		expect(entries.map((entry) => entry.account.agent)).toEqual([
			"claude",
			"codex",
			"grok",
			"agy",
			"opencode",
		]);
	});
});
