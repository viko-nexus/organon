import { accessSync, constants } from "node:fs";
import { homedir } from "node:os";
import { delimiter, join } from "node:path";

const APP_BUNDLE_BINARY = "LibreOffice.app/Contents/MacOS/soffice";

// An app opened from Finder gets a short PATH without Homebrew.
const FALLBACK_BIN_DIRS = ["/opt/homebrew/bin", "/usr/local/bin"];

function defaultIsExecutable(path: string): boolean {
	try {
		accessSync(path, constants.X_OK);
		return true;
	} catch {
		return false;
	}
}

export function findSoffice({
	pathEnv = process.env.PATH ?? "",
	home = homedir(),
	isExecutable = defaultIsExecutable,
}: {
	pathEnv?: string;
	home?: string;
	isExecutable?: (path: string) => boolean;
} = {}): string | null {
	const pathDirs = pathEnv.split(delimiter).filter(Boolean);
	const candidates = [
		join("/Applications", APP_BUNDLE_BINARY),
		join(home, "Applications", APP_BUNDLE_BINARY),
		...[...pathDirs, ...FALLBACK_BIN_DIRS].map((dir) => join(dir, "soffice")),
	];
	return candidates.find((path) => isExecutable(path)) ?? null;
}
