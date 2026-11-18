import { remoteAccessProviderValues } from "@organon/local-db";
import { shell } from "electron";
import {
	getKeepAwake,
	readRemoteAccessSettings,
	readRemoteAccessStatus,
	writeRemoteAccessSettings,
} from "main/lib/remote-access";
import { rangeFor } from "main/lib/remote-access/remote-access-status";
import { z } from "zod";
import { publicProcedure, router } from "..";

const SHARING_SETTINGS_URL =
	"x-apple.systempreferences:com.apple.Sharing-Settings.extension";

/** Settings > Remote Access: the private network, Screen Sharing and keep-awake (D-19). */
export const createRemoteAccessRouter = () => {
	return router({
		getStatus: publicProcedure.query(async () => {
			const { provider } = readRemoteAccessSettings();
			return {
				...(await readRemoteAccessStatus(provider)),
				range: rangeFor(provider),
				keepAwake: getKeepAwake().state(),
			};
		}),

		setProvider: publicProcedure
			.input(z.object({ provider: z.enum(remoteAccessProviderValues) }))
			.mutation(({ input }) => {
				writeRemoteAccessSettings({ remoteAccessProvider: input.provider });
				return { success: true };
			}),

		setKeepAwake: publicProcedure
			.input(z.object({ enabled: z.boolean() }))
			.mutation(({ input }) => {
				writeRemoteAccessSettings({ keepAwakeOnPower: input.enabled });
				const keepAwake = getKeepAwake();
				keepAwake.refresh();
				return keepAwake.state();
			}),

		openSharingSettings: publicProcedure.mutation(async () => {
			await shell.openExternal(SHARING_SETTINGS_URL);
			return { success: true };
		}),
	});
};
