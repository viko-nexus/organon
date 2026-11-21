import { spawn } from "node:child_process";
import { chmodSync, lstatSync, mkdirSync } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { basename, dirname, isAbsolute, join } from "node:path";
import { parseSshConfigHosts, parseSshConfigIncludes } from "shared/servers";
import { ORGANON_HOME_DIR } from "../app-environment";
import { createServersService } from "./servers-service";
import { createSshConfigWriter } from "./ssh-config-writer";

export type { ServerReadResult } from "shared/servers";
export { ServerConfigError } from "./ssh-config-writer";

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

/** Where Claude Code starts for a server chat: an empty folder of Organon's. */
export function serverChatDir(): string {
	return privateDir(
		join(ORGANON_HOME_DIR ?? join(homedir(), ".organon"), "server-chats"),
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

export const sshConfigWriter = createSshConfigWriter({
	sshDir: join(homedir(), ".ssh"),
	listAliases: async () => parseSshConfigHosts(await readSshConfig()),
});
