import { afterAll, beforeAll, describe, expect, it } from "bun:test";
import {
	chmodSync,
	mkdirSync,
	mkdtempSync,
	rmSync,
	writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { installedChatPresets } from "./installedChatAgents";

let root: string;
let bin: string;
let wrappers: string;

function executable(dir: string, name: string) {
	const path = join(dir, name);
	writeFileSync(path, "#!/bin/sh\n");
	chmodSync(path, 0o755);
}

beforeAll(() => {
	root = mkdtempSync(join(tmpdir(), "installed-chat-agents-"));
	bin = join(root, "bin");
	wrappers = join(root, "wrappers");
	for (const dir of [bin, wrappers]) mkdirSync(dir);
	executable(bin, "claude");
	executable(bin, "agy");
	executable(wrappers, "codex");
});

afterAll(() => rmSync(root, { recursive: true, force: true }));

describe("installedChatPresets", () => {
	it("lists the chat agents whose CLI is on PATH", () => {
		const presets = installedChatPresets(
			{ PATH: [wrappers, bin].join(delimiter) },
			wrappers,
		);
		expect(presets).toContain("claude");
		expect(presets).toContain("agy");
		expect(presets).not.toContain("opencode");
		expect(presets).not.toContain("pi");
	});

	it("does not count wrappers inherited from another Organon home", () => {
		const personalWrappers = join(root, ".organon", "bin");
		const otherWrappers = join(root, ".organon-dev", "bin");
		mkdirSync(personalWrappers, { recursive: true });
		mkdirSync(otherWrappers, { recursive: true });
		executable(personalWrappers, "opencode");
		executable(otherWrappers, "pi");
		const presets = installedChatPresets(
			{
				HOME: root,
				PATH: [wrappers, personalWrappers, otherWrappers, bin].join(delimiter),
			},
			wrappers,
		);
		expect(presets).not.toContain("opencode");
		expect(presets).not.toContain("pi");
		expect(presets).toContain("claude");
	});

	it("does not count Organon's own wrapper as an installed CLI", () => {
		const presets = installedChatPresets(
			{ PATH: [wrappers, bin].join(delimiter) },
			wrappers,
		);
		expect(presets).not.toContain("codex");
	});
});
