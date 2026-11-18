import { useEffect } from "react";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { browserRuntimeRegistry } from "../../browserRuntimeRegistry";

/** Keeps the browser panes on Settings > Browser > Default zoom. */
export function useBrowserDefaultZoom(): void {
	const { data: zoomFactor } =
		electronTrpc.settings.getBrowserDefaultZoom.useQuery();
	useEffect(() => {
		if (zoomFactor !== undefined) {
			browserRuntimeRegistry.setDefaultZoomFactor(zoomFactor);
		}
	}, [zoomFactor]);
}
