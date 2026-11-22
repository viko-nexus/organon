import { electronTrpc } from "renderer/lib/electron-trpc";
import { useLinkBrowserStore } from "renderer/stores/link-browser";

/** Opens links from Mail and Messages in a header tab or the side panel. */
export function LinkBrowserController() {
	electronTrpc.linkBrowser.events.useSubscription(undefined, {
		onData: (event) => {
			const store = useLinkBrowserStore.getState();
			if (event.mode === "panel") store.open(event.url);
			else store.openTab(event.source, event.url);
		},
	});
	return null;
}
