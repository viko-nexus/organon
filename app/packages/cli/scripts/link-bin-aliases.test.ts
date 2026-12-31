import { afterAll, describe, expect, it } from "bun:test";
import {
	lstatSync,
	mkdtempSync,
	readFileSync,
	readlinkSync,
	rmSync,
	writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { linkBinAliases } from "./link-bin-aliases";

describe("linkBinAliases", () => {
	const binDir = mkdtempSync(join(tmpdir(), "organon-bin-"));
	afterAll(() => rmSync(binDir, { recursive: true, force: true }));

	it("keeps the organon binary when an alias has its name", () => {
		writeFileSync(join(binDir, "organon"), "binary");
		linkBinAliases(binDir);
		const binary = join(binDir, "organon");
		expect(lstatSync(binary).isSymbolicLink()).toBe(false);
		expect(readFileSync(binary, "utf8")).toBe("binary");
	});

	it("points another alias at organon, and relinks on a rebuild", () => {
		writeFileSync(join(binDir, "organon"), "binary");
		linkBinAliases(binDir, ["organon", "org"]);
		linkBinAliases(binDir, ["organon", "org"]);
		expect(readlinkSync(join(binDir, "org"))).toBe("organon");
		expect(readFileSync(join(binDir, "org"), "utf8")).toBe("binary");
	});
});
