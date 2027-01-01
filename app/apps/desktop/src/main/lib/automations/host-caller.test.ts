import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import superjson from "superjson";
import { createLocalHostCaller, HostCallError } from "./host-caller";

let server: Server;
let port: number;
const seen: { method?: string; url?: string; auth?: string; body: string }[] =
	[];

beforeAll(async () => {
	server = createServer((req, res) => {
		let body = "";
		req.on("data", (chunk) => {
			body += chunk;
		});
		req.on("end", () => {
			seen.push({
				method: req.method,
				url: req.url,
				auth: req.headers.authorization,
				body,
			});
			res.setHeader("content-type", "application/json");
			if (req.url?.startsWith("/trpc/agents.run")) {
				res.statusCode = 404;
				res.end(
					JSON.stringify({
						error: {
							json: {
								message: "Workspace w-1 not found on this host",
								data: {
									code: "NOT_FOUND",
									httpStatus: 404,
									automationErrorCode: "workspace_not_found",
								},
							},
						},
					}),
				);
				return;
			}
			res.end(
				JSON.stringify({
					result: {
						data: superjson.serialize({
							workspace: { id: "w-1" },
							at: new Date(0),
						}),
					},
				}),
			);
		});
	});
	await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
	port = (server.address() as AddressInfo).port;
});

afterAll(() => server.close());

describe("local host caller", () => {
	test("posts superjson input with the host secret and decodes the result", async () => {
		const host = createLocalHostCaller({ port, secret: "s3cret" });

		const result = await host.mutation<{ workspace: { id: string }; at: Date }>(
			"workspaces.create",
			{ projectId: "p-1" },
		);

		expect(result.workspace.id).toBe("w-1");
		expect(result.at).toBeInstanceOf(Date);
		expect(seen.at(-1)).toMatchObject({
			method: "POST",
			url: "/trpc/workspaces.create",
			auth: "Bearer s3cret",
		});
		expect(JSON.parse(seen.at(-1)?.body ?? "")).toEqual({
			json: { projectId: "p-1" },
		});
	});

	test("sends queries as GET and turns tRPC errors into HostCallError", async () => {
		const host = createLocalHostCaller({ port, secret: "s3cret" });
		await host.query("sessions.capabilities", { agent: "claude" });
		expect(seen.at(-1)?.method).toBe("GET");
		expect(seen.at(-1)?.url).toContain("/trpc/sessions.capabilities?input=");

		const failure = await host
			.mutation("agents.run", { workspaceId: "w-1" })
			.catch((error: unknown) => error);
		expect(failure).toBeInstanceOf(HostCallError);
		expect(failure).toMatchObject({
			status: 404,
			code: "NOT_FOUND",
			message: "Workspace w-1 not found on this host",
			automationErrorCode: "workspace_not_found",
		});
	});

	test("a host that does not answer is SERVICE_UNAVAILABLE", async () => {
		const closed = createServer();
		await new Promise<void>((resolve) =>
			closed.listen(0, "127.0.0.1", resolve),
		);
		const closedPort = (closed.address() as AddressInfo).port;
		await new Promise((resolve) => closed.close(resolve));

		const failure = await createLocalHostCaller({
			port: closedPort,
			secret: "s",
		})
			.query("automation.list", null)
			.catch((error: unknown) => error);
		expect(failure).toMatchObject({ status: 0, code: "SERVICE_UNAVAILABLE" });
	});
});
