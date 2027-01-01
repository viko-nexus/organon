import { createServer, type IncomingMessage, type Server } from "node:http";
import { PluginError } from "@organon/agent-setup";
import { type AnyRouter, initTRPC, TRPCError } from "@trpc/server";
import { fetchRequestHandler } from "@trpc/server/adapters/fetch";
import superjson from "superjson";
import type { LocalIdentity } from "./identity";
import { signJwt, verifyJwt } from "./jwt";
import { createLocalProcedures, type LocalProcedure } from "./procedures";

const SESSION_DAYS = 3650;
const JWT_SECONDS = 60 * 60;

interface Context {
	authorized: boolean;
}

function bearerOf(request: Request): string | null {
	const header = request.headers.get("authorization") ?? "";
	const match = /^Bearer\s+(.+)$/i.exec(header.trim());
	return match?.[1]?.trim() || null;
}

/** The session token or a JWT this API signed. */
export function acceptsToken(
	token: string | null,
	identity: LocalIdentity,
): boolean {
	if (!token) return false;
	if (token === identity.token) return true;
	return verifyJwt(token, identity.jwtSecret) !== null;
}

function isAuthorized(request: Request, identity: LocalIdentity): boolean {
	return acceptsToken(bearerOf(request), identity);
}

function buildRouter(procedures: Record<string, LocalProcedure>): AnyRouter {
	const t = initTRPC.context<Context>().create({
		transformer: superjson,
		// The renderer reads a failed run's reason from here, as the cloud sent it.
		// The CLI builds its hint for a failed plugin change from pluginError.
		errorFormatter: ({ shape, error }) => {
			const code = (
				error.cause as { automationErrorCode?: unknown } | undefined
			)?.automationErrorCode;
			if (typeof code === "string") {
				return { ...shape, data: { ...shape.data, automationErrorCode: code } };
			}
			// A second copy of agent-setup in the bundle fails instanceof.
			if (
				error.cause instanceof PluginError ||
				error.cause?.name === "PluginError"
			) {
				const { code, plugin, suggestion } = error.cause as PluginError;
				return {
					...shape,
					data: { ...shape.data, pluginError: { code, plugin, suggestion } },
				};
			}
			return shape;
		},
	});
	const authed = t.procedure.use(({ ctx, next }) => {
		if (!ctx.authorized) throw new TRPCError({ code: "UNAUTHORIZED" });
		return next();
	});
	type Tree = { [key: string]: Tree | LocalProcedure };
	const tree: Tree = {};
	for (const [path, procedure] of Object.entries(procedures)) {
		const parts = path.split(".");
		let node = tree;
		for (const part of parts.slice(0, -1)) {
			if (!node[part]) node[part] = {};
			node = node[part] as Tree;
		}
		node[parts[parts.length - 1] as string] = procedure;
	}
	const toRouter = (node: Tree): AnyRouter =>
		t.router(
			Object.fromEntries(
				Object.entries(node).map(([key, value]) => {
					if ("resolve" in value && typeof value.resolve === "function") {
						const procedure = value as LocalProcedure;
						const withInput = authed.input((input: unknown) => input);
						return [
							key,
							procedure.type === "mutation"
								? withInput.mutation(({ input }) => procedure.resolve(input))
								: withInput.query(({ input }) => procedure.resolve(input)),
						];
					}
					return [key, toRouter(value as Tree)];
				}),
			),
		);
	return toRouter(tree);
}

