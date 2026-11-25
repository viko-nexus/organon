import { afterEach, beforeEach, expect, test } from "bun:test";
import {
	mkdirSync,
	mkdtempSync,
	readdirSync,
	rmSync,
	writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
	createDiskFolder,
	folderNameProblem,
	isEmptyFolder,
	renameDiskFolder,
	trashEmptyFolder,
} from "./disk-folders";

let home: string;
let projects: string;

beforeEach(() => {
	home = mkdtempSync(join(tmpdir(), "organon-folders-"));
	projects = join(home, "Projects");
	mkdirSync(projects);
});

afterEach(() => {
	rmSync(home, { recursive: true, force: true });
});

test("a folder name is one plain path segment", () => {
	expect(folderNameProblem("Client X")).toBeNull();
	for (const bad of ["", "  ", ".", "..", ".hidden", "a/b", "a\\b", "a:b"]) {
		expect(folderNameProblem(bad)).not.toBeNull();
	}
	expect(folderNameProblem("x".repeat(101))).not.toBeNull();
});

test("creates the folder inside the projects folder and refuses one that exists", async () => {
	const path = await createDiskFolder(projects, " Client X ", { home });
	expect(path).toBe(join(projects, "Client X"));
	expect(await isEmptyFolder(path)).toBe(true);
	await expect(
		createDiskFolder(projects, "Client X", { home }),
	).rejects.toThrow("already exists");
});

test("refuses a parent outside the home folder or a name that climbs out", async () => {
	await expect(createDiskFolder(tmpdir(), "x", { home })).rejects.toThrow();
	await expect(createDiskFolder(projects, "../x", { home })).rejects.toThrow();
	await expect(
		createDiskFolder(join(projects, "missing"), "x", { home }),
	).rejects.toThrow();
});

test("a folder holding only .DS_Store counts as empty; one with a file does not", async () => {
	const path = await createDiskFolder(projects, "Empty", { home });
	writeFileSync(join(path, ".DS_Store"), "");
	expect(await isEmptyFolder(path)).toBe(true);
	writeFileSync(join(path, "notes.txt"), "keep me");
	expect(await isEmptyFolder(path)).toBe(false);
});

test("renames an empty folder and refuses a name in use", async () => {
	const path = await createDiskFolder(projects, "Clinet", { home });
	await createDiskFolder(projects, "Taken", { home });
	await expect(renameDiskFolder(path, "Taken", { home })).rejects.toThrow(
		"already exists",
	);
	const renamed = await renameDiskFolder(path, "Client", { home });
	expect(renamed).toBe(join(projects, "Client"));
	expect(await isEmptyFolder(renamed)).toBe(true);
});

test("a change of case only renames the folder itself", async () => {
	const path = await createDiskFolder(projects, "Notes", { home });
	const renamed = await renameDiskFolder(path, "notes", { home });
	expect(renamed).toBe(join(projects, "notes"));
	expect(readdirSync(projects)).toContain("notes");
});

test("moves only an empty folder to the Trash", async () => {
	const trashed: string[] = [];
	const trash = async (path: string) => {
		trashed.push(path);
	};
	const full = await createDiskFolder(projects, "Full", { home });
	writeFileSync(join(full, "README.md"), "x");
	await expect(trashEmptyFolder(full, { home, trash })).rejects.toThrow(
		"not empty",
	);
	const empty = await createDiskFolder(projects, "Empty", { home });
	await trashEmptyFolder(empty, { home, trash });
	expect(trashed).toEqual([empty]);
});
