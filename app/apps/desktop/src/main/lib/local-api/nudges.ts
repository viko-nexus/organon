import type { IncomingMessage, Server } from "node:http";
import type { Duplex } from "node:stream";
import {
	type RealtimeNudgeKind,
	type RealtimeNudgeMessage,
	realtimeNudgesPath,
} from "@organon/shared/realtime";
import { WebSocketServer } from "ws";
import type { LocalIdentity } from "./identity";
import { acceptsToken } from "./server";

/**
 * Serves the nudge socket each window opens at REALTIME_URL, which in an
 * Organon build is this API's own origin. A nudge makes every open window
 * refetch the queries of its kinds, as the cloud's realtime service did.
 */
export function attachNudgeSocket(server: Server, identity: LocalIdentity) {
	const sockets = new WebSocketServer({ noServer: true });
	const path = realtimeNudgesPath(identity.organizationId);

	const onUpgrade = (
		request: IncomingMessage,
		socket: Duplex,
		head: Buffer,
	) => {
		const url = new URL(request.url ?? "/", "http://localhost");
		if (url.pathname !== path) {
			socket.end("HTTP/1.1 404 Not Found\r\n\r\n");
			return;
		}
		if (!acceptsToken(url.searchParams.get("token"), identity)) {
			socket.end("HTTP/1.1 401 Unauthorized\r\n\r\n");
			return;
		}
		sockets.handleUpgrade(request, socket, head, () => {});
	};
	server.on("upgrade", onUpgrade);

	return {
		nudge(kinds: RealtimeNudgeKind[]): void {
			const message: RealtimeNudgeMessage = {
				type: "nudge",
				kinds,
				updates: [],
			};
			const text = JSON.stringify(message);
			for (const client of sockets.clients) {
				if (client.readyState === client.OPEN) client.send(text);
			}
		},
		close(): void {
			server.off("upgrade", onUpgrade);
			for (const client of sockets.clients) client.terminate();
			sockets.close();
		},
	};
}
