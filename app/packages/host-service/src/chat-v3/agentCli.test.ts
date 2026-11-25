import { afterAll, describe, expect, it } from "bun:test";
import {
	chmodSync,
	mkdirSync,
	mkdtempSync,
	rmSync,
	writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
	agentCliUnsupported,
	clearAgentCliCache,
	resolveAgentCli,
} from "./agentCli";

describe("agentCliUnsupported", () => {
	it("names the version to install when nothing is found", () => {
		const message = agentCliUnsupported({
			binary: "codex",
			minVersion: "0.160.0",
			found: null,
			upgrade: "npm i -g @openai/codex@latest",
		});
		expect(message).toContain("codex was not found");
		expect(message).toContain("0.160.0");
		expect(message).toContain("npm i -g @openai/codex@latest");
	});

	it("names both versions when one is too old", () => {
		const message = agentCliUnsupported({
			binary: "gemini",
			minVersion: "0.62.0",
			found: "0.2.1",
			upgrade: "npm i -g @google/gemini-cli@latest",
		});
		expect(message).toContain("0.62.0 or newer");
		expect(message).toContain("0.2.1 is installed");
	});

	it("omits an upgrade command it was not given", () => {
		expect(
			agentCliUnsupported({
				binary: "opencode",
				minVersion: "1.15.5",
				found: "1.0.0",
			}),
		).not.toContain("Upgrade with");
	});
});

describe("resolveAgentCli", () => {
	const root = mkdtempSync(join(tmpdir(), "agent-cli-"));
	afterAll(() => rmSync(root, { recursive: true, force: true }));

	function executable(dir: string, name: string, body: string): void {
		mkdirSync(dir, { recursive: true });
		const path = join(dir, name);
		writeFileSync(path, `#!/bin/sh\n${body}\n`);
		chmodSync(path, 0o755);
	}

	it("probes again when PATH changes, as a wrapper finds its real binary on PATH", async () => {
		clearAgentCliCache();
		const wrapperDir = join(root, "wrapper");
		const realDir = join(root, "real");
		executable(
			wrapperDir,
			"organon-test-agent",
			"command -v organon-test-agent-real >/dev/null || exit 127\necho 1.2.3",
		);
		executable(realDir, "organon-test-agent-real", "exit 0");
		const resolve = (path: string) =>
			resolveAgentCli({
				binary: "organon-test-agent",
				minVersion: "1.0.0",
				env: async () => ({ PATH: path }),
			});

		await expect(resolve(`${wrapperDir}:/usr/bin:/bin`)).rejects.toThrow(
			"organon-test-agent was not found",
		);
		const cli = await resolve(`${wrapperDir}:${realDir}:/usr/bin:/bin`);
		expect(cli.command).toBe(join(wrapperDir, "organon-test-agent"));
	});
});
