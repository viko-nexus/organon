import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { GREEK_ICON_PATHS } from "./greek-icon-paths";

const ICONS_DIR = join(
	import.meta.dir,
	"../../../../../../../../docs/brand/icons",
);

describe("GREEK_ICON_PATHS", () => {
	test("matches the approved SVG files", () => {
		const files = readdirSync(ICONS_DIR).filter(
			(name) => name.endsWith(".svg") && name !== "preview.svg",
		);
		const fromFiles = Object.fromEntries(
			files.map((name) => {
				const svg = readFileSync(join(ICONS_DIR, name), "utf8");
				const body = svg.split("</title>")[1]?.split("</svg>")[0]?.trim();
				return [name.replace(/\.svg$/, ""), body];
			}),
		);
		expect(GREEK_ICON_PATHS as Record<string, string>).toEqual(fromFiles);
	});
});