export function createLocalApiHandler(
	identity: LocalIdentity,
	apiUrl: string,
	persist: () => void = () => {},
	extra: Record<string, LocalProcedure> = {},
) {
	const router = buildRouter(
		createLocalProcedures(identity, apiUrl, persist, extra),
	);
	const createdAt = identity.createdAt;
	const sessionExpiresAt = new Date(
		Date.parse(createdAt) + SESSION_DAYS * 24 * 60 * 60 * 1000,
	).toISOString();
	const user = () => ({
		id: identity.userId,
		name: identity.userName,
		email: identity.userEmail,
		emailVerified: true,
		image: identity.userImage ?? null,
		createdAt,
		updatedAt: createdAt,
		onboardedAt: identity.onboardedAt ?? null,
		deletionRequestedAt: null,
		locale: identity.locale ?? null,
	});
	const session = {
		id: identity.sessionId,
		token: identity.token,
		userId: identity.userId,
		expiresAt: sessionExpiresAt,
		createdAt,
		updatedAt: createdAt,
		ipAddress: null,
		userAgent: null,
		activeOrganizationId: identity.organizationId,
		activeTeamId: null,
		organizationIds: [identity.organizationId],
		role: "owner",
		plan: "pro",
	};
	const fullOrganization = () => ({
		id: identity.organizationId,
		name: identity.organizationName,
		slug: identity.organizationSlug,
		logo: null,
		createdAt,
		metadata: null,
		members: [
			{
				id: identity.memberId,
				organizationId: identity.organizationId,
				userId: identity.userId,
				role: "owner",
				createdAt,
				user: {
					id: identity.userId,
					name: identity.userName,
					email: identity.userEmail,
					image: identity.userImage ?? null,
				},
			},
		],
		invitations: [],
		teams: [
			{
				id: identity.teamId,
				name: identity.organizationName,
				organizationId: identity.organizationId,
				createdAt,
				updatedAt: createdAt,
			},
		],
	});

	const json = (body: unknown, status = 200) =>
		new Response(JSON.stringify(body), {
			status,
			headers: { "content-type": "application/json" },
		});

	return async (request: Request): Promise<Response> => {
		const url = new URL(request.url);
		const path = url.pathname;
		const authorized = isAuthorized(request, identity);

		if (path === "/api/desktop/version") {
			return json({ minimumVersion: "0.0.0", message: "", notices: [] });
		}
		if (path.startsWith("/api/trpc/")) {
			return fetchRequestHandler({
				endpoint: "/api/trpc",
				req: request,
				router,
				createContext: () => ({ authorized }),
			});
		}
		if (path.startsWith("/api/auth/")) {
			const route = path.slice("/api/auth".length);
			if (route === "/get-session") {
				return json(authorized ? { user: user(), session } : null);
			}
			if (!authorized) return json({ message: "Unauthorized" }, 401);
			if (route === "/token") {
				const now = Math.floor(Date.now() / 1000);
				const token = signJwt(
					{
						iat: now,
						exp: now + JWT_SECONDS,
						sub: identity.userId,
						organizationIds: [identity.organizationId],
						teamIds: [identity.teamId],
						name: identity.userName,
						image: null,
						iss: apiUrl,
						aud: apiUrl,
					},
					identity.jwtSecret,
				);
				return json({ token });
			}
			if (route === "/jwks") return json({ keys: [] });
			if (
				route === "/organization/get-full-organization" ||
				route === "/organization/set-active"
			) {
				return json(fullOrganization());
			}
			if (route === "/organization/list") return json([fullOrganization()]);
			if (route === "/sign-out") return json({ success: true });
			return json({ message: "Not available in Organon" }, 404);
		}
		return json({ message: "Not found" }, 404);
	};
}

async function toRequest(req: IncomingMessage, base: string): Promise<Request> {
	const chunks: Buffer[] = [];
	for await (const chunk of req) chunks.push(chunk as Buffer);
	const headers = new Headers();
	for (const [key, value] of Object.entries(req.headers)) {
		if (Array.isArray(value)) for (const v of value) headers.append(key, v);
		else if (value !== undefined) headers.set(key, value);
	}
	const method = req.method ?? "GET";
	return new Request(new URL(req.url ?? "/", base), {
		method,
		headers,
		body:
			method === "GET" || method === "HEAD" ? undefined : Buffer.concat(chunks),
	});
}

/** Serves the local API on the loopback address of `apiUrl`. */
export function startLocalApiServer(
	identity: LocalIdentity,
	apiUrl: string,
	persist: () => void = () => {},
	extra: Record<string, LocalProcedure> = {},
): Promise<Server> {
	const url = new URL(apiUrl);
	const handle = createLocalApiHandler(identity, url.origin, persist, extra);
	const server = createServer(async (req, res) => {
		const origin = req.headers.origin;
		const cors: Record<string, string> = origin
			? {
					"access-control-allow-origin": origin,
					"access-control-allow-credentials": "true",
					"access-control-allow-headers":
						req.headers["access-control-request-headers"] ?? "*",
					"access-control-allow-methods": "GET, POST, OPTIONS",
					vary: "origin",
				}
			: {};
		if (req.method === "OPTIONS") {
			res.writeHead(204, cors);
			res.end();
			return;
		}
		try {
			const response = await handle(await toRequest(req, url.origin));
			const headers: Record<string, string> = { ...cors };
			response.headers.forEach((value, key) => {
				headers[key] = value;
			});
			res.writeHead(response.status, headers);
			if (response.body) {
				for await (const chunk of response.body) res.write(chunk);
			}
			res.end();
		} catch (error) {
			console.error("[local-api] request failed:", error);
			if (!res.headersSent) res.writeHead(500, cors);
			res.end();
		}
	});
	return new Promise((resolve, reject) => {
		server.once("error", reject);
		server.listen(Number(url.port || 80), url.hostname, () => {
			server.off("error", reject);
			resolve(server);
		});
	});
}
