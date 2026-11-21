import { TRPCError } from "@trpc/server";
import { appState } from "main/lib/app-state";
import {
	nineRouter,
	nineRouterPasswords,
	nineRouterUsage,
} from "main/lib/nine-router";
import {
	type NineRouterSettings,
	normalizeNineRouterServerUrl,
	normalizeNineRouterSettings,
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

async function serverInfo() {
	const url = appState.data.nineRouterState.serverUrl;
	return { url, hasPassword: (await nineRouterPasswords.get(url)) !== null };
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
		server: publicProcedure.query(() => serverInfo()),

		setServer: publicProcedure
			.input(
				z.object({
					url: z.string().max(2000),
					/** Empty keeps the saved password for this address. */
					password: z.string().max(1000),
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
				await save({ serverUrl: url });
				nineRouterUsage.reset();
				return serverInfo();
			}),

		/** Quota of each account logged in to the 9Router server. */
		usage: publicProcedure
			.input(z.object({ force: z.boolean() }).optional())
			.query(({ input }) => nineRouterUsage.read({ force: input?.force })),
	});
