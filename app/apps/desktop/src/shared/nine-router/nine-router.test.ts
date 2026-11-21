import { describe, expect, test } from "bun:test";
import { getPresetById } from "@organon/shared/host-agent-presets";
import {
	isNineRouterProvider,
	NINE_ROUTER_ARGS,
	NINE_ROUTER_URL,
	nineRouterProviderConfig,
	normalizeNineRouterSettings,
	resolveNineRouterServerUrl,
} from "./nine-router";

describe("9Router", () => {
	test("runs on this Mac only, without opening a browser or updating itself", () => {
		expect(NINE_ROUTER_URL).toBe("http://127.0.0.1:20128");
		expect(NINE_ROUTER_ARGS).toEqual([
			"--no-browser",
			"--skip-update",
			"--host",
			"127.0.0.1",
			"--port",
			"20128",
		]);
	});

	test("its provider is Claude Code pointed at 9Router, so Claude's hooks, resume and chat apply", () => {
		const claude = getPresetById("claude");
		if (!claude) throw new Error("no Claude preset");
		const config = nineRouterProviderConfig();
		expect(config.presetId).toBe("claude");
		expect(config.label).toBe("9Router");
		expect(config.command).toBe(claude.command);
		expect(config.args).toEqual(claude.args);
		expect(config.resumeArgs).toEqual(claude.resumeArgs);
		expect(config.forkArgs).toEqual(claude.forkArgs);
		expect(config.env.ANTHROPIC_BASE_URL).toBe(NINE_ROUTER_URL);
		// A placeholder, so Claude Code does not send the owner's own Claude login to 9Router.
		expect(config.env.ANTHROPIC_AUTH_TOKEN).toBe("9router");
	});

	test("recognises its provider by the address it uses", () => {
		expect(isNineRouterProvider(nineRouterProviderConfig())).toBe(true);
		expect(isNineRouterProvider({ env: {} })).toBe(false);
	});

	test("starts with Organon by default, and keeps a saved choice", () => {
		expect(normalizeNineRouterSettings(undefined)).toEqual({
			autoStart: true,
			providerAdded: false,
			serverUrl: null,
			ssoServerUrls: [],
		});
		expect(
			normalizeNineRouterSettings({
				autoStart: false,
				providerAdded: true,
				serverUrl: "https://9r.example.com/",
			}),
		).toEqual({
			autoStart: false,
			providerAdded: true,
			serverUrl: "https://9r.example.com",
			ssoServerUrls: [],
		});
		expect(
			normalizeNineRouterSettings({ autoStart: "yes", serverUrl: "ftp://x" }),
		).toEqual({
			autoStart: true,
			providerAdded: false,
			serverUrl: null,
			ssoServerUrls: [],
		});
		// The local address is what "not chosen" was saved as before.
		expect(
			normalizeNineRouterSettings({ serverUrl: "http://127.0.0.1:20128" })
				.serverUrl,
		).toBeNull();
	});

	test("remembers the servers signed in to with SSO, as clean addresses", () => {
		expect(
			normalizeNineRouterSettings({
				ssoServerUrls: [
					"https://9r.example.com/",
					"https://9r.example.com",
					"ftp://bad",
					42,
				],
			}).ssoServerUrls,
		).toEqual(["https://9r.example.com"]);
	});

	test("Usage reads the chosen server, else the 9Router agent's, else this Mac's", () => {
		expect(
			resolveNineRouterServerUrl(
				"https://chosen.example.com",
				"https://agent.example.com",
			),
		).toEqual({ url: "https://chosen.example.com", source: "saved" });
		expect(
			resolveNineRouterServerUrl(null, "https://agent.example.com"),
		).toEqual({
			url: "https://agent.example.com",
			source: "agent",
		});
		expect(resolveNineRouterServerUrl(null, null)).toEqual({
			url: "http://127.0.0.1:20128",
			source: "local",
		});
	});
});
