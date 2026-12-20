import { describe, expect, test } from "bun:test";
import {
	nineRouterAgentServerUrl,
	nineRouterDashboardUrl,
	normalizeNineRouterServerUrl,
	parseNineRouterAuthStatus,
	parseNineRouterConnections,
	parseNineRouterUsage,
} from "./usage";

// Shapes follow 9Router v0.5.104: GET /api/providers returns { connections }
// without secrets, and GET /api/usage/:id returns a provider's { plan, quotas }
// (open-sse/services/usage/{claude,glm,codex}.js) or a { message }.

describe("parseNineRouterConnections", () => {
	test("keeps each active connection with its provider and account name", () => {
		const connections = parseNineRouterConnections({
			connections: [
				{
					id: "c1",
					provider: "claude",
					authType: "oauth",
					name: "Account 1",
					email: "owner@example.com",
					isActive: true,
				},
				{ id: "c2", provider: "glm", authType: "apikey", name: "Zai" },
				{ id: "c3", provider: "codex", authType: "oauth", isActive: false },
			],
		});
		expect(connections).toEqual([
			{
				id: "c1",
				provider: "claude",
				providerLabel: "Claude Code",
				label: "owner@example.com",
			},
			{ id: "c2", provider: "glm", providerLabel: "Zai GLM", label: "Zai" },
		]);
	});

	test("falls back to the provider id for providers it does not know", () => {
		const [connection] = parseNineRouterConnections({
			connections: [{ id: "c9", provider: "kimi", authType: "oauth" }],
		});
		expect(connection).toEqual({
			id: "c9",
			provider: "kimi",
			providerLabel: "kimi",
			label: "kimi",
		});
	});

	test("returns nothing for a body without a connections list", () => {
		expect(parseNineRouterConnections({ error: "Unauthorized" })).toEqual([]);
		expect(parseNineRouterConnections(null)).toEqual([]);
	});
});

describe("parseNineRouterUsage", () => {
	test("turns a Claude Code quota into windows in percent used", () => {
		const usage = parseNineRouterUsage({
			plan: "Claude Code",
			quotas: {
				"session (5h)": {
					used: 11,
					total: 100,
					remaining: 89,
					resetAt: "2026-11-21T23:00:00.000Z",
					unlimited: false,
				},
				"weekly fable (7d)": {
					used: 0,
					total: 100,
					remaining: 100,
					resetAt: null,
					unlimited: false,
				},
			},
		});
		expect(usage).toEqual({
			plan: "Claude Code",
			message: null,
			windows: [
				{
					id: "session (5h)",
					label: "Session (5h)",
					usedPercent: 11,
					resetsAt: "2026-11-21T23:00:00.000Z",
				},
				{
					id: "weekly fable (7d)",
					label: "Weekly fable (7d)",
					usedPercent: 0,
					resetsAt: null,
				},
			],
		});
	});

	test("scales counts that are not out of 100 and skips unlimited ones", () => {
		const usage = parseNineRouterUsage({
			quotas: {
				Requests: { used: 30, total: 120, resetAt: null, unlimited: false },
				Tokens: { used: 0, total: 0, resetAt: null, unlimited: true },
			},
		});
		expect(usage.windows).toEqual([
			{ id: "Requests", label: "Requests", usedPercent: 25, resetsAt: null },
		]);
	});

	test("keeps the message 9Router gives when there is no quota to show", () => {
		expect(
			parseNineRouterUsage({
				message: "Usage not available for this connection",
			}),
		).toEqual({
			plan: null,
			message: "Usage not available for this connection",
			windows: [],
		});
		expect(
			parseNineRouterUsage({ error: "Credential refresh failed: expired" }),
		).toEqual({
			plan: null,
			message: "Credential refresh failed: expired",
			windows: [],
		});
	});
});

describe("9Router server address", () => {
	test("accepts http and https addresses and drops a trailing slash", () => {
		expect(normalizeNineRouterServerUrl(" https://9r.example.com/ ")).toBe(
			"https://9r.example.com",
		);
		expect(normalizeNineRouterServerUrl("http://127.0.0.1:20128")).toBe(
			"http://127.0.0.1:20128",
		);
	});

	test("rejects anything that is not a web address", () => {
		expect(normalizeNineRouterServerUrl("file:///etc/passwd")).toBeNull();
		expect(normalizeNineRouterServerUrl("9r.example.com")).toBeNull();
		expect(normalizeNineRouterServerUrl("")).toBeNull();
	});

	test("opens the dashboard page of the server", () => {
		expect(nineRouterDashboardUrl("https://9r.example.com")).toBe(
			"https://9r.example.com/dashboard",
		);
	});
});

describe("nineRouterAgentServerUrl", () => {
	test("reads the address the 9Router agent sends Claude Code to", () => {
		expect(
			nineRouterAgentServerUrl([
				{ label: "Claude", env: {} },
				{
					label: "9Router",
					env: {
						ANTHROPIC_BASE_URL: "https://9r.example.com/",
						ANTHROPIC_AUTH_TOKEN: "sk-test",
					},
				},
			]),
		).toBe("https://9r.example.com");
	});

	test("ignores other agents and addresses that are not web addresses", () => {
		expect(
			nineRouterAgentServerUrl([
				{
					label: "Claude",
					env: { ANTHROPIC_BASE_URL: "https://proxy.example.com" },
				},
				{ label: "9Router", env: { ANTHROPIC_BASE_URL: "not a url" } },
				{
					label: "9Router on LM Studio",
					env: {
						ANTHROPIC_BASE_URL: "http://127.0.0.1:6969",
						ORGANON_PROVIDER_KEY: "acct-1",
					},
				},
			]),
		).toBeNull();
		expect(nineRouterAgentServerUrl([])).toBeNull();
	});
});

describe("parseNineRouterAuthStatus", () => {
	test("offers Google sign-in when the server has OIDC set up", () => {
		expect(
			parseNineRouterAuthStatus({
				requireLogin: true,
				authMode: "both",
				ssoType: "oidc",
				oidcConfigured: true,
				oidcLoginLabel: "Sign in with Google",
				hasPassword: true,
			}),
		).toEqual({ sso: true, ssoLabel: "Sign in with Google" });
	});

	test("offers no SSO for password-only servers, SAML or a bad body", () => {
		expect(
			parseNineRouterAuthStatus({ authMode: "password", oidcConfigured: true }),
		).toEqual({ sso: false, ssoLabel: null });
		expect(
			parseNineRouterAuthStatus({
				authMode: "both",
				ssoType: "saml",
				samlConfigured: true,
			}),
		).toEqual({ sso: false, ssoLabel: null });
		expect(parseNineRouterAuthStatus(null)).toEqual({
			sso: false,
			ssoLabel: null,
		});
	});
});
