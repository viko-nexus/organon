import { describe, expect, it } from "bun:test";
import { type QuotaAgent, visibleQuotaAgents } from "./visibleQuotaAgents";

const ALL: QuotaAgent[] = ["claude", "codex", "grok", "agy", "opencode"];

describe("visibleQuotaAgents", () => {
	it("shows every provider even when the host has no logins, so they read the same", () => {
		expect(visibleQuotaAgents([])).toEqual(ALL);
	});

	it("lists providers with a login first, then the others, each in the usual order", () => {
		expect(
			visibleQuotaAgents([
				{ agent: "opencode" },
				{ agent: "agy" },
				{ agent: "claude" },
				{ agent: "claude" },
			]),
		).toEqual(["claude", "agy", "opencode", "codex", "grok"]);
	});
});
