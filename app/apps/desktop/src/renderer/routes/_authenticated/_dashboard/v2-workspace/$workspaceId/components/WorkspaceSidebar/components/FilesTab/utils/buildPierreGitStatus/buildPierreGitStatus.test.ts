import { describe, expect, it } from "bun:test";
import { preloadFileTree } from "@pierre/trees/ssr";
import { buildPierreGitStatus } from "./buildPierreGitStatus";

/** The `data-item-git-status` of each rendered row, keyed by its row text. */
function rowStatuses(html: string): Map<string, string | null> {
	const rows = new Map<string, string | null>();
	for (const match of html.matchAll(/<[a-z]+[^>]*data-type="item"[^>]*>/g)) {
		const tag = match[0];
		const path = /data-item-path="([^"]*)"/.exec(tag)?.[1];
		if (path === undefined) continue;
		rows.set(path, /data-item-git-status="([^"]*)"/.exec(tag)?.[1] ?? null);
	}
	return rows;
}

describe("buildPierreGitStatus", () => {
	it("sends ignored paths in both file and folder form", () => {
		const entries = buildPierreGitStatus(
			new Map([["src/a.ts", "modified"]]),
			new Map([["src", "modified"]]),
			new Set(["dist", ".DS_Store"]),
		);
		expect(entries).toEqual([
			{ path: "src/a.ts", status: "modified" },
			{ path: "src/", status: "modified" },
			{ path: "dist", status: "ignored" },
			{ path: "dist/", status: "ignored" },
			{ path: ".DS_Store", status: "ignored" },
			{ path: ".DS_Store/", status: "ignored" },
		]);
	});

	it("mutes an ignored folder and its children in Pierre, not tracked folders", () => {
		const gitStatus = buildPierreGitStatus(
			new Map([
				["src/a.ts", "modified"],
				["new/b.ts", "untracked"],
			]),
			new Map([
				["src", "modified"],
				["new", "untracked"],
			]),
			new Set(["dist", ".DS_Store"]),
		);
		const payload = preloadFileTree({
			paths: [
				"src/a.ts",
				"new/b.ts",
				"dist/index.js",
				"dist/nested/c.js",
				".DS_Store",
			],
			initialExpansion: "open",
			gitStatus,
		});
		const rows = rowStatuses(payload.shadowHtml);

		expect(rows.get("dist/")).toBe("ignored");
		expect(rows.get("dist/index.js")).toBe("ignored");
		expect(rows.get("dist/nested/")).toBe("ignored");
		expect(rows.get("dist/nested/c.js")).toBe("ignored");
		expect(rows.get(".DS_Store")).toBe("ignored");
		expect(rows.get("src/")).toBe("modified");
		expect(rows.get("src/a.ts")).toBe("modified");
		expect(rows.get("new/")).toBe("untracked");
		expect(rows.get("new/b.ts")).toBe("untracked");
	});
});
