import { describe, expect, test } from "bun:test";
import { createNineRouterUsageReader } from "./nine-router-usage";

const SERVER = "https://9r.example.com";

interface Call {
	method: string;
	path: string;
	cookie: string | null;
	body: unknown;
}

/** A fake 9Router server: a password login and two accounts. */
function fakeServer(options: {
	password?: string;
	requireLogin?: boolean;
	lockFor?: number;
	unreachable?: boolean;
}) {
	const calls: Call[] = [];
	let sessions = new Set<string>();
	let issued = 0;
	const json = (status: number, body: unknown, headers?: HeadersInit) =>
		new Response(JSON.stringify(body), {
			status,
			headers: { "content-type": "application/json", ...headers },
		});
	const fetch = async (input: string | URL | Request, init?: RequestInit) => {
		if (options.unreachable) throw new TypeError("fetch failed");
		const url = new URL(String(input));
		const headers = new Headers(init?.headers);
		const body = init?.body ? JSON.parse(String(init.body)) : undefined;
		const cookie = headers.get("cookie");
		calls.push({
			method: init?.method ?? "GET",
			path: url.pathname,
			cookie,
			body,
		});
		if (url.pathname === "/api/auth/login") {
			if (options.lockFor) {
				return json(429, {
					error: "Too many failed attempts",
					retryAfter: options.lockFor,
				});
			}
			if (body?.password !== options.password) {
				return json(401, { error: "Invalid password." });
			}
			const token = `t${++issued}`;
			sessions.add(token);
			return json(
				200,
				{ success: true },
				{
					"set-cookie": `auth_token=${token}; Path=/; HttpOnly; SameSite=Lax`,
				},
			);
		}
		const token = cookie?.match(/auth_token=([^;]+)/)?.[1];
		if (options.requireLogin !== false && !(token && sessions.has(token))) {
			return json(401, { error: "Unauthorized" });
		}
		if (url.pathname === "/api/providers") {
			return json(200, {
				connections: [
					{
						id: "c1",
						provider: "claude",
						authType: "oauth",
						email: "owner@example.com",
					},
					{ id: "c2", provider: "glm", authType: "apikey", name: "Zai" },
				],
			});
		}
		if (url.pathname === "/api/usage/c1") {
			return json(200, {
				plan: "Claude Code",
				quotas: {
					"session (5h)": {
						used: 11,
						total: 100,
						resetAt: null,
						unlimited: false,
					},
				},
			});
		}
		if (url.pathname === "/api/usage/c2") {
			return json(401, { error: "Credential refresh failed: expired" });
		}
		return json(404, { error: "Not found" });
	};
	return {
		fetch: fetch as typeof globalThis.fetch,
		calls,
		expireSessions: () => {
			sessions = new Set();
		},
	};
}

function reader(
	server: ReturnType<typeof fakeServer>,
	password: string | null,
	now = { value: 0 },
) {
	const usage = createNineRouterUsageReader({
		fetch: server.fetch,
		password: async () => password,
		now: () => now.value,
	});
	return {
		read: (options: { force?: boolean } = {}) =>
			usage.read({ ...options, serverUrl: SERVER }),
		reset: usage.reset,
	};
}

