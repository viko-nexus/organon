import { appState } from "main/lib/app-state";
import { nineRouter } from "main/lib/nine-router";
import {
	type NineRouterSettings,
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
	});
