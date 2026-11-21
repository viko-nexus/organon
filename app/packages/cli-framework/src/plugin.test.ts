import { afterEach, describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createCommandsPlugin } from "./plugin";

let dir = "";
afterEach(() => {
	if (dir) rmSync(dir, { recursive: true, force: true });
});

describe("createCommandsPlugin", () => {
	test("bundles the commands without the build machine's folder path", async () => {
		dir = mkdtempSync(join(tmpdir(), "cli-commands-"));
		const commandsDir = join(dir, "commands");
		mkdirSync(join(commandsDir, "hello"), { recursive: true });
		writeFileSync(
			join(commandsDir, "hello", "command.ts"),
			"export default { run: () => 'hi' };",
		);
		const entry = join(dir, "entry.ts");
		writeFileSync(
			entry,
			`import { commands } from ${JSON.stringify(join(commandsDir, "index.ts"))};\nconsole.log(commands[0].path.join(" "));`,
		);
		const result = await Bun.build({
			entrypoints: [entry],
			plugins: [createCommandsPlugin({ commandsDir })],
			target: "bun",
		});
		expect(result.success).toBe(true);
		const text = await result.outputs[0]?.text();
		expect(text).toContain('"hello"');
		expect(text).not.toContain(`cli-commands:${commandsDir}`);
	});
});
