import { describe, expect, test } from "bun:test";
import {
	clearFolderFocus,
	focusFromOpenProjects,
	toggleFolderFocus,
} from "./folderFocus";

describe("folder focus", () => {
	test("opening a project focuses its folder; closing it unfocuses", () => {
		const opened = toggleFolderFocus({}, "/doa", "automation", true);
		expect(opened).toEqual({ "/doa": "automation" });
		expect(toggleFolderFocus(opened, "/doa", "automation", false)).toEqual({});
	});

	test("closing a folder clears it and its subfolders only", () => {
		const focus = { "/doa": "a", "/doa/x": "b", "/doa-two": "c" };
		expect(clearFolderFocus(focus, "/doa")).toEqual({ "/doa-two": "c" });
	});

	test("a folder with one open project focuses it after a restart", () => {
		expect(
			focusFromOpenProjects([
				{ key: "/viko", openProjectIds: ["organon"] },
				{ key: "/doa", openProjectIds: [] },
				{ key: "/two", openProjectIds: ["a", "b"] },
			]),
		).toEqual({ "/viko": "organon" });
	});
});
