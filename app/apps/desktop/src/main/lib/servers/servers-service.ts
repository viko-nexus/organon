import type {
	ChildProcessWithoutNullStreams,
	spawn as nodeSpawn,
} from "node:child_process";
import {
	classifySshFailure,
	isSafeSshAlias,
	parseServerReading,
	parseSshConfigHosts,
	parseSshResolvedHostName,
	SERVER_READING_SCRIPT,
	type ServerReadResult,
} from "shared/servers";

export type { ServerReadResult } from "shared/servers";

/** Git hosting is reached over SSH, but there is no server to watch there. */
const GIT_HOSTS = new Set([
	"github.com",
	"gitlab.com",
	"bitbucket.org",
	"ssh.dev.azure.com",
	"codeberg.org",
]);

const READ_TIMEOUT_MS = 30_000;
const HOST_NAME_TIMEOUT_MS = 5_000;
const MAX_OUTPUT_BYTES = 256 * 1024;

/**
 * The system ssh, so the owner's own config, agent, ProxyJump and
 * known_hosts apply. Never prompts (BatchMode), refuses unknown or changed
 * host keys, and keeps one connection per server open between readings.
 */
export function sshReadingArgs(alias: string, controlDir: string): string[] {
	return [
		"-o",
		"BatchMode=yes",
		"-o",
		"StrictHostKeyChecking=yes",
		"-o",
		"ConnectTimeout=10",
		"-o",
		"ServerAliveInterval=15",
		"-o",
		"ControlMaster=auto",
		"-o",
		`ControlPath=${controlDir}/%C`,
		"-o",
		"ControlPersist=120",
		"--",
		alias,
		"sh -s",
	];
}

export function createServersService(deps: {
	spawn: typeof nodeSpawn;
	/** Folder for the shared-connection sockets; kept short for macOS. */
	controlDir: () => string;
	/** The text of ~/.ssh/config with its Include files appended. */
	readConfig: () => Promise<string>;
	now?: () => number;
}) {
	const now = deps.now ?? Date.now;

	function read(alias: string): Promise<ServerReadResult> {
		if (!isSafeSshAlias(alias)) {
			return Promise.resolve({ status: "error", message: "Not a host alias" });
		}
		return new Promise((resolve) => {
			const child = deps.spawn(
				"ssh",
				sshReadingArgs(alias, deps.controlDir()),
			) as ChildProcessWithoutNullStreams;
			let stdout = "";
			let stderr = "";
			let settled = false;
			const finish = (result: ServerReadResult) => {
				if (settled) return;
				settled = true;
				clearTimeout(timer);
				resolve(result);
			};
			const timer = setTimeout(() => {
				child.kill();
				finish({ status: "unreachable", message: "No answer within 30 s" });
			}, READ_TIMEOUT_MS);
			child.stdout.on("data", (chunk) => {
				if (stdout.length < MAX_OUTPUT_BYTES) stdout += String(chunk);
			});
			child.stderr.on("data", (chunk) => {
				if (stderr.length < MAX_OUTPUT_BYTES) stderr += String(chunk);
			});
			child.on("error", (error: Error) =>
				finish({ status: "error", message: error.message }),
			);
			child.on("close", (code: number | null) => {
				if (code === 0) {
					finish({
						status: "ok",
						reading: parseServerReading(stdout),
						readAt: now(),
					});
					return;
				}
				finish({
					status: classifySshFailure(code, stderr),
					message: stderr.trim().split(/\r?\n/).slice(-3).join("\n"),
				});
			});
			child.stdin.end(SERVER_READING_SCRIPT);
		});
	}

	/** The address an alias connects to, read from the config; never connects. */
	function hostName(alias: string): Promise<string | null> {
		if (!isSafeSshAlias(alias)) return Promise.resolve(null);
		return new Promise((resolve) => {
			const child = deps.spawn("ssh", [
				"-G",
				"--",
				alias,
			]) as ChildProcessWithoutNullStreams;
			let stdout = "";
			let settled = false;
			const finish = (value: string | null) => {
				if (settled) return;
				settled = true;
				clearTimeout(timer);
				resolve(value);
			};
			const timer = setTimeout(() => {
				child.kill();
				finish(null);
			}, HOST_NAME_TIMEOUT_MS);
			child.stdout.on("data", (chunk) => {
				if (stdout.length < MAX_OUTPUT_BYTES) stdout += String(chunk);
			});
			child.stderr.on("data", () => {});
			child.on("error", () => finish(null));
			child.on("close", (code: number | null) =>
				finish(code === 0 ? parseSshResolvedHostName(stdout) : null),
			);
			child.stdin.end();
		});
	}

	return {
		read,
		hostName,
		async list(): Promise<string[]> {
			return parseSshConfigHosts(await deps.readConfig()).filter(
				(alias) => !GIT_HOSTS.has(alias.toLowerCase()),
			);
		},
	};
}

export { isSafeSshAlias } from "shared/servers";
