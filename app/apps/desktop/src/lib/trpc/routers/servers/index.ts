import { appState } from "main/lib/app-state";
import { openServerTerminal, serversService } from "main/lib/servers";
import { normalizeServersSettings, type ServersSettings } from "shared/servers";
import { z } from "zod";
import { publicProcedure, router } from "../..";

async function save(patch: Partial<ServersSettings>) {
	appState.data.serversState = normalizeServersSettings({
		...appState.data.serversState,
		...patch,
	});
	await appState.write();
	return appState.data.serversState;
}

const aliasInput = z.object({ alias: z.string().min(1).max(255) });

/** Servers: agentless health readings over the owner's own SSH. */
export const createServersRouter = () =>
	router({
		settings: publicProcedure.query(() => appState.data.serversState),

		setSettings: publicProcedure
			.input(
				z.object({
					enabled: z.boolean().optional(),
					showInSidebar: z.boolean().optional(),
					hidden: z.array(z.string().max(255)).max(500).optional(),
				}),
			)
			.mutation(({ input }) => save(input)),

		/** The host aliases of ~/.ssh/config (and its Include files). */
		list: publicProcedure.query(() => serversService.list()),

		/** One reading; nothing runs while the feature is off. */
		read: publicProcedure.input(aliasInput).query(({ input }) => {
			if (!appState.data.serversState.enabled) {
				return { status: "error" as const, message: "Servers is turned off" };
			}
			return serversService.read(input.alias);
		}),

		openTerminal: publicProcedure
			.input(aliasInput)
			.mutation(({ input }) => openServerTerminal(input.alias)),
	});
