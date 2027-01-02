// Starts the daemon under test: the command in PTY_DAEMON_TEST_COMMAND runs as
// a child process (`--socket=` and `--buffer-bytes=` appended), so these suites
// pin any daemon that speaks wire protocol v2, e.g. "organon-next-host pty-daemon".

import * as childProcess from "node:child_process";
import * as fs from "node:fs";
import * as net from "node:net";

// shortcut: split on whitespace without a shell, so no quoting; wrap a
// command whose path has spaces in a script.
function daemonArgvFromEnv(): [string, ...string[]] {
	const [command, ...args] = (process.env.PTY_DAEMON_TEST_COMMAND ?? "")
		.trim()
		.split(/\s+/)
		.filter(Boolean);
	if (!command) {
		throw new Error(
			'set PTY_DAEMON_TEST_COMMAND to the daemon under test, e.g. "organon-next-host pty-daemon"',
		);
	}
	return [command, ...args];
}
const [daemonCommand, ...daemonArgs] = daemonArgvFromEnv();

export interface TestDaemon {
	socketPath: string;
	close(): Promise<void>;
}

export interface DaemonOptions {
	socketPath: string;
	daemonVersion: string;
	bufferCap?: number;
	outboundBufferCap?: number;
	outboundPauseThreshold?: number;
	pausedConnTimeoutMs?: number;
}

const LIMIT_FLAGS = {
	outboundBufferCap: "--outbound-buffer-cap",
	outboundPauseThreshold: "--outbound-pause-threshold",
	pausedConnTimeoutMs: "--paused-conn-timeout-ms",
} as const;

export async function startDaemon(opts: DaemonOptions): Promise<TestDaemon> {
	const limits = Object.entries(LIMIT_FLAGS).flatMap(([key, flag]) => {
		const value = opts[key as keyof typeof LIMIT_FLAGS];
		return value === undefined ? [] : [`${flag}=${value}`];
	});
	const child = await spawnDaemonProcess(
		opts.socketPath,
		opts.bufferCap,
		{ ORGANON_PTY_DAEMON_VERSION: opts.daemonVersion },
		limits,
	);
	return {
		socketPath: opts.socketPath,
		close: async () => {
			if (!(await stopChild(child, "SIGTERM"))) {
				await stopChild(child, "SIGKILL");
			}
			fs.rmSync(opts.socketPath, { force: true });
		},
	};
}

/** Spawns the daemon on `socketPath` and resolves once the socket accepts connections. */
export async function spawnDaemonProcess(
	socketPath: string,
	bufferBytes?: number,
	env: NodeJS.ProcessEnv = {},
	extraArgs: string[] = [],
): Promise<childProcess.ChildProcess> {
	const command = daemonCommand;
	const args = [...daemonArgs];
	args.push(`--socket=${socketPath}`);
	if (bufferBytes !== undefined) args.push(`--buffer-bytes=${bufferBytes}`);
	args.push(...extraArgs);
	const child = childProcess.spawn(command, args, {
		stdio: ["ignore", "pipe", "pipe"],
		env: { ...process.env, NODE_ENV: "test", ...env },
	});
	child.stderr?.on("data", (chunk) => {
		process.stderr.write(`[daemon-stderr] ${chunk}`);
	});
	let exited = false;
	child.once("exit", () => {
		exited = true;
	});

	const deadline = Date.now() + 5000;
	while (Date.now() < deadline && !exited) {
		if (fs.existsSync(socketPath) && (await canConnect(socketPath))) {
			return child;
		}
		await new Promise((r) => setTimeout(r, 50));
	}
	const status = exited
		? `exited with code ${child.exitCode}, signal ${child.signalCode}`
		: "still running, killed";
	await stopChild(child, "SIGKILL");
	fs.rmSync(socketPath, { force: true });
	throw new Error(
		`daemon ${command} did not accept connections on ${socketPath} (${status})`,
	);
}

/** Sends `signal` and resolves whether the child exited within 2 s. */
function stopChild(
	child: childProcess.ChildProcess,
	signal: NodeJS.Signals,
): Promise<boolean> {
	if (child.exitCode !== null || child.signalCode !== null) {
		return Promise.resolve(true);
	}
	return new Promise((resolve) => {
		const timer = setTimeout(() => resolve(false), 2000);
		child.once("exit", () => {
			clearTimeout(timer);
			resolve(true);
		});
		child.kill(signal);
	});
}

function canConnect(socketPath: string): Promise<boolean> {
	return new Promise((resolve) => {
		const s = net.createConnection({ path: socketPath });
		const t = setTimeout(() => {
			s.destroy();
			resolve(false);
		}, 200);
		s.once("connect", () => {
			clearTimeout(t);
			s.end();
			resolve(true);
		});
		s.once("error", () => {
			clearTimeout(t);
			resolve(false);
		});
	});
}
