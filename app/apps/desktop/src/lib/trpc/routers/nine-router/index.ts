import { TRPCError } from "@trpc/server";
import { appState } from "main/lib/app-state";
import {
	nineRouter,
	nineRouterPasswords,
	nineRouterUsage,
	signInToNineRouter,
	signOutOfNineRouter,
} from "main/lib/nine-router";
import {
	chosenServerUrl,
	type NineRouterSettings,
	normalizeNineRouterServerUrl,
	normalizeNineRouterSettings,
	parseNineRouterAuthStatus,
	resolveNineRouterServerUrl,
} from "shared/nine-router";
import { z } from "zod";
import { publicProcedure, router } from "../..";

async function save(patch: Partial<NineRouterSettings>) {
	appState.data.nineRouterState = normalizeNineRouterSettings({
		...appState.data.nineRouterState,
		...patch,
	});
	await appState.write();
}

/** The 9Router agent's address, as the renderer read it from its command. */
const agentUrlInput = z.string().max(2000).nullable();

function effectiveServer(agentUrl: string | null) {
	return resolveNineRouterServerUrl(
		appState.data.nineRouterState.serverUrl,
		agentUrl ? normalizeNineRouterServerUrl(agentUrl) : null,
	);
}

/** How the server lets people in; its status page needs no login. */
async function authStatus(serverUrl: string) {
	try {
		const response = await fetch(`${serverUrl}/api/auth/status`, {
			signal: AbortSignal.timeout(5_000),
		});
		return parseNineRouterAuthStatus(await response.json());
	} catch {
		return parseNineRouterAuthStatus(null);
	}
}

/** The owner has this long to finish an SSO sign-in in its window. */
const SIGN_IN_WINDOW_MS = 5 * 60_000;

async function serverInfo(agentUrl: string | null) {
	const server = effectiveServer(agentUrl);
	return {
		...server,
		hasPassword: (await nineRouterPasswords.get(server.url)) !== null,
		...(await authStatus(server.url)),
		ssoSignedIn: appState.data.nineRouterState.ssoServerUrls.includes(
			server.url,
		),
	};
}

/** 9Router started with Organon, and whether its provider was added once. */
export const createNineRouterRouter = () =>
	router({
		status: publicProcedure.query(async () => ({
			...(await nineRouter.status()),
			settings: appState.data.nineRouterState,
		})),

		setAutoStart: publicProcedure
			.input(z.object({ enabled: z.boolean() }))
			.mutation(async ({ input }) => {
				await save({ autoStart: input.enabled });
				if (input.enabled) await nineRouter.ensureStarted();
				else nineRouter.stop();
				return nineRouter.status();
			}),

		markProviderAdded: publicProcedure.mutation(async () => {
			await save({ providerAdded: true });
		}),

		/** The 9Router server whose dashboard and quota Usage shows. */
		server: publicProcedure
			.input(z.object({ agentUrl: agentUrlInput }))
			.query(({ input }) => serverInfo(input.agentUrl)),

		setServer: publicProcedure
			.input(
				z.object({
					url: z.string().max(2000),
					/** Empty keeps the saved password for this address. */
					password: z.string().max(1000),
					agentUrl: agentUrlInput,
				}),
			)
			.mutation(async ({ input }) => {
				const url = normalizeNineRouterServerUrl(input.url);
				if (!url) {
					throw new TRPCError({
						code: "BAD_REQUEST",
						message: "Enter an http or https address",
					});
				}
				if (input.password) await nineRouterPasswords.set(url, input.password);
				// The agent's own address is kept as "follow the agent", so Usage
				// moves with it when its command changes.
				const agentUrl = input.agentUrl
					? normalizeNineRouterServerUrl(input.agentUrl)
					: null;
				await save({
					serverUrl: url === agentUrl ? null : chosenServerUrl(url),
				});
				nineRouterUsage.reset();
				return serverInfo(input.agentUrl);
			}),

		/** Signs in to the server's dashboard with its SSO, in a window. */
		signIn: publicProcedure
			.input(z.object({ agentUrl: agentUrlInput }))
			.mutation(async ({ ctx, input }) => {
				const { url } = effectiveServer(input.agentUrl);
				const signedIn = await signInToNineRouter(url, {
					visible: true,
					timeoutMs: SIGN_IN_WINDOW_MS,
					parent: ctx.senderWindow,
				});
				if (signedIn) {
					const known = appState.data.nineRouterState.ssoServerUrls;
					if (!known.includes(url))
						await save({ ssoServerUrls: [...known, url] });
					nineRouterUsage.reset();
				}
				return { signedIn };
			}),

		/**
		 * Forgets how Organon signs in to the server: its SSO session, the saved
		 * password and the SSO mark. The 9Router server itself is not changed.
		 */
		signOut: publicProcedure
			.input(z.object({ agentUrl: agentUrlInput }))
			.mutation(async ({ input }) => {
				const { url } = effectiveServer(input.agentUrl);
				await signOutOfNineRouter(url);
				await nineRouterPasswords.delete(url);
				await save({
					ssoServerUrls: appState.data.nineRouterState.ssoServerUrls.filter(
						(known) => known !== url,
					),
				});
				nineRouterUsage.reset();
				return serverInfo(input.agentUrl);
			}),

		/** Quota of each account logged in to the 9Router server. */
		usage: publicProcedure
			.input(
				z.object({ agentUrl: agentUrlInput, force: z.boolean().optional() }),
			)
			.query(({ input }) =>
				nineRouterUsage.read({
					serverUrl: effectiveServer(input.agentUrl).url,
					force: input.force,
				}),
			),
	});
