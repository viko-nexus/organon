import {
	access,
	chmod,
	copyFile,
	mkdir,
	readdir,
	readFile,
	writeFile,
} from "node:fs/promises";
import { join } from "node:path";
import {
	hostBlock,
	type NewServer,
	type NewServerProblem,
	newServerProblems,
	parseManagedHosts,
	removeHostBlock,
	withOrganonInclude,
} from "shared/servers";

export class ServerConfigError extends Error {
	constructor(readonly problem: NewServerProblem) {
		super(problem);
	}
}

function stamp(date: Date): string {
	const pad = (value: number) => String(value).padStart(2, "0");
	return `${date.getFullYear()}${pad(date.getMonth() + 1)}${pad(date.getDate())}-${pad(date.getHours())}${pad(date.getMinutes())}${pad(date.getSeconds())}`;
}

async function readOrNull(path: string): Promise<string | null> {
	return readFile(path, "utf8").catch((error: NodeJS.ErrnoException) => {
		if (error.code === "ENOENT") return null;
		throw error;
	});
}

async function exists(path: string): Promise<boolean> {
	return access(path).then(
		() => true,
		() => false,
	);
}

/**
 * Writes the servers added in Organon to ~/.ssh/config.d/organon and puts one
 * Include line for it at the top of ~/.ssh/config, after a backup.
 */
export function createSshConfigWriter(deps: {
	sshDir: string;
	/** Every alias ssh knows now: the config and its Include files. */
	listAliases: () => Promise<string[]>;
	now?: () => Date;
}) {
	const now = deps.now ?? (() => new Date());
	const configPath = join(deps.sshDir, "config");
	const managedDir = join(deps.sshDir, "config.d");
	const managedPath = join(managedDir, "organon");

	async function readManaged(): Promise<string> {
		return (await readOrNull(managedPath)) ?? "";
	}

	async function ensureInclude(): Promise<string | null> {
		const current = await readOrNull(configPath);
		const next = withOrganonInclude(current ?? "");
		if (next === null) return null;
		let backupPath: string | null = null;
		if (current !== null) {
			backupPath = join(deps.sshDir, `config.organon-backup-${stamp(now())}`);
			await copyFile(configPath, backupPath);
			await chmod(backupPath, 0o600);
		}
		await writeFile(configPath, next, { mode: 0o600 });
		return backupPath;
	}

	return {
		configPath,

		/** The config file, created empty when missing, for the owner to edit. */
		async ensureConfig(): Promise<string> {
			await mkdir(deps.sshDir, { recursive: true, mode: 0o700 });
			if (!(await exists(configPath))) {
				await writeFile(configPath, "", { mode: 0o600 });
			}
			return configPath;
		},

		async managed() {
			return parseManagedHosts(await readManaged());
		},

		/** Private keys in ~/.ssh that have a .pub beside them. */
		async keys(): Promise<string[]> {
			const names = await readdir(deps.sshDir).catch(() => [] as string[]);
			const all = new Set(names);
			return names
				.filter((name) => !name.endsWith(".pub") && all.has(`${name}.pub`))
				.sort()
				.map((name) => `~/.ssh/${name}`);
		},

		async add(server: NewServer): Promise<{ backupPath: string | null }> {
			const managed = await readManaged();
			const aliases = [
				...(await deps.listAliases()),
				...parseManagedHosts(managed).map((host) => host.alias),
			];
			const problem = Object.values(newServerProblems(server, aliases))[0];
			if (problem) throw new ServerConfigError(problem);
			if (
				server.identityFile &&
				!(await exists(join(deps.sshDir, server.identityFile.slice(7))))
			) {
				throw new ServerConfigError("key_invalid");
			}
			await mkdir(managedDir, { recursive: true, mode: 0o700 });
			const block = hostBlock(server);
			const text = managed.trim() ? `${managed.trimEnd()}\n\n${block}` : block;
			await writeFile(managedPath, text, { mode: 0o600 });
			return { backupPath: await ensureInclude() };
		},

		/** Removes a server Organon added; the owner's own hosts are not touched. */
		async remove(alias: string): Promise<void> {
			const managed = await readManaged();
			if (!parseManagedHosts(managed).some((host) => host.alias === alias)) {
				throw new ServerConfigError("alias_invalid");
			}
			await writeFile(managedPath, removeHostBlock(managed, alias));
		},
	};
}
