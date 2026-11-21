import { describe, expect, it } from "bun:test";
import { type QuotaAgent, visibleQuotaAgents } from "./visibleQuotaAgents";

const ALL: QuotaAgent[] = ["claude", "codex", "grok", "agy", "opencode"];

describe("visibleQuotaAgents", () => {
	it("shows every provider even when the host has no logins, so they read the same", () => {
		expect(visibleQuotaAgents([])).toEqual(ALL);
	});

	it("keeps the same order whatever is signed in", () => {
		expect(
			visibleQuotaAgents([{ agent: "opencode" }, { agent: "agy" }]),
		).toEqual(ALL);
	});
});
