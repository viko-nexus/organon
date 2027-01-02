import { afterEach, describe, expect, it } from "bun:test";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { stopV1TerminalHostOnBoot } from "./stop-v1-terminal-host";

const dirs: string[] = [];
const pids: number[] = [];

afterEach(() => {
	for (const pid of pids.splice(0)) {
		try {
			process.kill(pid, "SIGKILL");
		} catch {}
	}
	for (const dir of dirs.splice(0))
		rmSync(dir, { recursive: true, force: true });
});

function isAlive(pid: number): boolean {
	try {
		process.kill(pid, 0);
		return true;
	} catch {
		return false;
	}
}

async function waitFor(check: () => boolean): Promise<void> {
	for (let i = 0; i < 100 && !check(); i++) {
		await new Promise((resolve) => setTimeout(resolve, 20));
	}
}

/** A daemon that starts one detached "session" in its own group, like a pty shell. */
async function startFakeDaemon(scriptName: string) {
	const home = mkdtempSync(join(tmpdir(), "v1-host-"));
	dirs.push(home);
	const sessionPidPath = join(home, "session.pid");
	const script = join(home, scriptName);
	writeFileSync(
		script,
		`const { spawn } = require("node:child_process");
const { writeFileSync } = require("node:fs");
const session = spawn("sleep", ["30"], { detached: true, stdio: "ignore" });
writeFileSync(${JSON.stringify(sessionPidPath)}, String(session.pid));
setInterval(() => {}, 1000);
`,
	);
	const daemon = spawn(process.execPath, [script], {
		detached: true,
		stdio: "ignore",
	});
	const daemonPid = daemon.pid as number;
	pids.push(daemonPid);
	writeFileSync(join(home, "terminal-host.pid"), String(daemonPid));
	await waitFor(() => existsSync(sessionPidPath));
	const sessionPid = Number((await Bun.file(sessionPidPath).text()).trim());
	pids.push(sessionPid);
	return { home, daemonPid, sessionPid };
}

describe("stopV1TerminalHostOnBoot", () => {
	it("stops a leftover v1 daemon and its sessions", async () => {
		const { home, daemonPid, sessionPid } =
			await startFakeDaemon("terminal-host.js");

		const stopped = await stopV1TerminalHostOnBoot({
			homeDir: home,
			launcherPath: process.execPath,
		});

		await waitFor(() => !isAlive(daemonPid) && !isAlive(sessionPid));
		expect(stopped).toBeGreaterThanOrEqual(2);
		expect(isAlive(daemonPid)).toBe(false);
		expect(isAlive(sessionPid)).toBe(false);
		expect(existsSync(join(home, "terminal-host.pid"))).toBe(false);
	});

	it("leaves a process that is not a v1 daemon of this app alone", async () => {
		const { home, daemonPid, sessionPid } =
			await startFakeDaemon("pty-daemon.js");

		expect(
			await stopV1TerminalHostOnBoot({
				homeDir: home,
				launcherPath: process.execPath,
			}),
		).toBe(0);
		expect(
			await stopV1TerminalHostOnBoot({
				homeDir: home,
				launcherPath: "/Applications/Other.app/Contents/MacOS/Other",
			}),
		).toBe(0);
		expect(isAlive(daemonPid)).toBe(true);
		expect(isAlive(sessionPid)).toBe(true);
	});

	it("does nothing without a pid file", async () => {
		const home = mkdtempSync(join(tmpdir(), "v1-host-"));
		dirs.push(home);
		expect(await stopV1TerminalHostOnBoot({ homeDir: home })).toBe(0);
	});
});
