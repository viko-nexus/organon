import { spawn } from "node:child_process";
import { chmodSync, lstatSync, mkdirSync } from "node:fs";
import { readdir, readFile, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { basename, dirname, isAbsolute, join } from "node:path";
import { shell } from "electron";
import { parseSshConfigIncludes } from "shared/servers";
import { ORGANON_HOME_DIR } from "../app-environment";
import { createServersService, isSafeSshAlias } from "./servers-service";

export type { ServerReadResult } from "shared/servers";

/** macOS socket paths stop at 104 bytes; %C adds 40. */
const MAX_CONTROL_DIR_LENGTH = 60;

/** A folder only this user can use; refuses a symlink or someone else's folder. */
function privateDir(path: string): string {
	mkdirSync(path, { recursive: true, mode: 0o700 });
	const info = lstatSync(path);
	if (!info.isDirectory() || info.uid !== process.getuid?.()) {
		throw new Error(`Refusing to use ${path} for SSH sockets`);
	}
	chmodSync(path, 0o700);
	return path;
}

function controlDir(): string {
	const preferred = join(
		ORGANON_HOME_DIR ?? join(homedir(), ".organon"),
		"ssh",
	);
	return privateDir(
		preferred.length <= MAX_CONTROL_DIR_LENGTH
			? preferred
			: // os.tmpdir() is under /var/folders on macOS, too long for a socket.
				`/tmp/organon-ssh-${process.getuid?.() ?? 0}`,
	);
}

function expandHome(path: string): string {
	return path.startsWith("~/") ? join(homedir(), path.slice(2)) : path;
}

/** Files an Include names: `~`, paths relative to ~/.ssh, a `*` in the name. */
async function includedFiles(pattern: string): Promise<string[]> {
	const expanded = expandHome(pattern);
	const full = isAbsolute(expanded)
		? expanded
		: join(homedir(), ".ssh", expanded);
	const name = basename(full);
	if (!name.includes("*")) return [full];
	const matcher = new RegExp(
		`^${name.replace(/[.+^${}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*")}$`,
	);
	const entries = await readdir(dirname(full)).catch(() => []);
	return entries
		.filter((entry) => matcher.test(entry))
		.sort()
		.map((entry) => join(dirname(full), entry));
}

async function readSshConfig(): Promise<string> {
	const main = await readFile(join(homedir(), ".ssh", "config"), "utf8").catch(
		() => "",
	);
	const parts = [main];
	for (const pattern of parseSshConfigIncludes(main)) {
		for (const file of await includedFiles(pattern)) {
			parts.push(await readFile(file, "utf8").catch(() => ""));
		}
	}
	return parts.join("\n");
}

export const serversService = createServersService({
	spawn,
	controlDir,
	readConfig: readSshConfig,
});

/**
 * Opens `ssh <alias>` in the Mac's default terminal app. There, ssh may ask
 * the owner to trust a new host key or for a passphrase, which readings never do.
 */
export async function openServerTerminal(alias: string): Promise<void> {
	if (!isSafeSshAlias(alias)) throw new Error("Not a host alias");
	const dir = privateDir(join(controlDir(), "terminal"));
	const file = join(dir, `${alias}.command`);
	await writeFile(file, `#!/bin/sh\nexec ssh -- '${alias}'\n`, { mode: 0o700 });
	const error = await shell.openPath(file);
	if (error) throw new Error(error);
}
