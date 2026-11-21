import { describe, expect, test } from "bun:test";
import { NINE_ROUTER_URL } from "shared/nine-router";
import { showNineRouterUsage } from "./showNineRouterUsage";

const local = { url: NINE_ROUTER_URL, hasPassword: false };

describe("showNineRouterUsage", () => {
	test("shows the section once 9Router is in use on this Mac or a server", () => {
		expect(
			showNineRouterUsage({ installed: true, providerAdded: false }, local),
		).toBe(true);
		expect(
			showNineRouterUsage({ installed: false, providerAdded: true }, local),
		).toBe(true);
		expect(
			showNineRouterUsage(
				{ installed: false, providerAdded: false },
				{ url: "https://9r.example.com", hasPassword: false },
			),
		).toBe(true);
	});

	test("hides it for someone who never used 9Router", () => {
		expect(
			showNineRouterUsage({ installed: false, providerAdded: false }, local),
		).toBe(false);
		expect(showNineRouterUsage(undefined, undefined)).toBe(false);
	});
});
