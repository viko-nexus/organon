import { isSafeSshAlias } from "./ssh-config";

/** The file Organon writes its servers to, included at the top of ~/.ssh/config. */
export const ORGANON_SSH_INCLUDE = "~/.ssh/config.d/organon";

const NOTE = "# Added by Organon";
const DEFAULT_PORT = 22;

export interface NewServer {
	alias: string;
	/** An IP address or a domain name. */
	hostName: string;
	user?: string;
	port?: number;
	/** A private key in ~/.ssh, written as `~/.ssh/<name>`. */
	identityFile?: string;
}

export type NewServerProblem =
	| "alias_invalid"
	| "alias_taken"
	| "host_invalid"
	| "user_invalid"
	| "port_invalid"
	| "key_invalid";

const HOST_NAME = /^(?:[A-Za-z0-9][A-Za-z0-9.-]{0,252}|[0-9A-Fa-f:]{2,45})$/;
const USER = /^[A-Za-z_][A-Za-z0-9._-]{0,31}$/;
const KEY_FILE = /^~\/\.ssh\/[A-Za-z0-9][A-Za-z0-9._-]{0,99}$/;

export function isSafeKeyFile(path: string): boolean {
	return KEY_FILE.test(path) && !path.endsWith(".pub");
}

/** What is wrong with each field; empty when the server can be added. */
export function newServerProblems(
	server: NewServer,
	existingAliases: string[],
): Partial<Record<keyof NewServer, NewServerProblem>> {
	const problems: Partial<Record<keyof NewServer, NewServerProblem>> = {};
	const taken = new Set(existingAliases.map((alias) => alias.toLowerCase()));
	if (server.alias.length > 64 || !isSafeSshAlias(server.alias)) {
		problems.alias = "alias_invalid";
	} else if (taken.has(server.alias.toLowerCase())) {
		problems.alias = "alias_taken";
	}
	if (!HOST_NAME.test(server.hostName)) problems.hostName = "host_invalid";
	if (server.user && !USER.test(server.user)) problems.user = "user_invalid";
	if (
		server.port !== undefined &&
		(!Number.isInteger(server.port) || server.port < 1 || server.port > 65535)
	) {
		problems.port = "port_invalid";
	}
	if (server.identityFile && !isSafeKeyFile(server.identityFile)) {
		problems.identityFile = "key_invalid";
	}
	return problems;
}

/** A Host block for a server that passed `newServerProblems`. */
export function hostBlock(server: NewServer): string {
	const lines = [NOTE, `Host ${server.alias}`, `  HostName ${server.hostName}`];
	if (server.user) lines.push(`  User ${server.user}`);
	if (server.port && server.port !== DEFAULT_PORT) {
		lines.push(`  Port ${server.port}`);
	}
	if (server.identityFile) {
		lines.push(`  IdentityFile ${server.identityFile}`, "  IdentitiesOnly yes");
	}
	return `${lines.join("\n")}\n`;
}

function includesOrganon(line: string): boolean {
	const match = /^\s*include\s+(.+)$/i.exec(line);
	return (
		!!match?.[1] &&
		match[1]
			.split(/\s+/)
			.some(
				(path) =>
					path === ORGANON_SSH_INCLUDE ||
					path === "config.d/organon" ||
					path.endsWith("/.ssh/config.d/organon"),
			)
	);
}

/**
 * The config with Organon's Include as its first line, or null when it is
 * there. ssh keeps the first value it reads, so the line must come before any
 * `Host *` defaults.
 */
export function withOrganonInclude(config: string): string | null {
	if (config.split(/\r?\n/).some(includesOrganon)) return null;
	const line = `Include ${ORGANON_SSH_INCLUDE}\n`;
	return config.trim() ? `${line}\n${config}` : line;
}

function isBlockStart(line: string): boolean {
	return /^\s*(host|match)\s/i.test(line);
}

/** Removes one server's Host block, and its note, from Organon's file. */
export function removeHostBlock(text: string, alias: string): string {
	const lines = text.split("\n");
	const kept: string[] = [];
	let skipping = false;
	for (const line of lines) {
		// A note belongs to the block after it.
		if (line === NOTE) skipping = false;
		if (isBlockStart(line)) {
			skipping = line.trim().split(/\s+/).slice(1).join(" ") === alias;
			if (skipping && kept.at(-1) === NOTE) kept.pop();
			if (skipping) continue;
		}
		if (!skipping) kept.push(line);
	}
	const result = kept
		.join("\n")
		.replace(/\n{3,}/g, "\n\n")
		.trim();
	return result ? `${result}\n` : "";
}

/** The servers in Organon's own file, with the key each one uses. */
export function parseManagedHosts(
	text: string,
): Array<{ alias: string; identityFile: string | null }> {
	const hosts: Array<{ alias: string; identityFile: string | null }> = [];
	for (const line of text.split(/\r?\n/)) {
		const host = /^\s*host\s+(\S+)\s*$/i.exec(line);
		if (host?.[1]) {
			hosts.push({ alias: host[1], identityFile: null });
			continue;
		}
		const key = /^\s*identityfile\s+(\S+)\s*$/i.exec(line);
		const current = hosts.at(-1);
		if (key?.[1] && current) current.identityFile = key[1];
	}
	return hosts;
}

/**
 * Installs the public key on a server; ssh asks for the password in the
 * terminal. `~` is left unquoted so the shell expands it.
 */
export function sshCopyIdCommand(
	alias: string,
	identityFile: string | null,
): string | null {
	if (!isSafeSshAlias(alias)) return null;
	if (identityFile === null) return `ssh-copy-id -- '${alias}'`;
	return isSafeKeyFile(identityFile)
		? `ssh-copy-id -i ${identityFile}.pub -- '${alias}'`
		: null;
}
