import { describe, expect, test } from "bun:test";
import { clearFolderFocus, toggleFolderFocus } from "./folderFocus";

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
});
