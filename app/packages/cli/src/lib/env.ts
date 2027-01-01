import { CANONICAL_URLS } from "@organon/shared/constants";

/**
 * Where this CLI points. Production is the default; a dev build is pointed
 * elsewhere by setting these when it runs, never by baking them in — a binary
 * that ignored the variable is what made a production key look invalid when
 * the desktop's bundled CLI checked it against a local stack. `ORGANON_VERSION`
 * stays baked: it is this build's identity, not an address.
 */

// The origin of the web links the CLI prints.
export const LEGACY_WEB_URL = "http://127.0.0.1:4890";

export const env = {
	RELAY_URL: process.env.RELAY_URL || "http://127.0.0.1:4890",
	REALTIME_URL: process.env.REALTIME_URL || "http://127.0.0.1:4890",
	ORGANON_API_URL: process.env.ORGANON_API_URL || CANONICAL_URLS.API,
	ORGANON_WEB_URL: process.env.ORGANON_WEB_URL || LEGACY_WEB_URL,
	VERSION: process.env.ORGANON_VERSION || "0.0.0-dev",
};
