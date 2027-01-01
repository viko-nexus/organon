import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import type { Server } from "node:http";
import type { AddressInfo } from "node:net";
import { createTRPCClient, httpBatchLink, TRPCClientError } from "@trpc/client";
import superjson from "superjson";
import { createLocalIdentity } from "../local-api/identity";
import { startLocalApiServer } from "../local-api/server";
import {
	createHostForwarding,
	createRunsChangedProcedure,
	createSchedulerRelay,
} from "./forward";
import { HostCallError, type HostCaller } from "./host-caller";

const identity = createLocalIdentity();
const calls: { type: string; procedure: string; input: unknown }[] = [];
let online = true;
let runsChanged = 0;

const host: HostCaller = {
	query: async <T>(procedure: string, input: unknown) => {
		calls.push({ type: "query", procedure, input });
		return [{ id: "a-1", createdAt: new Date(0) }] as T;
	},
	mutation: async <T>(procedure: string, input: unknown) => {
		calls.push({ type: "mutation", procedure, input });
		if (procedure === "automation.runNow") {
			throw new HostCallError(
				procedure,
				412,
				"PRECONDITION_FAILED",
				"Automation has no instructions",
				"no_instructions",
			);
		}
		return { ok: true } as T;
	},
};

let server: Server;
// biome-ignore lint/suspicious/noExplicitAny: the local router has no static type
let api: any;

beforeAll(async () => {
	server = await startLocalApiServer(identity, "http://127.0.0.1:0", () => {}, {
		...createHostForwarding(() => (online ? host : null)),
		...createRunsChangedProcedure(() => runsChanged++),
	});
	api = createTRPCClient({
		links: [
			httpBatchLink({
				url: `http://127.0.0.1:${(server.address() as AddressInfo).port}/api/trpc`,
				transformer: superjson,
				headers: { authorization: `Bearer ${identity.token}` },
			}),
		],
	});
});

afterAll(() => server.close());

async function errorDataOf(promise: Promise<unknown>) {
	try {
		await promise;
		return undefined;
	} catch (error) {
		expect(error).toBeInstanceOf(TRPCClientError);
		return (error as { data?: { code?: string; automationErrorCode?: string } })
			.data;
	}
}

describe("automation forwarding", () => {
	test("queries and mutations reach the host with their input and keep dates", async () => {
		const list = await api.automation.list.query({ archived: true });
		expect(list[0].createdAt).toBeInstanceOf(Date);
		expect(calls.at(-1)).toEqual({
			type: "query",
			procedure: "automation.list",
			input: { archived: true },
		});
		expect(await api.automation.archive.mutate({ id: "a-1" })).toEqual({
			ok: true,
		});
		expect(calls.at(-1)).toMatchObject({
			type: "mutation",
			procedure: "automation.archive",
		});
		await api.automation.runPayload.query({ runId: "r-1" });
		await api.host.list.query({ organizationId: identity.organizationId });
		expect(calls.map((call) => call.procedure)).toContain("host.list");
	});

	test("the host's error keeps its code and the run's reason", async () => {
		expect(
			await errorDataOf(api.automation.runNow.mutate({ id: "a-1" })),
		).toMatchObject({
			code: "PRECONDITION_FAILED",
			automationErrorCode: "no_instructions",
		});
	});

	test("without a running host the call fails as unavailable", async () => {
		online = false;
		expect((await errorDataOf(api.automation.list.query()))?.code).toBe(
			"SERVICE_UNAVAILABLE",
		);
		online = true;
	});
});

describe("host scheduler signals", () => {
	test("the host's run-change call, in the shape the Rust host sends, reaches the nudge", async () => {
		const port = (server.address() as AddressInfo).port;
		const response = await fetch(
			`http://127.0.0.1:${port}/api/trpc/realtime.automationRunsChanged?batch=1`,
			{
				method: "POST",
				headers: {
					authorization: `Bearer ${identity.token}`,
					"content-type": "application/json",
				},
				body: JSON.stringify({ "0": { json: null } }),
			},
		);
		expect(response.status).toBe(200);
		expect(runsChanged).toBe(1);
	});

	test("the guard's hold reaches the host, and again with each wake and when the host comes up", async () => {
		const relay = createSchedulerRelay(() => (online ? host : null));
		const sent = () =>
			calls.map((c) =>
				c.procedure === "automationScheduler.wake"
					? "wake"
					: `held=${(c.input as { held: boolean }).held}`,
			);
		calls.length = 0;
		relay.hold();
		relay.wake();
		relay.connected();
		relay.release();
		relay.wake();
		expect(sent()).toEqual([
			"held=true",
			"held=true",
			"wake",
			"held=true",
			"held=false",
			"held=false",
			"wake",
		]);
		online = false;
		calls.length = 0;
		relay.hold();
		relay.wake();
		expect(calls).toEqual([]);
		online = true;
	});
});
