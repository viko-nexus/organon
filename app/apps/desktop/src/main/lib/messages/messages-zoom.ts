/**
 * A Messages page shows at the app's zoom. Its partition keeps a zoom per
 * site, so a page that was asleep when the app zoom changed would load at
 * the old zoom.
 */
export function followHostZoom(contents: Electron.WebContents): void {
	contents.on("did-navigate", () => {
		const host = contents.hostWebContents;
		if (host && !host.isDestroyed()) contents.setZoomLevel(host.getZoomLevel());
	});
}
