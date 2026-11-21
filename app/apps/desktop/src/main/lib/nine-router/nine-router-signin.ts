import { BrowserWindow, session as electronSession } from "electron";
import { presentAsChrome } from "../browser/pane-session";
import { allowInPlaceNavigation } from "../browser/popup-window";
import {
	DASHBOARD_SESSION_COOKIE,
	isDashboardSessionCookie,
} from "./nine-router-signin-cookie";

/**
 * The 9Router SSO sign-in runs in its own session, presented the way the
 * browser panes are so Google accepts the sign-in, and kept apart from them.
 */
export const NINE_ROUTER_SIGNIN_PARTITION = "persist:nine-router-signin";

let presented = false;

function signInSession(): Electron.Session {
	const ses = electronSession.fromPartition(NINE_ROUTER_SIGNIN_PARTITION);
	if (!presented) {
		presentAsChrome(ses);
		presented = true;
	}
	return ses;
}

/** The dashboard session the SSO sign-in left for this server, if still live. */
export async function nineRouterSessionCookie(
	serverUrl: string,
): Promise<string | null> {
	const cookies = await signInSession().cookies.get({
		url: serverUrl,
		name: DASHBOARD_SESSION_COOKIE,
	});
	const live = cookies.find((cookie) =>
		isDashboardSessionCookie(cookie, serverUrl),
	);
	return live ? `${DASHBOARD_SESSION_COOKIE}=${live.value}` : null;
}

/**
 * Opens the server's SSO start page and waits for the dashboard session.
 * Visible, the owner signs in; hidden, it only succeeds when the identity
 * provider still remembers the owner and needs no input.
 */
export function signInToNineRouter(
	serverUrl: string,
	options: {
		visible: boolean;
		timeoutMs: number;
		parent?: BrowserWindow | null;
	},
): Promise<boolean> {
	const ses = signInSession();
	return new Promise((resolve) => {
		let settled = false;
		const win = new BrowserWindow({
			show: options.visible,
			width: 480,
			height: 700,
			title: "Sign in to 9Router",
			...(options.parent ? { parent: options.parent } : {}),
			webPreferences: {
				session: ses,
				sandbox: true,
				contextIsolation: true,
				nodeIntegration: false,
			},
		});
		const onChanged = (
			_event: Electron.Event,
			cookie: Electron.Cookie,
			_cause: string,
			removed: boolean,
		) => {
			if (!removed && isDashboardSessionCookie(cookie, serverUrl)) finish(true);
		};
		const timer = setTimeout(() => finish(false), options.timeoutMs);
		function finish(signedIn: boolean) {
			if (settled) return;
			settled = true;
			clearTimeout(timer);
			ses.cookies.off("changed", onChanged);
			if (!win.isDestroyed()) win.destroy();
			resolve(signedIn);
		}
		ses.cookies.on("changed", onChanged);
		win.on("closed", () => finish(false));
		// Google's steps after its 2-step check navigate from the page; the
		// app-wide guard would hand them to the system browser otherwise.
		allowInPlaceNavigation(win.webContents);
		win.webContents.setWindowOpenHandler(() => ({ action: "deny" }));
		win.loadURL(`${serverUrl}/api/auth/oidc/start`).catch(() => {
			if (!options.visible) finish(false);
		});
	});
}

/** Forgets the SSO dashboard session for this server. */
export async function signOutOfNineRouter(serverUrl: string): Promise<void> {
	await signInSession().cookies.remove(serverUrl, DASHBOARD_SESSION_COOKIE);
}
