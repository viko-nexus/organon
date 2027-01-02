import { describe, expect, test } from "bun:test";
import { type StopPtyDaemonsDeps, stopPtyDaemons } from "./stop-pty-daemons";

function harness(overrides: Partial<StopPtyDaemonsDeps> = {}) {
	const calls: Array<{ file: string; args: string[] }> = [];
	const errors: unknown[] = [];
	const deps: Partial<StopPtyDaemonsDeps> = {
		hostBinary: () => "/app/bin/organon-next-host",
		home: "/home/u/.organon",
		run: async (file, args) => {
			calls.push({ file, args });
		},
		logError: (_message, error) => errors.push(error),
		...overrides,
	};
	return { calls, errors, deps };
}

describe("stopPtyDaemons", () => {
	test("runs the host's stop-daemons with the home and the hosts to wait for", async () => {
		const h = harness();
		await stopPtyDaemons([101, 202], h.deps);
		expect(h.calls).toEqual([
			{
				file: "/app/bin/organon-next-host",
				args: [
					"stop-daemons",
					"--home=/home/u/.organon",
					"--wait-pid=101",
					"--wait-pid=202",
				],
			},
		]);
		expect(h.errors).toEqual([]);
	});

	test("logs a failed stop or a missing host instead of failing the quit", async () => {
		const failed = harness({
			run: async () => {
				throw new Error("survived SIGKILL");
			},
		});
		await stopPtyDaemons([], failed.deps);
		expect(failed.errors).toHaveLength(1);

		const missing = harness({
			hostBinary: () => {
				throw new Error("The Organon host is missing");
			},
		});
		await stopPtyDaemons([], missing.deps);
		expect(missing.calls).toEqual([]);
		expect(missing.errors).toHaveLength(1);
	});
});
