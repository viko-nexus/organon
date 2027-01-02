import { execFile } from "node:child_process";
import { readFileSync } from "node:fs";
import { rm } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
import { ORGANON_HOME_DIR } from "main/lib/app-environment";

const run = promisify(execFile);
const PS_TIMEOUT_MS = 5_000;
const TERM_GRACE_MS = 1_500;
const KILL_GRACE_MS = 500;

interface ProcessRow {
	pid: number;
	ppid: number;
	pgid: number;
}

export interface StopV1TerminalHostOptions {
	homeDir?: string;
	/** The binary the v1 client spawned the daemon with: this app's own. */
	launcherPath?: string;
}

/**
 * No UI uses the v1 terminal host any more, so a daemon left from an older
 * build runs its shells unseen. Stops it and every session under it. Only a
 * daemon this app home recorded and this app's own binary launched is
 * touched, never the Rust pty daemon or another app's daemon.
 */
export async function stopV1TerminalHostOnBoot({
	homeDir = ORGANON_HOME_DIR,
	launcherPath = process.execPath,
}: StopV1TerminalHostOptions = {}): Promise<number> {
	const pidPath = join(homeDir, "terminal-host.pid");
	try {
		let pid: number;
		try {
			pid = Number(readFileSync(pidPath, "utf8").trim());
		} catch {
			return 0;
		}
		if (!Number.isInteger(pid) || pid <= 1 || !isAlive(pid)) {
			await rm(pidPath, { force: true });
			return 0;
		}
		const command = await commandOf(pid);
		if (!command || !isV1DaemonCommand(command, launcherPath)) return 0;

		const table = await readProcessTable();
		const tree = collectTree(pid, table);
		const protectedPgids = ancestorPgids(table);
		const pgids = new Set(
			table
				.filter((row) => tree.has(row.pid) && row.pgid > 1)
				.map((row) => row.pgid)
				.filter((pgid) => !protectedPgids.has(pgid)),
		);
		tree.delete(process.pid);

		signalAll(pgids, tree, "SIGTERM");
		if (!(await waitForExit(tree, TERM_GRACE_MS))) {
			signalAll(pgids, tree, "SIGKILL");
			await waitForExit(tree, KILL_GRACE_MS);
		}
		await rm(pidPath, { force: true });
		console.log(
			`[terminal-host] Stopped a leftover v1 daemon and ${tree.size - 1} process(es) under it`,
		);
		return tree.size;
	} catch (error) {
		console.warn("[terminal-host] Could not stop a leftover v1 daemon:", error);
		return 0;
	}
}

/** `<launcher> <script>`, where the script itself is terminal-host.js. */
export function isV1DaemonCommand(
	command: string,
	launcherPath: string,
): boolean {
	if (!command.startsWith(`${launcherPath} `)) return false;
	// shortcut: ps joins argv with spaces, so a script path with a space is cut here; the v1 client never had one.
	const script = command.slice(launcherPath.length + 1).split(" ")[0] ?? "";
	return script.endsWith("/terminal-host.js");
}

async function commandOf(pid: number): Promise<string | null> {
	try {
		const { stdout } = await run(
			"ps",
			["-ww", "-p", String(pid), "-o", "command="],
			{ timeout: PS_TIMEOUT_MS },
		);
		return stdout.trim() || null;
	} catch {
		return null;
	}
}

async function readProcessTable(): Promise<ProcessRow[]> {
	const { stdout } = await run("ps", ["-axo", "pid=,ppid=,pgid="], {
		timeout: PS_TIMEOUT_MS,
	});
	return stdout
		.split("\n")
		.map((line) => line.trim().split(/\s+/).map(Number))
		.filter((fields) => fields.length === 3 && fields.every(Number.isInteger))
		.map(([pid, ppid, pgid]) => ({ pid, ppid, pgid }) as ProcessRow);
}

function collectTree(rootPid: number, table: ProcessRow[]): Set<number> {
	const tree = new Set([rootPid]);
	for (const pid of tree) {
		for (const row of table) {
			if (row.ppid === pid) tree.add(row.pid);
		}
	}
	return tree;
}

/** Our own group and our ancestors' groups: one killpg there would take out this app or its terminal. */
function ancestorPgids(table: ProcessRow[]): Set<number> {
	const byPid = new Map(table.map((row) => [row.pid, row]));
	const pgids = new Set<number>();
	const seen = new Set<number>();
	let cursor = byPid.get(process.pid);
	while (cursor && cursor.pid > 1 && !seen.has(cursor.pid)) {
		seen.add(cursor.pid);
		pgids.add(cursor.pgid);
		cursor = byPid.get(cursor.ppid);
	}
	return pgids;
}

function signalAll(
	pgids: Set<number>,
	pids: Set<number>,
	signal: NodeJS.Signals,
): void {
	for (const id of [...[...pgids].map((pgid) => -pgid), ...pids]) {
		try {
			process.kill(id, signal);
		} catch {
			// Already gone.
		}
	}
}

async function waitForExit(
	pids: Set<number>,
	timeoutMs: number,
): Promise<boolean> {
	const deadline = Date.now() + timeoutMs;
	for (;;) {
		if (![...pids].some(isAlive)) return true;
		if (Date.now() >= deadline) return false;
		await new Promise((resolve) => setTimeout(resolve, 50));
	}
}

function isAlive(pid: number): boolean {
	try {
		process.kill(pid, 0);
		return true;
	} catch (error) {
		return (error as NodeJS.ErrnoException).code === "EPERM";
	}
}
