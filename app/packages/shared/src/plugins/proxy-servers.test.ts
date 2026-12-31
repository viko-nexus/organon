import { describe, expect, test } from "bun:test";
import { desiredPluginMcpServers, pluginProxyMcpServers } from "./index";

function url(config: unknown): string {
	return (config as { url: string }).url;
}

// No first-party manifest is published since the third-party plugins were
// removed (phase 27-4), so the proxy is reached only by organization plugins.
describe("pluginProxyMcpServers", () => {
	test("a first-party plugin without a published connector exposes no proxy entry", () => {
		expect(pluginProxyMcpServers("organon", "organon")).toBeUndefined();
		expect(pluginProxyMcpServers("chrome-devtools", "organon")).toBeUndefined();
	});
});

describe("desiredPluginMcpServers", () => {
	test("is one entry per installed plugin", () => {
		const desired = desiredPluginMcpServers([
			{ name: "organon" },
			{ name: "playwright" },
		]);

		expect(Object.keys(desired).sort()).toEqual(["organon", "playwright"]);
	});

	test("a disabled install contributes nothing, which is what reaps it", () => {
		expect(
			desiredPluginMcpServers([{ name: "organon", enabled: false }]),
		).toEqual({});
	});

	test("an absent marketplace is the first-party one", () => {
		const desired = desiredPluginMcpServers([{ name: "organon" }]);
		expect(Object.keys(desired)).toEqual(["organon"]);
		expect(url(desired.organon)).toBe("http://127.0.0.1:4890/mcp");
	});

	test("an organization's plugin is served through the proxy under its own marketplace", () => {
		const desired = desiredPluginMcpServers([
			{ name: "team-tools", marketplace: "organization-org-1" },
		]);
		expect(url(desired["team-tools"])).toBe(
			"http://127.0.0.1:4890/mcp/plugins/organization-org-1/team-tools",
		);
		expect(url(desired["team-tools"])).not.toContain("connection=");
	});

	test("a proxied entry carries the headers helper, so it needs no OAuth of its own", () => {
		const desired = desiredPluginMcpServers(
			[{ name: "team-tools", marketplace: "organization-org-1" }],
			{ headersHelper: "/bin/organon auth mcp-headers" },
		);
		expect(
			(desired["team-tools"] as { headersHelper?: string }).headersHelper,
		).toBe("/bin/organon auth mcp-headers");
	});

	test("two organizations' same-named plugins get an entry each", () => {
		const desired = desiredPluginMcpServers([
			{ name: "deploy", marketplace: "organization-aaaaaaaa-1111" },
			{ name: "deploy", marketplace: "organization-bbbbbbbb-2222" },
		]);
		expect(Object.keys(desired).sort()).toEqual([
			"deploy-aaaaaaaa",
			"deploy-bbbbbbbb",
		]);
		expect((desired["deploy-bbbbbbbb"] as { url: string }).url).toBe(
			"http://127.0.0.1:4890/mcp/plugins/organization-bbbbbbbb-2222/deploy",
		);
	});

	test("an organization plugin with only skills gets no MCP entry", () => {
		expect(
			desiredPluginMcpServers([
				{
					name: "team-skills",
					marketplace: "organization-org-1",
					tools: false,
				},
			]),
		).toEqual({});
	});

	test("another marketplace's same-named plugin is not served Organon's", () => {
		const desired = desiredPluginMcpServers([
			{ name: "organon", marketplace: "acme" },
		]);
		expect(desired).toEqual({});
	});
});
