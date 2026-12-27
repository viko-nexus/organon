import { describe, expect, it } from "bun:test";
import { getAgentModelSupport } from "@organon/shared/agent-models";
import { providerEntries } from "../providerEntries";
import { chatProviderRows } from "./chatProviderRows";

const login = (selection: string | null, email: string) => ({
	agent: "claude",
	selection,
	status: "ok",
	email,
	sourceLabel: "Keychain",
	windows: [{ usedPercent: 10 }],
});
const CONFIGS: {
	id: string;
	presetId: string;
	label: string;
	env: Record<string, string>;
}[] = [
	{ id: "c-claude", presetId: "claude", label: "Claude", env: {} },
	{ id: "c-9", presetId: "claude", label: "9Router", env: {} },
	{ id: "c-codex", presetId: "codex", label: "Codex", env: {} },
	{ id: "c-agy", presetId: "agy", label: "Antigravity", env: {} },
	{ id: "c-amp", presetId: "amp", label: "Amp", env: {} },
	{
		id: "c-qwen",
		presetId: "claude",
		label: "Qwen Local",
		env: { ORGANON_PROVIDER_KEY: "acct-qwen", ANTHROPIC_MODEL: "qwen3" },
	},
];
const ACCOUNTS = [login(null, "me@a.test"), login("/work", "work@b.test")];
const LIST = providerEntries({
	order: ["claude", "9router", "codex"],
	accounts: ACCOUNTS,
	nineRouter: [
		{
			provider: "codex",
			providerLabel: "OpenAI",
			windows: [{ usedPercent: 5 }],
		},
		{
			provider: "glm",
			providerLabel: "Zai GLM",
			windows: [{ usedPercent: 5 }],
		},
	],
	configs: CONFIGS,
});
const claudeModels = (getAgentModelSupport("claude")?.models ?? []).map(
	({ id, label }) => ({ id, label }),
);

describe("chatProviderRows", () => {
	it("lists the chat panel's rows: logins, 9Router upstreams, chat agents, custom providers", () => {
		const { rows } = chatProviderRows({
			configs: CONFIGS,
			installedPresetIds: ["claude", "codex", "agy", "amp"],
			providerList: LIST,
			usageQuota: ACCOUNTS,
		});
		expect(
			rows.map(({ key, label, tabLabel, configId }) => ({
				key,
				label,
				tabLabel,
				configId,
			})),
		).toEqual([
			{
				key: "claude:",
				label: "Claude · me@a.test",
				tabLabel: "me",
				configId: undefined,
			},
			{
				key: "claude:/work",
				label: "Claude · work@b.test",
				tabLabel: "work",
				configId: undefined,
			},
			{
				key: "9router:codex",
				label: "9Router · OpenAI",
				tabLabel: "9Router",
				configId: "c-9",
			},
			{
				key: "9router:glm",
				label: "9Router · Zai GLM",
				tabLabel: "9Router",
				configId: "c-9",
			},
			{
				key: "codex",
				label: "Codex",
				tabLabel: undefined,
				configId: undefined,
			},
			{
				key: "custom:c-qwen",
				label: "Qwen Local",
				tabLabel: undefined,
				configId: "c-qwen",
			},
			{
				key: "agy",
				label: "Antigravity",
				tabLabel: undefined,
				configId: undefined,
			},
		]);
		expect(rows[0]?.models).toEqual(claudeModels);
		expect(rows[2]?.models).toEqual([{ id: "codex", label: "codex" }]);
		expect(rows[5]?.models).toEqual([{ id: "qwen3", label: "qwen3" }]);
	});

	it("leaves out agents the host did not report, except the chat's own", () => {
		const { rows, entries } = chatProviderRows({
			configs: CONFIGS,
			installedPresetIds: ["claude"],
			currentPresetId: "agy",
			providerList: LIST,
			usageQuota: ACCOUNTS,
		});
		expect(rows.map((row) => row.key)).toEqual([
			"claude:",
			"claude:/work",
			"9router:codex",
			"9router:glm",
			"custom:c-qwen",
			"agy",
		]);
		expect(entries.find((entry) => entry.key === "codex")?.launch).toBeNull();
	});

	it("offers nothing while the host's agents are unknown and no chat is open", () => {
		expect(
			chatProviderRows({
				configs: CONFIGS,
				installedPresetIds: undefined,
				providerList: LIST,
				usageQuota: ACCOUNTS,
			}).rows,
		).toEqual([]);
	});

	it("adds 9Router after the list when the list does not name it", () => {
		const { rows } = chatProviderRows({
			configs: CONFIGS,
			installedPresetIds: ["claude"],
			providerList: providerEntries({
				order: ["claude"],
				accounts: [],
				configs: CONFIGS,
				expand: false,
			}),
			usageQuota: [],
		});
		expect(rows.map((row) => [row.key, row.configId])).toEqual([
			["claude", undefined],
			["custom:c-qwen", "c-qwen"],
			["9router", "c-9"],
		]);
	});
});
