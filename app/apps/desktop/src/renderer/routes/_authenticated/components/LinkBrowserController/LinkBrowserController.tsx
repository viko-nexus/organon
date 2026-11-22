import { electronTrpc } from "renderer/lib/electron-trpc";
import { useLinkBrowserStore } from "renderer/stores/link-browser";

/** Opens links from Messages pages in the link panel. */
export function LinkBrowserController() {
	electronTrpc.linkBrowser.events.useSubscription(undefined, {
		onData: (event) => useLinkBrowserStore.getState().open(event.url),
	});
	return null;
}
