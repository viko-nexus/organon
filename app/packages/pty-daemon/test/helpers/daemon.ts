// Starts the daemon under test. With PTY_DAEMON_TEST_COMMAND unset it is the
// in-process Node Server; with it set, that command runs as a child process
// (`--socket=` and `--buffer-bytes=` appended), so the same suites pin
// another daemon that speaks wire protocol v2.

import * as childProcess from "node:child_process";
import * as fs from "node:fs";
import * as net from "node:net";
import { Server, type ServerOptions } from "../../src/Server/index.ts";

// shortcut: split on whitespace without a shell, so no quoting; wrap a
// command whose path has spaces in a script.
const externalCommand = process.env.PTY_DAEMON_TEST_COMMAND?.trim();
const externalArgv = externalCommand ? externalCommand.split(/\s+/) : null;

export const EXTERNAL_DAEMON = externalArgv !== null;

/** `skip` value for tests that need the in-process Node daemon. */
export function nodeOnly(reason: string): string | false {
	return EXTERNAL_DAEMON ? `PTY_DAEMON_TEST_COMMAND is set: ${reason}` : false;
}

export interface TestDaemon {
	socketPath: string;
	close(): Promise<void>;
}

// The flow-control limits ride as flags (`main.ts`'s `LIMIT_FLAGS`).
const LIMIT_FLAGS = {
	outboundBufferCap: "--outbound-buffer-cap",
	outboundPauseThreshold: "--outbound-pause-threshold",
	pausedConnTimeoutMs: "--paused-conn-timeout-ms",
} as const;

const EXTERNAL_OPTIONS = new Set([
	"socketPath",
	"daemonVersion",
	"bufferCap",
	...Object.keys(LIMIT_FLAGS),
]);

export async function startDaemon(opts: ServerOptions): Promise<TestDaemon> {
	if (!externalArgv) {
		const server = new Server(opts);
		await server.listen();
		return { socketPath: opts.socketPath, close: () => server.close() };
	}
	const unsupported = Object.keys(opts).filter((k) => !EXTERNAL_OPTIONS.has(k));
	if (unsupported.length > 0) {
		throw new Error(
			`external daemon cannot take ${unsupported.join(", ")}; skip this test with nodeOnly()`,
		);
	}
	const limits = Object.entries(LIMIT_FLAGS).flatMap(([key, flag]) => {
		const value = opts[key as keyof typeof LIMIT_FLAGS];
		return value === undefined ? [] : [`${flag}=${value}`];
	});
	const child = await spawnDaemonProcess(
		externalArgv,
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

/**
 * Spawns `argv` as a daemon on `socketPath` and resolves once the socket
 * accepts connections. Defaults to the external command when one is set.
 */
export async function spawnDaemonProcess(
	argv: string[],
	socketPath: string,
	bufferBytes?: number,
	env: NodeJS.ProcessEnv = {},
	extraArgs: string[] = [],
): Promise<childProcess.ChildProcess> {
	const [command, ...args] = externalArgv ?? argv;
	if (!command) throw new Error("empty daemon command");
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
