import { describe, expect, test } from "bun:test";
import { PluginError } from "@organon/agent-setup";
import { CLIError } from "@organon/cli-framework";
import { withPluginHints } from "./errors";

describe("withPluginHints", () => {
	test("names the way out of an ambiguous name, after the reason", async () => {
		const error = await withPluginHints(() =>
			Promise.reject(
				new PluginError('"autumn" is in several marketplaces.', {
					code: "ambiguous",
					plugin: "autumn",
					suggestion:
						"Some marketplaces could not be updated: organon: offline",
				}),
			),
		).catch((caught) => caught);

		expect(error).toBeInstanceOf(CLIError);
		expect(error.suggestion).toBe(
			"Some marketplaces could not be updated: organon: offline Name one with --marketplace <name>, or autumn@<marketplace>.",
		);
	});

	test("passes other errors through", async () => {
		const original = new Error("offline");
		await expect(withPluginHints(() => Promise.reject(original))).rejects.toBe(
			original,
		);
	});
});
