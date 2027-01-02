import type { HostServiceClient } from "renderer/lib/host-service-client";
import type {
	CommandTransport,
	TerminalSize,
} from "../createCommandSession/createCommandSession";

type CommandSessions = Pick<
	HostServiceClient["terminal"],
	"createCommandSession" | "killCommandSession"
>;

export interface HostCommandDeps {
	/** The local host's URL once it is up, or null when it did not come up. */
	waitForHostUrl(): Promise<string | null>;
	sessions(hostUrl: string): CommandSessions;
	wsToken(hostUrl: string): string | null;
	createSocket(url: string): WebSocket;
	/** Shown when the host is not up. */
	hostDownMessage: string;
}

type Handlers = Parameters<CommandTransport["subscribe"]>[0];

/**
 * A command session on the Rust host: created over tRPC, then attached over the
 * terminal socket. The host keeps output from before the attach and sends it on
 * attach, so the socket opens after the create resolves.
 */
export function hostCommandTransport({
	command,
	cwd,
	deps,
}: {
	command?: string;
	cwd?: string;
	deps: HostCommandDeps;
}): CommandTransport {
	let handlers: Handlers | null = null;
	let socket: WebSocket | null = null;
	let socketOpen = false;
	// Kept until an opened socket closes: the host kills a session only once a socket attached.
	let session: { hostUrl: string; terminalId: string } | null = null;
	const decoder = new TextDecoder();
	const send = (message: Record<string, unknown>) =>
		socket?.send(JSON.stringify(message));
	// The host kills a command session when its last socket closes.
	const closeSocket = () => {
		const current = socket;
		socket = null;
		if (socketOpen) session = null;
		socketOpen = false;
		current?.close();
	};

	const onMessage = (data: unknown) => {
		if (data instanceof ArrayBuffer) {
			handlers?.onData({
				type: "data",
				data: decoder.decode(new Uint8Array(data), { stream: true }),
			});
			return;
		}
		if (typeof data !== "string") return;
		let message: {
			type?: string;
			exitCode?: number;
			signal?: number | null;
			message?: string;
		};
		try {
			message = JSON.parse(data);
		} catch {
			return;
		}
		if (message.type === "exit") {
			handlers?.onData({
				type: "exit",
				exitCode: message.exitCode ?? 0,
				signal: message.signal ?? undefined,
			});
		} else if (message.type === "error") {
			handlers?.onData({ type: "error", error: message.message ?? "" });
		} else if (message.type === "ping") {
			send({ type: "pong" });
		}
	};

	const attach = (hostUrl: string, terminalId: string) =>
		new Promise<void>((resolve, reject) => {
			const url = new URL(
				`${hostUrl}/terminal/${encodeURIComponent(terminalId)}`,
			);
			url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
			const token = deps.wsToken(hostUrl);
			if (token) url.searchParams.set("token", token);
			const next = deps.createSocket(url.toString());
			next.binaryType = "arraybuffer";
			socket = next;
			let opened = false;
			next.onopen = () => {
				opened = true;
				if (socket === next) socketOpen = true;
				resolve();
			};
			next.onmessage = (event) => {
				if (socket === next) onMessage(event.data);
			};
			next.onclose = (event) => {
				if (!opened) reject(new Error(event.reason || "socket closed"));
				if (socket !== next) return;
				socket = null;
				socketOpen = false;
				if (opened) session = null;
				handlers?.onData({
					type: "disconnect",
					reason: event.reason || "socket closed",
				});
			};
		});

	const kill = async () => {
		if (socketOpen) {
			send({ type: "dispose" });
			closeSocket();
			return;
		}
		closeSocket();
		const current = session;
		session = null;
		if (!current) return;
		await deps
			.sessions(current.hostUrl)
			.killCommandSession.mutate({ terminalId: current.terminalId })
			.catch(() => {});
	};

	return {
		subscribe(next) {
			handlers = next;
			next.onStarted();
			return {
				unsubscribe() {
					handlers = null;
					void kill();
				},
			};
		},
		async create(size: TerminalSize) {
			const hostUrl = await deps.waitForHostUrl();
			if (!hostUrl) throw new Error(deps.hostDownMessage);
			const { terminalId } = await deps
				.sessions(hostUrl)
				.createCommandSession.mutate({ command, cwd, ...size });
			session = { hostUrl, terminalId };
			if (!handlers) return;
			await attach(hostUrl, terminalId);
			if (!handlers) closeSocket();
		},
		async write(data) {
			send({ type: "input", data });
		},
		async resize(size) {
			send({ type: "resize", ...size });
		},
		kill,
	};
}
