import { CLIError } from "@organon/cli-framework";
import type { AppRouter as HostServiceRouter } from "@organon/host-service/trpc";
import { getHostId } from "@organon/shared/host-info";
import {
	buildHostRoutingKey,
	CLOUD_HOST_ID,
	ORGANON_USER_ID_HEADER,
} from "@organon/shared/host-routing";
import { createTRPCClient, httpBatchLink } from "@trpc/client";
import SuperJSON from "superjson";
import type { ApiClient } from "../api-client";
import { jwtForApiKey } from "../api-key-jwt";
import { isProcessAlive, readManifest } from "../host/manifest";
import { getRelayUrl } from "../host/relay-url";
import { readJwtSubject } from "./readJwtSubject";

export type HostServiceClient = ReturnType<
	typeof createTRPCClient<HostServiceRouter>
>;

/** Base WebSocket origin + auth token for the host's WS routes (terminals, CDP). */
export interface HostWsEndpoint {
	/** e.g. `ws://127.0.0.1:5123` (local) or `wss://relay/hosts/<key>` (remote). */
	baseWsUrl: string;
	/** Passed as the `?token=` query param on WS routes. */
	token: string;
}

export type ResolvedHostTarget = {
	/** `cloud`: host-service inside a cloud workspace's sandbox, through the gate. */
	kind: "local" | "remote" | "cloud";
	hostId: string;
	client: HostServiceClient;
	ws: HostWsEndpoint;
};

export interface ResolveHostTargetOptions {
	/**
	 * Always a concrete host id — callers decide explicitly (requireHostTarget,
	 * a resource's hostId, or getHostId() when local is the documented
	 * behavior). There is deliberately no implicit local fallback.
	 */
	requestedHostId: string;
	organizationId: string;
	userJwt: string;
	/** Resolves the relay a remote host is on; unused for local targets. */
	api: ApiClient;
	/** Trades an API key for the JWT the relay takes. */
	fetchImpl?: typeof fetch;
}

export async function resolveHostTarget(
	options: ResolveHostTargetOptions,
): Promise<ResolvedHostTarget> {
	const localHostId = getHostId();
	const targetHostId = options.requestedHostId;
	const userId = readJwtSubject(options.userJwt);

	if (targetHostId === localHostId) {
		const manifest = readManifest(options.organizationId);
		if (!manifest) {
			throw new CLIError(
				"Host service for this machine isn't running",
				"Run: organon start",
			);
		}
		if (!isProcessAlive(manifest.pid)) {
			throw new CLIError(
				"Host service manifest is stale (recorded PID is dead)",
				"Run: organon start",
			);
		}
		return {
			kind: "local",
			hostId: localHostId,
			client: createTRPCClient<HostServiceRouter>({
				links: [
					httpBatchLink({
						url: `${manifest.endpoint}/trpc`,
						transformer: SuperJSON,
						headers: {
							Authorization: `Bearer ${manifest.authToken}`,
							"x-organon-client-machine-id": localHostId,
							// Names the user to the local host so it can stamp
							// createdByUserId; the relay does this for remote hosts.
							...(userId ? { [ORGANON_USER_ID_HEADER]: userId } : {}),
						},
					}),
				],
			}),
			ws: {
				baseWsUrl: manifest.endpoint.replace(/^http/, "ws"),
				token: manifest.authToken,
			},
		};
	}

	if (targetHostId.toLowerCase() === CLOUD_HOST_ID) {
		throw new CLIError(
			"`--host cloud` is not one host: each cloud workspace runs its own",
			"Name the workspace: `organon snapshot --host cloud --workspace <id>`, or a workspace command such as `organon sessions list --workspace <id>`",
		);
	}

	const routingKey = buildHostRoutingKey(options.organizationId, targetHostId);
	const relayUrl = await getRelayUrl(options.api);
	const userJwt = await jwtForApiKey(options.userJwt, options.fetchImpl);
	return {
		kind: "remote",
		hostId: targetHostId,
		client: createTRPCClient<HostServiceRouter>({
			links: [
				httpBatchLink({
					url: `${relayUrl}/hosts/${routingKey}/trpc`,
					transformer: SuperJSON,
					// A cloud workspace has no bearer; its firewall adds its credential.
					headers: {
						...(userJwt ? { Authorization: `Bearer ${userJwt}` } : {}),
						"x-organon-client-machine-id": localHostId,
					},
				}),
			],
		}),
		ws: {
			baseWsUrl: `${relayUrl.replace(/^http/, "ws")}/hosts/${routingKey}`,
			token: userJwt,
		},
	};
}
