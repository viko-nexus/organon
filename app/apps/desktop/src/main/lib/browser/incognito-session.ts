import { app, session } from "electron";
import { INCOGNITO_BROWSER_PARTITION } from "shared/constants";

/**
 * Counts the pages living in the incognito session (panes and their popups)
 * and wipes the session when the last one closes, as Chrome does when its
 * last incognito window closes. The session lives in memory, so quitting the
 * app wipes it too.
 */
export function trackIncognitoGuests(options: {
	isIncognito: (contents: unknown) => boolean;
	clear: () => Promise<void>;
	onContentsCreated: (listener: (contents: unknown) => void) => void;
}): void {
	let open = 0;
	options.onContentsCreated((contents) => {
		if (!options.isIncognito(contents)) return;
		open += 1;
		(contents as { once: (event: "destroyed", cb: () => void) => void }).once(
			"destroyed",
			() => {
				open -= 1;
				if (open === 0) {
					options.clear().catch((error) => {
						console.error("[incognito] could not clear the session:", error);
					});
				}
			},
		);
	});
}

export function initIncognitoSession(): void {
	const incognito = session.fromPartition(INCOGNITO_BROWSER_PARTITION);
	trackIncognitoGuests({
		isIncognito: (contents) =>
			(contents as Electron.WebContents).session === incognito,
		clear: async () => {
			await incognito.clearStorageData();
			await incognito.clearCache();
			await incognito.clearAuthCache();
		},
		onContentsCreated: (listener) =>
			app.on("web-contents-created", (_event, contents) => listener(contents)),
	});
}