describe("9Router usage reader", () => {
	test("logs in to the dashboard, then reads each account's quota", async () => {
		const server = fakeServer({ password: "secret" });
		const result = await reader(server, "secret").read();
		expect(result).toEqual({
			state: "ok",
			readAt: 0,
			accounts: [
				{
					id: "c1",
					provider: "claude",
					providerLabel: "Claude Code",
					label: "owner@example.com",
					plan: "Claude Code",
					message: null,
					windows: [
						{
							id: "session (5h)",
							label: "Session (5h)",
							usedPercent: 11,
							resetsAt: null,
						},
					],
				},
				{
					id: "c2",
					provider: "glm",
					providerLabel: "Zai GLM",
					label: "Zai",
					plan: null,
					message: "Credential refresh failed: expired",
					windows: [],
				},
			],
		});
		const login = server.calls.find((call) => call.path === "/api/auth/login");
		expect(login?.body).toEqual({ password: "secret" });
		const usageCalls = server.calls.filter((call) =>
			call.path.startsWith("/api/usage/"),
		);
		expect(usageCalls.every((call) => call.cookie === "auth_token=t1")).toBe(
			true,
		);
	});

	test("reads a server that needs no login without a password", async () => {
		const server = fakeServer({ requireLogin: false });
		const result = await reader(server, null).read();
		expect(result.state).toBe("ok");
		expect(server.calls.some((call) => call.path === "/api/auth/login")).toBe(
			false,
		);
	});

	test("asks for the password when the server needs a login and none is saved", async () => {
		const server = fakeServer({ password: "secret" });
		expect(await reader(server, null).read()).toEqual({ state: "no_password" });
		expect(server.calls.map((call) => call.path)).toEqual(["/api/providers"]);
	});

	test("does not try a wrong password again, so 9Router does not lock it out", async () => {
		const server = fakeServer({ password: "secret" });
		const usage = reader(server, "wrong");
		expect(await usage.read()).toEqual({ state: "wrong_password" });
		expect(await usage.read({ force: true })).toEqual({
			state: "wrong_password",
		});
		const logins = server.calls.filter(
			(call) => call.path === "/api/auth/login",
		);
		expect(logins).toHaveLength(1);
	});

	test("waits out a lockout before logging in again", async () => {
		const server = fakeServer({ password: "secret", lockFor: 60 });
		const now = { value: 0 };
		const usage = reader(server, "secret", now);
		expect(await usage.read()).toEqual({
			state: "locked",
			retryAfterSeconds: 60,
		});
		now.value = 30_000;
		expect(await usage.read({ force: true })).toEqual({
			state: "locked",
			retryAfterSeconds: 30,
		});
		const logins = server.calls.filter(
			(call) => call.path === "/api/auth/login",
		);
		expect(logins).toHaveLength(1);
	});

	test("keeps a reading for five minutes unless asked to refresh", async () => {
		const server = fakeServer({ password: "secret" });
		const now = { value: 0 };
		const usage = reader(server, "secret", now);
		await usage.read();
		const after = server.calls.length;
		now.value = 4 * 60_000;
		await usage.read();
		expect(server.calls.length).toBe(after);
		await usage.read({ force: true });
		expect(server.calls.length).toBeGreaterThan(after);
	});

	test("logs in again once when the dashboard session has expired", async () => {
		const server = fakeServer({ password: "secret" });
		const usage = reader(server, "secret");
		await usage.read();
		server.expireSessions();
		const result = await usage.read({ force: true });
		expect(result.state).toBe("ok");
		const logins = server.calls.filter(
			(call) => call.path === "/api/auth/login",
		);
		expect(logins).toHaveLength(2);
	});

	test("reports a server it cannot reach", async () => {
		const server = fakeServer({ unreachable: true });
		expect(await reader(server, "secret").read()).toEqual({
			state: "unreachable",
			message: "fetch failed",
		});
	});

	test("starts over after the server address or password changes", async () => {
		const server = fakeServer({ password: "secret" });
		let password = "wrong";
		const usage = createNineRouterUsageReader({
			fetch: server.fetch,
			password: async () => password,
			now: () => 0,
		});
		expect((await usage.read({ serverUrl: SERVER })).state).toBe(
			"wrong_password",
		);
		password = "secret";
		usage.reset();
		expect((await usage.read({ serverUrl: SERVER })).state).toBe("ok");
	});

	test("sends each address only the password saved for it", async () => {
		const server = fakeServer({ password: "secret" });
		const asked: string[] = [];
		const usage = createNineRouterUsageReader({
			fetch: server.fetch,
			password: async (url) => {
				asked.push(url);
				return url === SERVER ? "secret" : null;
			},
			now: () => 0,
		});
		expect((await usage.read({ serverUrl: SERVER })).state).toBe("ok");
		const other = "https://other.example.com";
		expect(await usage.read({ serverUrl: other })).toEqual({
			state: "no_password",
		});
		expect(asked).toEqual([SERVER, other]);
		const logins = server.calls.filter(
			(call) => call.path === "/api/auth/login",
		);
		expect(logins).toHaveLength(1);
	});

	test("reads with the SSO session of the sign-in window, without a password", async () => {
		const server = fakeServer({ password: "secret" });
		// A session the server issued after a Google sign-in.
		await server.fetch(`${SERVER}/api/auth/login`, {
			method: "POST",
			body: JSON.stringify({ password: "secret" }),
		});
		const usage = createNineRouterUsageReader({
			fetch: server.fetch,
			password: async () => null,
			sessionCookie: async () => "auth_token=t1",
			now: () => 0,
		});
		expect((await usage.read({ serverUrl: SERVER })).state).toBe("ok");
		const providers = server.calls.filter(
			(call) => call.path === "/api/providers",
		);
		expect(providers.at(-1)?.cookie).toBe("auth_token=t1");
	});

	test("renews an ended SSO session quietly, then reads", async () => {
		const server = fakeServer({ password: "secret" });
		let jar: string | null = "auth_token=expired";
		const renewals: string[] = [];
		const usage = createNineRouterUsageReader({
			fetch: server.fetch,
			password: async () => null,
			sessionCookie: async () => jar,
			renewSession: async (url) => {
				renewals.push(url);
				await server.fetch(`${SERVER}/api/auth/login`, {
					method: "POST",
					body: JSON.stringify({ password: "secret" }),
				});
				jar = "auth_token=t1";
				return "renewed";
			},
			now: () => 0,
		});
		expect((await usage.read({ serverUrl: SERVER })).state).toBe("ok");
		expect(renewals).toEqual([SERVER]);
	});

	test("asks to sign in again when the SSO session cannot be renewed quietly", async () => {
		const server = fakeServer({ password: "secret" });
		let renewals = 0;
		const usage = createNineRouterUsageReader({
			fetch: server.fetch,
			password: async () => null,
			sessionCookie: async () => null,
			renewSession: async () => {
				renewals += 1;
				return "failed";
			},
			now: () => 0,
		});
		expect(await usage.read({ serverUrl: SERVER })).toEqual({
			state: "signed_out",
		});
		// Not retried on every poll: only after the owner signs in or settings change.
		expect(await usage.read({ serverUrl: SERVER, force: true })).toEqual({
			state: "signed_out",
		});
		expect(renewals).toBe(1);
		usage.reset();
		await usage.read({ serverUrl: SERVER });
		expect(renewals).toBe(2);
	});

	test("a server never signed in to with SSO still asks for a password", async () => {
		const server = fakeServer({ password: "secret" });
		const usage = createNineRouterUsageReader({
			fetch: server.fetch,
			password: async () => null,
			sessionCookie: async () => null,
			renewSession: async () => "unavailable",
			now: () => 0,
		});
		expect(await usage.read({ serverUrl: SERVER })).toEqual({
			state: "no_password",
		});
	});
});
