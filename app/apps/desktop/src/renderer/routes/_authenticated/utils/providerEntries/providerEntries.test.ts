import { describe, expect, it } from "bun:test";
import {
	exhaustedProviders,
	isNineRouterConfig,
	providerEntries,
} from "./providerEntries";

const window = (usedPercent: number) => ({ usedPercent });
const login = (
	selection: string | null,
	email: string,
	usedPercent = 10,
	agent = "claude",
) => ({
	agent,
	selection,
	status: "ok",
	email,
	sourceLabel: "Keychain",
	windows: [window(usedPercent)],
});
const CONFIGS = [
	{ id: "c-claude", presetId: "claude", label: "Claude" },
	{ id: "c-9", presetId: "claude", label: "9Router" },
	{ id: "c-codex", presetId: "codex", label: "Codex" },
];
const ROUTER = [
	{ provider: "codex", providerLabel: "OpenAI Codex", windows: [window(100)] },
	{ provider: "claude", providerLabel: "Claude Code", windows: [window(20)] },
	{ provider: "claude", providerLabel: "Claude Code", windows: [window(100)] },
	{ provider: "glm", providerLabel: "Zai GLM", windows: [] },
];

describe("providerEntries", () => {
	it("lists each custom provider after the saved order, launching its own config", () => {
		const qwen = {
			id: "c-qwen",
			presetId: "claude",
			label: "Qwen 4 Local",
			env: { ORGANON_PROVIDER_KEY: "acct-qwen" },
		};
		for (const expand of [true, false]) {
			const entries = providerEntries({
				order: ["claude", "codex"],
				accounts: [],
				configs: [qwen, ...CONFIGS],
				expand,
			});
			expect(entries.map((entry) => [entry.key, entry.label])).toEqual([
				["claude", "Claude"],
				["codex", "Codex"],
				["custom:c-qwen", "Qwen 4 Local"],
			]);
			expect(entries[0]?.launch).toEqual({ presetId: "claude" });
			expect(entries[2]).toMatchObject({
				iconId: "claude",
				exhausted: false,
				launch: { presetId: "claude", configId: "c-qwen" },
			});
		}
		expect(isNineRouterConfig({ ...qwen, label: "9Router on LM Studio" })).toBe(
			false,
		);
		const [withModel] = providerEntries({
			order: [],
			accounts: [],
			configs: [
				{ ...qwen, env: { ...qwen.env, ANTHROPIC_MODEL: "qwen4-35b-a3b" } },
			],
		});
		expect(withModel?.launch).toEqual({
			presetId: "claude",
			configId: "c-qwen",
			model: "qwen4-35b-a3b",
		});
	});

	it("keeps unavailable saved logins but never launches them or their plain provider", () => {
		for (const status of ["signed_out", "token_expired"]) {
			const entries = providerEntries({
				order: ["claude", "claude:/team", "codex", "agy"],
				accounts: [
					{ ...login(null, "a@x.test"), status },
					{ ...login("/team", "b@x.test"), status },
					{ ...login(null, "c@x.test", 10, "codex"), status },
				],
				configs: [
					...CONFIGS,
					{ id: "agy", presetId: "agy", label: "Antigravity" },
				],
			});
			expect(entries.map((entry) => entry.key)).toEqual([
				"claude",
				"claude:/team",
				"codex",
				"agy",
			]);
			expect(entries.map((entry) => entry.launch)).toEqual([
				null,
				null,
				null,
				{ presetId: "agy" },
			]);
		}
	});

	it("expands 9Router into its upstreams with a reading, and a provider into its logins", () => {
		const entries = providerEntries({
			order: ["9router", "claude", "agy", "codex"],
			accounts: [login(null, "a@x.test", 100), login("/team", "b@x.test")],
			nineRouter: ROUTER,
			configs: CONFIGS,
		});
		expect(entries).toEqual([
			{
				key: "9router:codex",
				label: "9Router · OpenAI Codex",
				iconId: "codex",
				launch: { presetId: "claude", configId: "c-9", model: "codex" },
				exhausted: true,
			},
			{
				key: "9router:claude",
				label: "9Router · Claude Code",
				iconId: "claude",
				launch: { presetId: "claude", configId: "c-9", model: "claude" },
				exhausted: false,
			},
			{
				key: "claude:",
				label: "Claude · a@x.test",
				iconId: "claude",
				launch: { presetId: "claude", account: "claude:" },
				exhausted: true,
			},
			{
				key: "claude:/team",
				label: "Claude · b@x.test",
				iconId: "claude",
				launch: { presetId: "claude", account: "claude:/team" },
				exhausted: false,
			},
			{
				key: "agy",
				label: "Antigravity",
				iconId: "agy",
				launch: null,
				exhausted: false,
			},
			{
				key: "codex",
				label: "Codex",
				iconId: "codex",
				launch: { presetId: "codex" },
				exhausted: false,
			},
		]);
	});

	it("keeps an agent's own list exactly as named, without the other logins", () => {
		const entries = providerEntries({
			order: ["claude:/team", "codex", "claude:/team"],
			accounts: [login(null, "a@x.test"), login("/team", "b@x.test")],
			configs: CONFIGS,
			expand: false,
		});
		expect(entries.map((entry) => entry.key)).toEqual([
			"claude:/team",
			"codex",
		]);
	});

	it("keeps an old saved order working when 9Router cannot be read", () => {
		const entries = providerEntries({
			order: ["claude", "9router", "9router:mimo"],
			accounts: [],
			configs: CONFIGS,
		});
		expect(entries.map((entry) => [entry.key, entry.label])).toEqual([
			["claude", "Claude"],
			["9router", "9Router"],
			["9router:mimo", "9Router · mimo"],
		]);
		expect(entries[1]?.launch).toEqual({ presetId: "claude", configId: "c-9" });
		expect(entries[2]?.launch?.model).toBe("mimo");
	});

	it("selects the remaining valid login rather than a signed-out default", () => {
		const [entry] = providerEntries({
			order: ["claude"],
			accounts: [
				{ ...login(null, "old@x.test"), status: "signed_out" },
				login("/team", "team@x.test"),
			],
			configs: CONFIGS,
		});
		expect(entry?.launch?.account).toBe("claude:/team");
	});

	it("passes the upstream model even when only one 9Router upstream is readable", () => {
		const [entry] = providerEntries({
			order: ["9router"],
			accounts: [],
			nineRouter: [
				{
					provider: "codex",
					providerLabel: "OpenAI Codex",
					windows: [window(100)],
				},
			],
			configs: CONFIGS,
		});
		expect(entry?.key).toBe("9router");
		expect(entry?.launch?.model).toBe("codex");
	});

	it("has no launch for 9Router without its agent config", () => {
		expect(
			providerEntries({
				order: ["9router"],
				accounts: [],
				nineRouter: ROUTER,
				configs: [],
			}).map((entry) => entry.launch),
		).toEqual([null, null]);
	});
});

describe("exhaustedProviders", () => {
	it("is out of quota when every working login of the provider is at its limit, and names each login at a limit", () => {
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

	it("counts a login at its limit whatever its status", () => {
		const out = exhaustedProviders([
			{
				agent: "claude",
				selection: null,
				status: "token_stale",
				windows: [window(100)],
			},
			{
				agent: "claude",
				selection: "/team",
				status: "token_expired",
				windows: [window(100)],
			},
		]);
		expect([...out]).toEqual(["claude", "claude:", "claude:/team"]);
	});
});
