import { describe, expect, test } from "bun:test";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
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

	test("waits for the real process with no timeout of its own and reports its stderr", async () => {
		const dir = mkdtempSync(join(tmpdir(), "stop-daemons-"));
		const script = (name: string, body: string) => {
			const file = join(dir, name);
			writeFileSync(file, `#!/bin/sh\n${body}\n`);
			chmodSync(file, 0o755);
			return file;
		};
		try {
			const slow = script("slow", 'sleep 0.3; [ "$1" = stop-daemons ]');
			const errors: unknown[] = [];
			const started = Date.now();
			await stopPtyDaemons([], {
				hostBinary: () => slow,
				logError: (_message, error) => errors.push(error),
			});
			expect(Date.now() - started).toBeGreaterThanOrEqual(250);
			expect(errors).toEqual([]);

			const failing = script("failing", "echo survived SIGKILL >&2; exit 1");
			await stopPtyDaemons([], {
				hostBinary: () => failing,
				logError: (_message, error) => errors.push(error),
			});
			expect(String(errors[0])).toContain("survived SIGKILL");
		} finally {
			rmSync(dir, { recursive: true, force: true });
		}
	});
});
