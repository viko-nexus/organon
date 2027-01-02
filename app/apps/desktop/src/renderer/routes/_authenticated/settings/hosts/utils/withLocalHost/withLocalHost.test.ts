import { describe, expect, test } from "bun:test";
import type { KnownHostRow } from "renderer/hooks/known-hosts/useKnownHosts";
import { withLocalHost } from "./withLocalHost";

const row = (machineId: string, name = machineId): KnownHostRow => ({
	machineId,
	name,
	organizationId: "org-1",
	version: null,
	platform: null,
	installSource: null,
	allowCloudWorkspaces: false,
	isOnline: true,
	isConnecting: false,
});

describe("withLocalHost", () => {
	test("an empty roster shows this device", () => {
		expect(withLocalHost([], row("local"))).toEqual([row("local")]);
	});

	test("a roster that has this device keeps its own row", () => {
		const hosts = [row("remote"), row("local", "Studio")];
		expect(withLocalHost(hosts, row("local"))).toBe(hosts);
	});

	test("no machine id yet leaves the roster as it is", () => {
		const hosts = [row("remote")];
		expect(withLocalHost(hosts, null)).toBe(hosts);
	});
});
