import { describe, expect, test } from "bun:test";
import type { ProviderEntry } from "renderer/routes/_authenticated/utils/providerEntries";
import { agentChoices } from "./agentChoices";

const config = (id: string, presetId: string, label = id) => ({
	id,
	label,
	presetId,
	command: presetId,
});
const login = (key: string, label: string): ProviderEntry => ({
	key,
	label,
	iconId: "claude",
	launch: { presetId: "claude", account: key },
	exhausted: false,
});

describe("agentChoices", () => {
	const configs = [
		config("c1", "claude", "Claude"),
		config("c2", "claude", "Claude work"),
		config("r", "claude", "9Router"),
		config("x", "codex", "Codex"),
	];

	test("without the provider list it is one line per configuration", () => {
		expect(agentChoices(configs).map((line) => line.key)).toEqual([
			"c1",
			"c2",
			"r",
			"x",
		]);
	});

	test("an agent with more than one login shows a line per login, on the configuration the list starts it on", () => {
		const lines = agentChoices(configs, [
			login("claude:", "Claude · login-a"),
			login("claude:work", "Claude · Work"),
			{
				key: "9router",
				label: "9Router",
				iconId: "claude",
				launch: { presetId: "claude", configId: "r" },
				exhausted: false,
			},
		]);
		expect(
			lines.map(({ key, id, account, tabLabel }) => ({
				key,
				id,
				account,
				tabLabel,
			})),
		).toEqual([
			{ key: "claude:", id: "c1", account: "claude:", tabLabel: "login-a" },
			{
				key: "claude:work",
				id: "c1",
				account: "claude:work",
				tabLabel: "Work",
			},
			{ key: "c2", id: "c2", account: undefined, tabLabel: undefined },
			{ key: "r", id: "r", account: undefined, tabLabel: undefined },
			{ key: "x", id: "x", account: undefined, tabLabel: undefined },
		]);
	});

	test("one login stays one line", () => {
		expect(
			agentChoices(configs, [login("claude:", "Claude")]).map((l) => l.key),
		).toEqual(["c1", "c2", "r", "x"]);
	});
});
