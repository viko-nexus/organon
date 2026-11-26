import { beforeAll, expect, test } from "bun:test";
import { buildFolderIconTreeCss } from "./folderIconTreeCss";
import { getFileIcon, getProjectFolderIcon } from "./getFileIcon";
import { treeIconRules } from "./loadFallthroughIcons";

const iconOf = (src: string) => src.slice(src.lastIndexOf("/") + 1);

// The test DOM starts at about:blank, which no relative icon URL resolves on.
beforeAll(() => {
	(
		globalThis as { happyDOM?: { setURL: (url: string) => void } }
	).happyDOM?.setURL("http://localhost/");
});

test("files and folders get vscode-icons by name and extension", () => {
	expect(iconOf(getFileIcon("index.ts", false).src)).toBe(
		"file-type-typescript.svg",
	);
	expect(iconOf(getFileIcon("package.json", false).src)).toBe(
		"file-type-npm.svg",
	);
	expect(iconOf(getFileIcon("notes.unknownext", false).src)).toBe(
		"default-file.svg",
	);
	expect(iconOf(getFileIcon("src", true).src)).toBe("folder-type-src.svg");
	expect(iconOf(getFileIcon("src", true, true).src)).toBe(
		"folder-type-src-opened.svg",
	);
	expect(iconOf(getFileIcon("skemaplus", true).src)).toBe("default-folder.svg");
});

test("a project is drawn as a workspace root folder", () => {
	expect(iconOf(getProjectFolderIcon(false).src)).toBe(
		"default-root-folder.svg",
	);
	expect(iconOf(getProjectFolderIcon(true).src)).toBe(
		"default-root-folder-opened.svg",
	);
});

test("the tree CSS adds a folder icon after the chevron, typed by name", () => {
	const css = buildFolderIconTreeCss();
	expect(css).toContain("default-folder.svg");
	expect(css).toContain('[aria-expanded="true"]');
	expect(css).toContain('[aria-label="src" i]');
	expect(css).toContain("folder-type-src-opened.svg");
});

test("dotenv files get the dotenv icon, as VS Code's dotenv language does", () => {
	for (const name of [
		".env",
		".env.example",
		".env.access.example",
		"tunnel.env.example",
		"prod.env",
		".flaskenv",
	]) {
		expect(iconOf(getFileIcon(name, false).src)).toBe("file-type-dotenv.svg");
	}
	expect(iconOf(getFileIcon("cypress.env.json", false).src)).toBe(
		"file-type-cypress.svg",
	);
});

test("the file tree gets the same dotenv rule from the sprite", () => {
	const rules = treeIconRules(
		'<svg><symbol id="vsi-file-type-dotenv"></symbol><symbol id="vsi-default-file"></symbol></svg>',
	);
	expect(rules.byFileName[".env"]).toBe("vsi-file-type-dotenv");
	expect(rules.byFileNameContains[".env."]).toBe("vsi-file-type-dotenv");
	expect(rules.byFileExtension.env).toBe("vsi-file-type-dotenv");
	expect(rules.remap.file).toBe("vsi-default-file");
	expect(rules.byFileExtension.ts).toBeUndefined();
});
