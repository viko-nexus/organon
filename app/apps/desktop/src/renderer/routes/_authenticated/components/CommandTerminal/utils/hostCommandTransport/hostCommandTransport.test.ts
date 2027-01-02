import { expect, mock, test } from "bun:test";
import { createCommandSession } from "../createCommandSession";
import {
	type HostCommandDeps,
	hostCommandTransport,
} from "./hostCommandTransport";

class FakeSocket {
	binaryType = "blob";
	sent: unknown[] = [];
	closed = false;
	onopen: (() => void) | null = null;
	onmessage: ((event: { data: unknown }) => void) | null = null;
	onclose: ((event: { reason: string }) => void) | null = null;
	constructor(readonly url: string) {}
	send(data: string) {
		this.sent.push(JSON.parse(data));
	}
	close() {
		this.closed = true;
	}
}

function setup({ hostUrl = "http://127.0.0.1:4890" as string | null } = {}) {
	const sockets: FakeSocket[] = [];
	let resolveCreate!: (value: { terminalId: string; status: "active" }) => void;
	const createCommandSessionMutate = mock(
		(_input: unknown) =>
			new Promise<{ terminalId: string; status: "active" }>((resolve) => {
				resolveCreate = resolve;
			}),
	);
	const killCommandSessionMutate = mock(async (_input: unknown) => ({
		terminalId: "cmd-1",
		status: "disposed" as const,
	}));
	const deps = {
		waitForHostUrl: async () => hostUrl,
		sessions: () => ({
			createCommandSession: { mutate: createCommandSessionMutate },
			killCommandSession: { mutate: killCommandSessionMutate },
		}),
		wsToken: () => "secret",
		createSocket: (url: string) => {
			const socket = new FakeSocket(url);
			sockets.push(socket);
			return socket as unknown as WebSocket;
		},
		hostDownMessage: "Host service is not running",
	} as unknown as HostCommandDeps;
	const onOutput = mock((_data: string) => {});
	const onExit = mock((_code: number | null) => {});
	const onError = mock((_error: unknown) => {});
	const session = createCommandSession({
		transport: hostCommandTransport({ command: "gh auth login", deps }),
		size: { cols: 80, rows: 24 },
		onOutput,
		onExit,
		onError,
	});
	return {
		session,
		sockets,
		resolveCreate: (terminalId = "cmd-1") =>
			resolveCreate({ terminalId, status: "active" }),
		createCommandSessionMutate,
		killCommandSessionMutate,
		onOutput,
		onExit,
		onError,
	};
}

const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

test("creates the session, then attaches and relays input, output and the exit code", async () => {
	const t = setup();
	t.session.write("queued");
	await settle();
	expect(t.createCommandSessionMutate).toHaveBeenCalledWith({
		command: "gh auth login",
		cwd: undefined,
		cols: 80,
		rows: 24,
	});
	expect(t.sockets).toHaveLength(0);
	t.resolveCreate();
	await settle();
	const [socket] = t.sockets;
	expect(socket?.url).toBe("ws://127.0.0.1:4890/terminal/cmd-1?token=secret");
	expect(socket?.binaryType).toBe("arraybuffer");
	socket?.onopen?.();
	await settle();
	expect(socket?.sent).toEqual([
		{ type: "resize", cols: 80, rows: 24 },
		{ type: "input", data: "queued" },
	]);
	socket?.onmessage?.({
		data: new TextEncoder().encode("Paste code > ").buffer,
	});
	socket?.onmessage?.({ data: '{"type":"ping"}' });
	socket?.onmessage?.({ data: '{"type":"exit","exitCode":3,"signal":null}' });
	expect(t.onOutput).toHaveBeenCalledWith("Paste code > ");
	expect(socket?.sent.at(-1)).toEqual({ type: "pong" });
	expect(t.onExit).toHaveBeenCalledWith(3);
	t.session.dispose();
	expect(socket?.closed).toBe(true);
});

test("a host that is not up ends the session with a clear error", async () => {
	const t = setup({ hostUrl: null });
	await settle();
	expect(t.createCommandSessionMutate).not.toHaveBeenCalled();
	expect(t.onExit).toHaveBeenCalledWith(null);
	expect((t.onError.mock.calls[0]?.[0] as Error).message).toBe(
		"Host service is not running",
	);
});

test("closing during creation kills the new session without attaching", async () => {
	const t = setup();
	await settle();
	t.session.dispose();
	t.resolveCreate("cmd-2");
	await settle();
	expect(t.sockets).toHaveLength(0);
	expect(t.killCommandSessionMutate).toHaveBeenCalledWith({
		terminalId: "cmd-2",
	});
	expect(t.onExit).not.toHaveBeenCalled();
});

test("closing while the socket connects kills the session over tRPC", async () => {
	const t = setup();
	await settle();
	t.resolveCreate("cmd-3");
	await settle();
	expect(t.sockets).toHaveLength(1);
	t.session.dispose();
	await settle();
	expect(t.sockets[0]?.closed).toBe(true);
	expect(t.killCommandSessionMutate).toHaveBeenCalledWith({
		terminalId: "cmd-3",
	});
});

test("closing an attached session disposes it over the socket only", async () => {
	const t = setup();
	await settle();
	t.resolveCreate();
	await settle();
	t.sockets[0]?.onopen?.();
	await settle();
	t.session.dispose();
	await settle();
	expect(t.sockets[0]?.sent.at(-1)).toEqual({ type: "dispose" });
	expect(t.sockets[0]?.closed).toBe(true);
	expect(t.killCommandSessionMutate).not.toHaveBeenCalled();
});

test("a socket the host closes ends a running session", async () => {
	const t = setup();
	await settle();
	t.resolveCreate();
	await settle();
	t.sockets[0]?.onopen?.();
	await settle();
	t.sockets[0]?.onclose?.({ reason: "session-gone" });
	expect(t.onExit).toHaveBeenCalledWith(null);
	expect((t.onError.mock.calls[0]?.[0] as Error).message).toBe("session-gone");
});
