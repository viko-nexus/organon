import { describe, expect, test } from "bun:test";
import { isOwnHost, OWN_ROOT_DOMAINS, withOwnDomainTwins } from "./own-domains";

describe("own domains", () => {
	test("Organon owns no public host", () => {
		expect(OWN_ROOT_DOMAINS).toEqual([]);
		expect(isOwnHost("api.paradev.com")).toBe(false);
		expect(isOwnHost("app.superset.sh")).toBe(false);
	});

	test("withOwnDomainTwins passes values through", () => {
		expect(
			withOwnDomainTwins(["https://example.com", null, "wss://*.example.org"]),
		).toEqual(["https://example.com", "wss://*.example.org"]);
	});
});
