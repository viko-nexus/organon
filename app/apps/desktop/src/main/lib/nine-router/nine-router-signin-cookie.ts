/** The cookie a 9Router dashboard sets after a password or SSO login. */
export const DASHBOARD_SESSION_COOKIE = "auth_token";

export interface CookieLike {
	name: string;
	value: string;
	domain?: string;
	/** Seconds since the epoch; missing for a session cookie. */
	expirationDate?: number;
}

/** A live dashboard session for exactly this server's host. */
export function isDashboardSessionCookie(
	cookie: CookieLike,
	serverUrl: string,
	now = Date.now(),
): boolean {
	if (cookie.name !== DASHBOARD_SESSION_COOKIE || !cookie.value) return false;
	if (
		cookie.expirationDate !== undefined &&
		cookie.expirationDate * 1000 <= now
	) {
		return false;
	}
	const host = new URL(serverUrl).hostname;
	return (cookie.domain ?? host).replace(/^\./, "") === host;
}
