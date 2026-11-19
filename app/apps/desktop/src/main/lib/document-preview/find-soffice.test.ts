import { describe, expect, it } from "bun:test";
import { findSoffice, libreOfficeOpenArgs } from "./find-soffice";

const APP_BUNDLE = "/Applications/LibreOffice.app/Contents/MacOS/soffice";

describe("findSoffice", () => {
	it("prefers the LibreOffice app bundle", () => {
		const found = findSoffice({
			pathEnv: "/opt/homebrew/bin",
			home: "/Users/me",
			isExecutable: (path) =>
				path === APP_BUNDLE || path === "/opt/homebrew/bin/soffice",
		});
		expect(found).toBe(APP_BUNDLE);
	});

	it("finds the app bundle in the user's own Applications folder", () => {
		const userBundle =
			"/Users/me/Applications/LibreOffice.app/Contents/MacOS/soffice";
		const found = findSoffice({
			pathEnv: "",
			home: "/Users/me",
			isExecutable: (path) => path === userBundle,
		});
		expect(found).toBe(userBundle);
	});

	it("falls back to soffice on PATH, then to Homebrew when PATH is short", () => {
		expect(
			findSoffice({
				pathEnv: "/usr/bin:/custom/bin",
				home: "/Users/me",
				isExecutable: (path) => path === "/custom/bin/soffice",
			}),
		).toBe("/custom/bin/soffice");
		expect(
			findSoffice({
				pathEnv: "/usr/bin:/bin",
				home: "/Users/me",
				isExecutable: (path) => path === "/opt/homebrew/bin/soffice",
			}),
		).toBe("/opt/homebrew/bin/soffice");
	});

	it("returns null when LibreOffice is not installed", () => {
		expect(
			findSoffice({
				pathEnv: "/usr/bin",
				home: "/Users/me",
				isExecutable: () => false,
			}),
		).toBeNull();
	});
});

describe("libreOfficeOpenArgs", () => {
	it("opens the file in the app bundle soffice belongs to", () => {
		expect(libreOfficeOpenArgs(APP_BUNDLE, "/repo/docs/SPH copy.docx")).toEqual(
			["-a", "/Applications/LibreOffice.app", "/repo/docs/SPH copy.docx"],
		);
	});

	it("opens LibreOffice by name when soffice is a wrapper outside the bundle", () => {
		expect(
			libreOfficeOpenArgs("/opt/homebrew/bin/soffice", "/repo/a.pptx"),
		).toEqual(["-a", "LibreOffice", "/repo/a.pptx"]);
	});
});
