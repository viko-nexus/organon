import { spawn } from "node:child_process";
import { EventEmitter } from "node:events";
import { chmodSync, lstatSync, mkdirSync } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { basename, dirname, isAbsolute, join } from "node:path";
import { msg } from "@lingui/core/macro";
import { i18n } from "@organon/i18n";
import { app, Notification } from "electron";
import { appState } from "main/lib/app-state";
import { getFocusedOrLastWindow } from "main/lib/window-registry/window-registry";
import {
	parseSshConfigHosts,
	parseSshConfigIncludes,
	type ServerAlert,
	type ServerReadResult,
} from "shared/servers";
import { ORGANON_HOME_DIR } from "../app-environment";
import { createServersMonitor } from "./servers-monitor";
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

export type ServersEvent =
	| { type: "reading"; alias: string; result: ServerReadResult }
	| { type: "open"; alias: string };

export const serversEvents = new EventEmitter();

function alertText(alert: ServerAlert): string {
	switch (alert.kind) {
		case "offline": {
			const reason = alert.detail;
			return i18n._(msg({ message: `Unreachable: ${reason}` }));
		}
		case "online":
			return i18n._(msg({ message: "Reachable again" }));
		case "container_failing": {
			const { name, detail } = alert;
			return i18n._(msg({ message: `Container ${name} is ${detail}` }));
		}
		case "container_recovered": {
			const { name } = alert;
			return i18n._(msg({ message: `Container ${name} is healthy again` }));
		}
		case "container_stopped": {
			const { name, detail } = alert;
			return i18n._(
				msg({ message: `Container ${name} stopped (exit ${detail})` }),
			);
		}
		case "web_down": {
			const { name, detail } = alert;
			return i18n._(msg({ message: `${name} is ${detail}` }));
		}
		case "usage_high": {
			const { name, percent } = alert;
			const level =
				alert.level === "critical"
					? i18n._(msg({ message: "critical" }))
					: i18n._(msg({ message: "warning" }));
			return name === "RAM"
				? i18n._(msg({ message: `RAM at ${percent}% (${level})` }))
				: i18n._(msg({ message: `Disk ${name} at ${percent}% (${level})` }));
		}
		case "usage_ok": {
			const { name, percent } = alert;
			return name === "RAM"
				? i18n._(msg({ message: `RAM back to ${percent}%` }))
				: i18n._(msg({ message: `Disk ${name} back to ${percent}%` }));
		}
		case "web_up": {
			const { name } = alert;
			return i18n._(msg({ message: `${name} is running again` }));
		}
	}
}

/** One notification per server and reading; at most four lines. */
function notifyAlerts(alias: string, alerts: ServerAlert[]) {
	if (!Notification.isSupported()) return;
	const lines = alerts.slice(0, 4).map(alertText);
	if (alerts.length > 4) {
		const more = alerts.length - 4;
		lines.push(i18n._(msg({ message: `and ${more} more` })));
	}
	const notification = new Notification({
		title: alias,
		body: lines.join("\n"),
	});
	notification.on("click", () => {
		const window = getFocusedOrLastWindow();
		if (window?.isMinimized()) window.restore();
		window?.show();
		window?.focus();
		serversEvents.emit("event", { type: "open", alias } satisfies ServersEvent);
	});
	notification.show();
}

export const serversMonitor = createServersMonitor({
	settings: () => appState.data.serversState,
	listAliases: () => serversService.list(),
	read: (alias) => serversService.read(alias),
	onReading: (alias, result) =>
		serversEvents.emit("event", {
			type: "reading",
			alias,
			result,
		} satisfies ServersEvent),
	onAlerts: notifyAlerts,
});

export function initServers(): void {
	serversMonitor.sync();
	app.on("before-quit", () => serversMonitor.stop());
}
