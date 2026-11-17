import { CANONICAL_URLS } from "@organon/shared/constants";

/**
 * Where this CLI points. Production is the default; a dev build is pointed
 * elsewhere by setting these when it runs, never by baking them in — a binary
 * that ignored the variable is what made a production key look invalid when
 * the desktop's bundled CLI checked it against a local stack. `ORGANON_VERSION`
 * stays baked: it is this build's identity, not an address.
 */

// The organon-cli OAuth client registers its paste redirect on this host only.
// Keep it until the web/API migration moves the CLI to the new root domain.
export const LEGACY_WEB_URL = "https://app.superset.sh";

export const env = {
	RELAY_URL: process.env.RELAY_URL || "https://relay.superset.sh",
	REALTIME_URL: process.env.REALTIME_URL || "https://realtime.superset.sh",
	ORGANON_API_URL: process.env.ORGANON_API_URL || CANONICAL_URLS.API,
	ORGANON_WEB_URL: process.env.ORGANON_WEB_URL || LEGACY_WEB_URL,
	VERSION: process.env.ORGANON_VERSION || "0.0.0-dev",
};

/**
 * True for the CLI compiled into the desktop app bundle (baked at build time
 * by apps/desktop/scripts/build-bundled-cli.ts). The bundled CLI ships without
 * organon-host and lives inside the signed .app, so it can neither run the
 * host service standalone nor update itself in place.
 */
export function isDesktopBundled(): boolean {
	return process.env.ORGANON_CLI_CHANNEL === "desktop-bundled";
}
