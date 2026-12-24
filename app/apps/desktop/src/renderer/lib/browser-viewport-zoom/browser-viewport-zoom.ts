import {
	applyPageViewportZoom,
	NEXT_PAGE_VIEWPORT_ZOOM_SCRIPT,
	type PageViewportFrame,
	type PageViewportZoom,
} from "@organon/shared/page-zoom";

/**
 * Follows the page's pinch zoom. `onZoom` gets each zoom written, so the
 * webview's other clip writer (the browser registry) can compose its own
 * clip with the zoom's instead of being overwritten by it.
 */
export function attachBrowserViewportZoom(
	webview: Electron.WebviewTag,
	onZoom: (frame: PageViewportFrame | null) => void,
) {
	let generation = 0;
	const onReady = () => {
		const current = ++generation;
		const listen = async () => {
			while (generation === current) {
				try {
					const viewport: PageViewportZoom = await webview.executeJavaScript(
						NEXT_PAGE_VIEWPORT_ZOOM_SCRIPT,
					);
					if (generation !== current) return;
					const frame = applyPageViewportZoom(webview, viewport);
					if (frame !== undefined) onZoom(frame);
				} catch {
					return;
				}
			}
		};
		void listen();
	};
	webview.addEventListener("dom-ready", onReady);
	return () => {
		generation++;
		webview.removeEventListener("dom-ready", onReady);
	};
}
