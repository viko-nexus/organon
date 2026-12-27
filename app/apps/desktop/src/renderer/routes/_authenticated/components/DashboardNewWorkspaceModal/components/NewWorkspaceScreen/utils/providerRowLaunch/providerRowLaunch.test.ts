import { describe, expect, it } from "bun:test";
import type { ProviderEntry } from "renderer/routes/_authenticated/utils/providerEntries";
import {
	fixedModelOptions,
	launchOptionPick,
	providerRowLaunch,
	providerRowsBlocker,
	submitOnEntry,
	switchModelPick,
} from "./providerRowLaunch";

const CONFIGS = [
	{ id: "c-9", presetId: "claude", label: "9Router" },
	{
		id: "c-qwen",
		presetId: "claude",
		label: "Qwen Local",
		env: { ORGANON_PROVIDER_KEY: "acct-qwen" },
	},
	{ id: "c-claude", presetId: "claude", label: "Claude" },
	{ id: "c-codex", presetId: "codex", label: "Codex" },
];
const entry = (
	key: string,
	launch: ProviderEntry["launch"],
): ProviderEntry => ({
	key,
	label: key,
	iconId: "claude",
	launch,
	exhausted: false,
});
const ENTRIES = [
	entry("claude:/work", { presetId: "claude", account: "claude:/work" }),
	entry("9router:glm", { presetId: "claude", configId: "c-9", model: "glm" }),
	entry("custom:c-qwen", { presetId: "claude", configId: "c-qwen" }),
];
const CLAUDE_MODELS = [{ id: "opus", label: "Opus" }];

describe("providerRowLaunch", () => {
	it("starts a login row on the agent's own config, with its login", () => {
		const launch = providerRowLaunch(
			{
				key: "claude:/work",
				presetId: "claude",
				label: "Claude · work",
				models: CLAUDE_MODELS,
			},
			ENTRIES,
			CONFIGS,
		);
		expect(launch.configId).toBe("c-claude");
		expect(launch.entry?.launch?.account).toBe("claude:/work");
		expect(launch.fixedModels).toBeNull();
	});

	it("starts a 9Router upstream on 9Router with only its model", () => {
		const models = [{ id: "glm", label: "glm" }];
		const launch = providerRowLaunch(
			{
				key: "9router:glm",
				presetId: "claude",
				configId: "c-9",
				label: "9Router · GLM",
				models,
			},
			ENTRIES,
			CONFIGS,
		);
		expect(launch.configId).toBe("c-9");
		expect(launch.fixedModels).toEqual(models);
		expect(fixedModelOptions(models, "Model")).toEqual([
			{
				id: "model",
				label: "Model",
				category: "model",
				currentValue: "glm",
				options: models,
			},
		]);
	});

	it("never offers Claude's models on a custom provider without a model", () => {
		const launch = providerRowLaunch(
			{
				key: "custom:c-qwen",
				presetId: "claude",
				configId: "c-qwen",
				label: "Qwen Local",
				models: [],
			},
			ENTRIES,
			CONFIGS,
		);
		expect(launch.configId).toBe("c-qwen");
		expect(launch.fixedModels).toEqual([]);
		expect(fixedModelOptions([], "Model")).toEqual([]);
	});

	it("starts an agent the list does not name on its config", () => {
		expect(
			providerRowLaunch(
				{ key: "codex", presetId: "codex", label: "Codex", models: [] },
				ENTRIES,
				CONFIGS,
			),
		).toEqual({ configId: "c-codex", entry: undefined, fixedModels: null });
	});
});

const UPSTREAM = {
	key: "9router:glm",
	presetId: "claude",
	configId: "c-9",
	label: "9Router · GLM",
	models: [{ id: "glm", label: "glm" }],
};
const LOGIN = {
	key: "claude:/work",
	presetId: "claude",
	label: "Claude · work",
	models: CLAUDE_MODELS,
};

describe("the flag-on selection", () => {
	it("blocks a launch while the rows load, and when there is none", () => {
		expect(providerRowsBlocker({ ready: false, rowCount: 3 })).toBe("loading");
		expect(providerRowsBlocker({ ready: true, rowCount: 0 })).toBe("empty");
		expect(providerRowsBlocker({ ready: true, rowCount: 1 })).toBeNull();
	});

	it("saves no picker change on a row that serves its own model", () => {
		expect(launchOptionPick("model", "glm", true)).toBeNull();
		expect(launchOptionPick("effort", "high", true)).toBeNull();
		expect(launchOptionPick("model", "opus", false)).toEqual({
			kind: "model",
			value: "opus",
		});
		expect(launchOptionPick("fast", "on", false)).toEqual({
			kind: "fast",
			value: "on",
		});
	});

	it("keeps no model for a switch to a row that serves its own model", () => {
		expect(
			switchModelPick(UPSTREAM, ENTRIES, CONFIGS, { id: "glm" }),
		).toBeNull();
		expect(switchModelPick(LOGIN, ENTRIES, CONFIGS, { id: "opus" })).toEqual({
			agent: "claude:/work",
			model: "opus",
		});
		expect(switchModelPick(LOGIN, ENTRIES, CONFIGS, null)).toBeNull();
	});
});

describe("submitOnEntry", () => {
	const ACCOUNTS = [{ agent: "claude", selection: "/work", isDefault: false }];
	const loginEntry = ENTRIES[0];

	it("creates nothing when the login cannot be made the default", async () => {
		let created = 0;
		const errors: unknown[] = [];
		const latch = { current: false };
		const ok = await submitOnEntry({
			latch,
			entry: loginEntry,
			accounts: ACCOUNTS,
			setDefaultAccount: async () => {
				throw new Error("keychain");
			},
			create: async () => {
				created++;
			},
			onError: (error) => errors.push(error),
		});
		expect(ok).toBe(false);
		expect(created).toBe(0);
		expect(errors).toHaveLength(1);
		expect(latch.current).toBe(false);
	});

	it("starts one create when Enter comes twice while the login is set", async () => {
		let created = 0;
		let release = () => {};
		const latch = { current: false };
		const input = {
			latch,
			entry: loginEntry,
			accounts: ACCOUNTS,
			setDefaultAccount: () =>
				new Promise<void>((resolve) => {
					release = resolve;
				}),
			create: async () => {
				created++;
			},
			onError: () => {},
		};
		const first = submitOnEntry(input);
		expect(await submitOnEntry(input)).toBe(false);
		release();
		expect(await first).toBe(true);
		expect(created).toBe(1);
	});
});
