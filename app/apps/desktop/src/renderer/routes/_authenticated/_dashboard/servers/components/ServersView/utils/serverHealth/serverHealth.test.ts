import { describe, expect, test } from "bun:test";
import { serverHealth } from "./serverHealth";

const reading = {
	hostname: "box",
	os: null,
	uptimeSeconds: 100,
	cpuCount: 2,
	cpuPercent: 10,
	memory: { totalKb: 100, usedKb: 50, percent: 50 },
	swap: null,
	load: [0.1, 0.1, 0.1] as [number, number, number],
	disks: [{ mount: "/", type: "ext4", sizeKb: 100, usedKb: 40, percent: 40 }],
};

describe("serverHealth", () => {
	test("is fine when memory and every disk are below the warning line", () => {
		expect(serverHealth({ status: "ok", reading, readAt: 0 })).toBe("ok");
	});

	test("warns at 90% memory or disk, and is critical at 98%", () => {
		expect(
			serverHealth({
				status: "ok",
				readAt: 0,
				reading: {
					...reading,
					memory: { totalKb: 100, usedKb: 91, percent: 91 },
				},
			}),
		).toBe("warning");
		expect(
			serverHealth({
				status: "ok",
				readAt: 0,
				reading: {
					...reading,
					disks: [
						{ mount: "/", type: "ext4", sizeKb: 100, usedKb: 99, percent: 99 },
					],
				},
			}),
		).toBe("critical");
	});

	test("a server that needs the owner, or cannot be reached, says so", () => {
		expect(serverHealth({ status: "needs_key", message: "" })).toBe(
			"attention",
		);
		expect(serverHealth({ status: "host_key_unknown", message: "" })).toBe(
			"attention",
		);
		expect(serverHealth({ status: "host_key_changed", message: "" })).toBe(
			"critical",
		);
		expect(serverHealth({ status: "unreachable", message: "" })).toBe(
			"critical",
		);
		expect(serverHealth(undefined)).toBe("unknown");
	});
});
