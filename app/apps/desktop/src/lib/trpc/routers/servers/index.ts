import { execFile } from "node:child_process";
import { TRPCError } from "@trpc/server";
import { observable } from "@trpc/server/observable";
import { shell } from "electron";
import { appState } from "main/lib/app-state";
import {
	ServerConfigError,
	type ServersEvent,
	serverChatDir,
	serversEvents,
	serversMonitor,
	serversService,
	sshConfigWriter,
} from "main/lib/servers";
import { normalizeServersSettings, type ServersSettings } from "shared/servers";
import { z } from "zod";
import { publicProcedure, router } from "../..";

async function save(patch: Partial<ServersSettings>) {
	appState.data.serversState = normalizeServersSettings({
		...appState.data.serversState,
		...patch,
	});
	await appState.write();
	serversMonitor.sync();
	return appState.data.serversState;
}

const aliasInput = z.object({ alias: z.string().min(1).max(255) });

const newServerInput = z.object({
	alias: z.string().min(1).max(64),
	hostName: z.string().min(1).max(253),
	user: z.string().max(32).optional(),
	port: z.number().int().optional(),
	identityFile: z.string().max(120).optional(),
});

/** A refused field reaches the dialog as its problem code. */
async function asBadRequest<T>(work: () => Promise<T>): Promise<T> {
	try {
		return await work();
	} catch (error) {
		if (error instanceof ServerConfigError) {
			throw new TRPCError({ code: "BAD_REQUEST", message: error.problem });
		}
		throw error;
	}
}

function openInTextEditor(path: string): Promise<void> {
	if (process.platform !== "darwin") {
		return shell.openPath(path).then(() => undefined);
	}
	return new Promise((resolve, reject) =>
		execFile("open", ["-t", path], (error) =>
			error ? reject(error) : resolve(),
		),
	);
}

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
					alerts: z.boolean().optional(),
				}),
			)
			.mutation(({ input }) => save(input)),

		/** The host aliases of ~/.ssh/config (and its Include files). */
		list: publicProcedure.query(() => serversService.list()),

		/** Background readings and notification clicks. */
		events: publicProcedure.subscription(() =>
			observable<ServersEvent>((emit) => {
				const onEvent = (event: ServersEvent) => emit.next(event);
				serversEvents.on("event", onEvent);
				return () => {
					serversEvents.off("event", onEvent);
				};
			}),
		),

		/** The folder a server chat starts in, created when missing. */
		chatFolder: publicProcedure.query(() => serverChatDir()),

		/** Servers added in Organon, in ~/.ssh/config.d/organon. */
		managed: publicProcedure.query(() => sshConfigWriter.managed()),

		/** Private keys in ~/.ssh with a public key beside them. */
		keys: publicProcedure.query(() => sshConfigWriter.keys()),

		add: publicProcedure
			.input(newServerInput)
			.mutation(({ input }) => asBadRequest(() => sshConfigWriter.add(input))),

		remove: publicProcedure.input(aliasInput).mutation(async ({ input }) => {
			await asBadRequest(() => sshConfigWriter.remove(input.alias));
			const hidden = appState.data.serversState.hidden;
			if (hidden.includes(input.alias)) {
				await save({ hidden: hidden.filter((alias) => alias !== input.alias) });
			}
		}),

		/** Opens ~/.ssh/config in the default text editor. */
		openConfig: publicProcedure.mutation(async () => {
			await openInTextEditor(await sshConfigWriter.ensureConfig());
		}),

		/** The address an alias connects to, from the ssh config; never connects. */
		hostName: publicProcedure
			.input(aliasInput)
			.query(({ input }) => serversService.hostName(input.alias)),

		/** One reading; nothing runs while the feature is off. */
		read: publicProcedure.input(aliasInput).query(({ input }) => {
			if (!appState.data.serversState.enabled) {
				return { status: "error" as const, message: "Servers is turned off" };
			}
			return serversService.read(input.alias);
		}),
	});
