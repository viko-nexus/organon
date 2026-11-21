import { describe, expect, test } from "bun:test";
import { NINE_ROUTER_ARGS } from "shared/nine-router";
import { createNineRouterService } from "./nine-router-service";

function setup(options: {
	installed?: boolean;
	running?: boolean;
	autoStart?: boolean;
}) {
	const spawned: Array<{ binary: string; args: string[] }> = [];
	const killed: string[] = [];
	let running = options.running ?? false;
	const service = createNineRouterService({
		autoStart: () => options.autoStart ?? true,
		resolveBinary: async () =>
			options.installed === false ? null : "/opt/bin/9router",
		isRunning: async () => running,
		spawn: (binary, args) => {
			spawned.push({ binary, args });
			running = true;
			return { kill: () => killed.push(binary) };
		},
	});
	return { service, spawned, killed };
}

describe("9Router service", () => {
	test("starts 9Router on this Mac when Organon opens", async () => {
		const { service, spawned } = setup({});
		await service.ensureStarted();
		expect(spawned).toEqual([
			{ binary: "/opt/bin/9router", args: NINE_ROUTER_ARGS },
		]);
		expect(await service.status()).toEqual({
			installed: true,
			running: true,
			startedByOrganon: true,
		});
	});

	test("leaves a 9Router the owner already runs alone, and does not stop it", async () => {
		const { service, spawned, killed } = setup({ running: true });
		await service.ensureStarted();
		service.stop();
		expect(spawned).toEqual([]);
		expect(killed).toEqual([]);
		expect((await service.status()).startedByOrganon).toBe(false);
	});

	test("does nothing when it is not installed or the owner turned it off", async () => {
		const missing = setup({ installed: false });
		await missing.service.ensureStarted();
		expect(missing.spawned).toEqual([]);
		expect((await missing.service.status()).installed).toBe(false);

		const off = setup({ autoStart: false });
		await off.service.ensureStarted();
		expect(off.spawned).toEqual([]);
	});

	test("stops the 9Router it started when Organon quits", async () => {
		const { service, killed } = setup({});
		await service.ensureStarted();
		service.stop();
		expect(killed).toEqual(["/opt/bin/9router"]);
	});
});
