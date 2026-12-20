import { describe, expect, test } from "bun:test";
import {
	customProviderConfig,
	customProviderProblem,
	isCustomProvider,
} from "./customProviders";

const valid = {
	name: "OpenRouter",
	baseUrl: "https://openrouter.ai/api/",
	key: "sk-or-v1-abc",
	model: "",
};

describe("customProviderProblem", () => {
	test("accepts https, and http only on this Mac", () => {
		expect(customProviderProblem(valid)).toBeNull();
		expect(
			customProviderProblem({ ...valid, baseUrl: "http://localhost:20128" }),
		).toBeNull();
		expect(
			customProviderProblem({ ...valid, baseUrl: "http://example.com" }),
		).toBe("insecure-url");
	});

	test("names the first wrong field", () => {
		expect(customProviderProblem({ ...valid, name: " " })).toBe("name");
		expect(customProviderProblem({ ...valid, baseUrl: "ftp://x" })).toBe("url");
		expect(customProviderProblem({ ...valid, baseUrl: "nope" })).toBe("url");
		expect(customProviderProblem({ ...valid, key: "has space" })).toBe("key");
		expect(customProviderProblem({ ...valid, key: "" })).toBe("key");
	});
});

describe("customProviderConfig", () => {
	test("keeps the key out of the config", () => {
		const config = customProviderConfig({ ...valid, model: " m-1 " }, "acct-1");
		expect(config.env).toEqual({
			ANTHROPIC_BASE_URL: "https://openrouter.ai/api",
			ANTHROPIC_AUTH_TOKEN: "organon-keychain",
			ORGANON_PROVIDER_KEY: "acct-1",
			ANTHROPIC_MODEL: "m-1",
		});
		expect(JSON.stringify(config)).not.toContain(valid.key);
		expect(config.presetId).toBe("claude");
	});

	test("a provider with a stored key is a custom one", () => {
		const env = { ORGANON_PROVIDER_KEY: "acct-1" };
		expect(isCustomProvider({ env })).toBe(true);
		expect(isCustomProvider({ env: {} })).toBe(false);
		expect(isCustomProvider({})).toBe(false);
	});
});
