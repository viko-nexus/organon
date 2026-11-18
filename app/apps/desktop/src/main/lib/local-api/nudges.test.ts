import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import type { Server } from "node:http";
import type { AddressInfo } from "node:net";
import { realtimeNudgesPath } from "@organon/shared/realtime";
import { WebSocket } from "ws";
import { createLocalIdentity } from "./identity";
import { attachNudgeSocket } from "./nudges";
import { startLocalApiServer } from "./server";

const identity = createLocalIdentity();
let server: Server;
let hub: ReturnType<typeof attachNudgeSocket>;
let origin: string;

beforeAll(async () => {
	server = await startLocalApiServer(identity, "http://127.0.0.1:0");
	hub = attachNudgeSocket(server, identity);
	origin = `ws://127.0.0.1:${(server.address() as AddressInfo).port}`;
});

afterAll(() => {
	hub.close();
	server.close();
});

const nudgesUrl = (token: string, organizationId = identity.organizationId) =>
	`${origin}${realtimeNudgesPath(organizationId)}?token=${encodeURIComponent(token)}`;

function connect(url: string): Promise<WebSocket> {
	return new Promise((resolve, reject) => {
		const socket = new WebSocket(url);
		socket.once("open", () => resolve(socket));
		socket.once("unexpected-response", (_request, response) =>
			reject(new Error(String(response.statusCode))),
		);
		socket.once("error", reject);
	});
}

describe("local nudge socket", () => {
	test("an open window hears a nudge for the kinds that changed", async () => {
		const socket = await connect(nudgesUrl(identity.token));
		const message = new Promise<string>((resolve) =>
			socket.once("message", (data) => resolve(String(data))),
		);

		hub.nudge(["automation_runs"]);

		expect(JSON.parse(await message)).toEqual({
			type: "nudge",
			kinds: ["automation_runs"],
			updates: [],
		});
		socket.close();
	});

	test("refuses a wrong token and another organization", async () => {
		await expect(connect(nudgesUrl("wrong"))).rejects.toThrow("401");
		await expect(
			connect(nudgesUrl(identity.token, "other-org")),
		).rejects.toThrow("404");
	});
});
