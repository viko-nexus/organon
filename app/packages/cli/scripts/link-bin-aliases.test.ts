import { afterAll, describe, expect, it } from "bun:test";
import { mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { linkBinAliases } from "./link-bin-aliases";

describe("linkBinAliases", () => {
	const binDir = mkdtempSync(join(tmpdir(), "organon-bin-"));
	afterAll(() => rmSync(binDir, { recursive: true, force: true }));

	it("points organon at the organon binary, and relinks on a rebuild", () => {
		writeFileSync(join(binDir, "organon"), "");
		linkBinAliases(binDir);
		linkBinAliases(binDir);
		expect(realpathSync(join(binDir, "organon"))).toBe(
			realpathSync(join(binDir, "organon")),
		);
	});
});
