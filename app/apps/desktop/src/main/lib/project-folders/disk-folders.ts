import { lstat, mkdir, readdir, rename } from "node:fs/promises";
import { homedir } from "node:os";
import {
	basename,
	dirname,
	isAbsolute,
	join,
	relative,
	resolve,
} from "node:path";

/**
 * Folders the sidebar's "New folder" makes on disk (D-67). Every path stays
 * inside the home folder, and only an empty folder is renamed or trashed, so a
 * project's repository can never be moved or deleted from here.
 */

const MAX_NAME_LENGTH = 100;
/** Finder leaves this in any folder it has shown; it does not make one "full". */
const IGNORED_ENTRIES = new Set([".DS_Store"]);

interface Options {
	home?: string;
}

/** Why a name cannot be a folder name, or null when it can. */
export function folderNameProblem(raw: string): string | null {
	const name = raw.trim();
	if (name === "") return "Enter a folder name.";
	if (name.length > MAX_NAME_LENGTH) {
		return `A folder name can be at most ${MAX_NAME_LENGTH} characters.`;
	}
	if (name === "." || name === "..") return "That name is not allowed.";
	if (name.startsWith(".")) return "A folder name cannot start with a dot.";
	if (/[/\\:\0]/.test(name)) {
		return "A folder name cannot contain / \\ or :";
	}
	return null;
}

function insideHome(path: string, home: string): boolean {
	const fromHome = relative(resolve(home), resolve(path));
	return fromHome !== "" && !fromHome.startsWith("..") && !isAbsolute(fromHome);
}

async function assertDirectoryInHome(path: string, home: string) {
	if (!isAbsolute(path) || !insideHome(path, home)) {
		throw new Error("Folders can only be changed inside your home folder.");
	}
	const stats = await lstat(path).catch(() => null);
	if (!stats?.isDirectory()) throw new Error(`No folder at ${path}.`);
}

async function assertFree(path: string) {
	if (await lstat(path).catch(() => null)) {
		throw new Error(`A folder named "${basename(path)}" already exists here.`);
	}
}

function checkedName(raw: string): string {
	const problem = folderNameProblem(raw);
	if (problem) throw new Error(problem);
	return raw.trim();
}

async function isSameEntry(a: string, b: string): Promise<boolean> {
	const [first, second] = await Promise.all([
		lstat(a).catch(() => null),
		lstat(b).catch(() => null),
	]);
	return (
		first !== null &&
		second !== null &&
		first.dev === second.dev &&
		first.ino === second.ino
	);
}

/** True when the folder holds nothing, or only Finder's .DS_Store. */
export async function isEmptyFolder(path: string): Promise<boolean> {
	const entries = await readdir(path);
	return entries.every((entry) => IGNORED_ENTRIES.has(entry));
}

/** Makes `name` inside `parentPath` and returns its path. */
export async function createDiskFolder(
	parentPath: string,
	rawName: string,
	{ home = homedir() }: Options = {},
): Promise<string> {
	const name = checkedName(rawName);
	await assertDirectoryInHome(parentPath, home);
	const path = join(parentPath, name);
	await assertFree(path);
	await mkdir(path);
	return path;
}

/** Renames an empty folder in place and returns its new path. */
export async function renameDiskFolder(
	path: string,
	rawName: string,
	{ home = homedir() }: Options = {},
): Promise<string> {
	const name = checkedName(rawName);
	await assertDirectoryInHome(path, home);
	if (!(await isEmptyFolder(path))) {
		throw new Error("The folder is not empty, so it keeps its name on disk.");
	}
	const target = join(dirname(path), name);
	if (target === path) return path;
	// On a case-insensitive disk, "notes" finds "Notes" itself: a change of
	// case only is a rename of this folder, not a clash with another one.
	if (!(await isSameEntry(path, target))) await assertFree(target);
	await rename(path, target);
	return target;
}

/** Moves an empty folder to the Trash, where it can be put back. */
export async function trashEmptyFolder(
	path: string,
	{
		home = homedir(),
		trash,
	}: Options & { trash: (path: string) => Promise<void> },
): Promise<void> {
	await assertDirectoryInHome(path, home);
	if (!(await isEmptyFolder(path))) {
		throw new Error(
			"The folder is not empty. Move or delete what is inside it first.",
		);
	}
	await trash(path);
}
