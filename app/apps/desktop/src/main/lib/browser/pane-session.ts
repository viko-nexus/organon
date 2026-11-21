import path from "node:path";
import { session } from "electron";
import {
	chromeUserAgent,
	firefoxUserAgent,
	GOOGLE_SIGN_IN_HOST,
} from "shared/chrome-user-agent";
import {
	BROWSER_PARTITION,
	INCOGNITO_BROWSER_PARTITION,
} from "shared/constants";
import { webRequestHub } from "./web-request-hub";

/** Sites see Chrome in the pane sessions, and Google's sign-in sees Firefox. */
export function preparePaneSessions(): void {
	const paneSession = session.fromPartition(BROWSER_PARTITION);
	presentAsChrome(paneSession);
	presentAsChrome(session.fromPartition(INCOGNITO_BROWSER_PARTITION));
	const shimsPreload = path.join(
		__dirname,
		"../preload/browser-extension-shims.js",
	);
	for (const type of ["frame", "service-worker"] as const) {
		paneSession.registerPreloadScript({
			id: `browser-extension-shims-${type}`,
			type,
			filePath: shimsPreload,
		});
	}
}

export function presentAsChrome(paneSession: Electron.Session): void {
	const electronUserAgent = paneSession.getUserAgent();
	paneSession.setUserAgent(chromeUserAgent(electronUserAgent));
	const googleSignInUserAgent = firefoxUserAgent(electronUserAgent);
	webRequestHub(paneSession).add({
		urls: [`https://${GOOGLE_SIGN_IN_HOST}/*`],
		onBeforeSendHeaders: (_details, headers) => {
			const requestHeaders = Object.fromEntries(
				Object.entries(headers).filter(
					([name]) => !name.toLowerCase().startsWith("sec-ch-ua"),
				),
			);
			requestHeaders["User-Agent"] = googleSignInUserAgent;
			return requestHeaders;
		},
	});
}
