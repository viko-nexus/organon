import { afterEach, beforeEach, describe, expect, it } from "bun:test";
import {
	mkdtempSync,
	readdirSync,
	readFileSync,
	rmSync,
	writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { backupFile } from "./backup-file";

let root: string;
beforeEach(() => {
	root = mkdtempSync(join(tmpdir(), "backup-file-"));
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

describe("backupFile", () => {
	it("copies the file under a timestamped name before it is overwritten", async () => {
		const source = join(root, "Draft BoQ R0.xlsx");
		writeFileSync(source, "version 1");
		const backupDir = join(root, "backups");

		const copy = await backupFile({
			path: source,
			backupDir,
			now: new Date("2026-11-19T21:30:05Z"),
		});

		expect(copy).toBe(join(backupDir, "20261119-213005-Draft BoQ R0.xlsx"));
		expect(readFileSync(copy, "utf8")).toBe("version 1");
	});

	it("keeps only the newest backups", async () => {
		const source = join(root, "a.xlsx");
		writeFileSync(source, "x");
		const backupDir = join(root, "backups");
		for (let second = 0; second < 4; second++) {
			await backupFile({
				path: source,
				backupDir,
				now: new Date(Date.UTC(2026, 10, 19, 21, 30, second)),
				keep: 2,
			});
		}
		expect(readdirSync(backupDir).sort()).toEqual([
			"20261119-213002-a.xlsx",
			"20261119-213003-a.xlsx",
		]);
	});
});
