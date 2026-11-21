import { afterEach, describe, expect, test } from "bun:test";
import { execFileSync } from "node:child_process";
import {
	mkdirSync,
	mkdtempSync,
	readFileSync,
	rmSync,
	writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { nativeBinaries, stripDebugInfo } from "./strip-native-debug-info";

let dir = "";
afterEach(() => {
	if (dir) rmSync(dir, { recursive: true, force: true });
});

const onMac = process.platform === "darwin";

describe.if(onMac)("native debug info", () => {
	test("finds the Mach-O files and strips the debug map that names their build folder", () => {
		dir = mkdtempSync(join(tmpdir(), "native-strip-"));
		const build = join(dir, "addon", "build", "Release");
		mkdirSync(build, { recursive: true });
		writeFileSync(join(dir, "addon.c"), "int answer(void) { return 42; }\n");
		const binary = join(build, "addon.node");
		// Compile, then link a bundle, as node-gyp does; the link records the object file.
		const object = join(dir, "addon.o");
		execFileSync("/usr/bin/clang", [
			"-g",
			"-c",
			join(dir, "addon.c"),
			"-o",
			object,
		]);
		execFileSync("/usr/bin/clang", ["-bundle", "-o", binary, object]);
		writeFileSync(join(build, "notes.txt"), "not a binary");
		writeFileSync(join(build, "other.node"), Buffer.from("MZ windows binary"));

		expect(nativeBinaries(join(dir, "addon"))).toEqual([binary]);
		const before = execFileSync("/usr/bin/nm", ["-ap", binary], {
			encoding: "utf8",
		});
		expect(before).toContain(" OSO ");

		stripDebugInfo([binary]);
		const after = execFileSync("/usr/bin/nm", ["-ap", binary], {
			encoding: "utf8",
		});
		expect(after).not.toContain(" SO ");
		expect(after).not.toContain(" OSO ");
		expect(readFileSync(binary).includes(Buffer.from(dir))).toBe(false);
		expect(after).toContain("_answer");
	});
});
