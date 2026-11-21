import { describe, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { buildWrapperScript } from "./agent-wrappers-common";

/** Runs a wrapper, kept off PATH, with a PATH that has no real binary on it. */
function runWithoutBinary(binaryName: string): string {
	const dir = mkdtempSync(path.join(tmpdir(), "organon-wrapper-"));
	try {
		const wrapper = path.join(dir, binaryName);
		writeFileSync(
			wrapper,
			buildWrapperScript(binaryName, 'exec "$REAL_BIN" "$@"'),
			{ mode: 0o755 },
		);
		const result = spawnSync("/bin/bash", [wrapper], {
			env: { PATH: "/usr/bin:/bin", HOME: dir },
			encoding: "utf8",
		});
		expect(result.status).toBe(127);
		return result.stderr.trim();
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
}

describe("agent wrapper with its CLI missing", () => {
	test("says how to install a CLI Organon knows", () => {
		expect(runWithoutBinary("codex")).toBe(
			"Organon: codex not found in PATH. Install it with: npm i -g @openai/codex@latest, then retry.",
		);
	});

	test("keeps the general message for other CLIs", () => {
		expect(runWithoutBinary("vibe")).toBe(
			"Organon: vibe not found in PATH. Install it and ensure it is on PATH, then retry.",
		);
	});
});
