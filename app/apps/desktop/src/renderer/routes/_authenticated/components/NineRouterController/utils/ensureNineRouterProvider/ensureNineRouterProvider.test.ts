import { describe, expect, mock, test } from "bun:test";
import { NINE_ROUTER_URL, nineRouterProviderConfig } from "shared/nine-router";
import { ensureNineRouterProvider } from "./ensureNineRouterProvider";

describe("ensureNineRouterProvider", () => {
	test("adds the 9Router provider once and remembers it", async () => {
		const addConfig = mock(async () => {});
		const markAdded = mock(async () => {});
		const result = await ensureNineRouterProvider({
			listConfigs: async () => [{ env: {} }],
			addConfig,
			markAdded,
		});
		expect(result).toBe("added");
		expect(addConfig).toHaveBeenCalledWith(nineRouterProviderConfig());
		expect(markAdded).toHaveBeenCalledTimes(1);
	});

	test("does not add a second one when a provider already uses 9Router", async () => {
		const addConfig = mock(async () => {});
		const markAdded = mock(async () => {});
		const result = await ensureNineRouterProvider({
			listConfigs: async () => [
				{ env: { ANTHROPIC_BASE_URL: NINE_ROUTER_URL } },
			],
			addConfig,
			markAdded,
		});
		expect(result).toBe("present");
		expect(addConfig).not.toHaveBeenCalled();
		expect(markAdded).toHaveBeenCalledTimes(1);
	});
});
