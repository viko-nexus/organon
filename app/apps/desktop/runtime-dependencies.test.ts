import { describe, expect, test } from "bun:test";
import { packagedNodeModuleCopies } from "./runtime-dependencies";

// node-gyp writes these while building; they hold the build machine's paths
// (home folder, user name) and never load at runtime.
const NODE_GYP_FILES = [
	"!build/**/Makefile",
	"!build/**/*.Makefile",
	"!build/**/*.mk",
	"!build/config.gypi",
	"!build/gyp-mac-tool",
	"!build/Release/obj.target/**/*",
	"!build/Release/.deps/**/*",
];

describe("packaged native modules", () => {
	for (const name of [
		"better-sqlite3",
		"node-pty",
		"native-keymap",
		"@organon/macos-process-metrics",
	]) {
		test(`${name} ships without node-gyp build files`, () => {
			const copy = packagedNodeModuleCopies.find(
				(entry) => entry.from === `node_modules/${name}`,
			);
			expect(copy?.filter).toEqual(expect.arrayContaining(NODE_GYP_FILES));
		});
	}
});
