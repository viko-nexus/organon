import { describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { PROJECT_CONFIG_DIR } from "./constants";
import { resolveProjectConfigDirName } from "./dir";

describe("resolveProjectConfigDirName", () => {
	test("is always the app's own folder", () => {
		const root = mkdtempSync(join(tmpdir(), "project-config-dir-"));
		try {
			expect(resolveProjectConfigDirName(root)).toBe(PROJECT_CONFIG_DIR);
			mkdirSync(join(root, ".other-app"));
			writeFileSync(join(root, ".other-app", "config.toml"), "");
			expect(resolveProjectConfigDirName(root)).toBe(PROJECT_CONFIG_DIR);
		} finally {
			rmSync(root, { recursive: true, force: true });
		}
	});
});
