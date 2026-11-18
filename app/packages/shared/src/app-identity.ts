// Kept separate from constants.ts: apps/mobile/app.config.ts imports this, and
// every file it imports is an input to the Expo runtime fingerprint.

const IOS_TEAM_ID = "NV9657CS5A";
const IOS_BUNDLE_ID = "sh.organon.mobile";

export const IOS_APP = {
	TEAM_ID: IOS_TEAM_ID,
	BUNDLE_ID: IOS_BUNDLE_ID,
	APP_ID: `${IOS_TEAM_ID}.${IOS_BUNDLE_ID}`,
} as const;

export const ANDROID_APP = {
	PACKAGE: "com.organon.mobile",
} as const;

// Mobile bundles inline only EXPO_PUBLIC_*. The desktop renderer has no
// process global; its build defines NEXT_PUBLIC_ROOT_DOMAIN non-empty, so the
// second read never runs there.
export function readRootDomain(): string {
	return (
		process.env.NEXT_PUBLIC_ROOT_DOMAIN ||
		process.env.EXPO_PUBLIC_ROOT_DOMAIN ||
		"organon.localhost"
	);
}

export const ROOT_DOMAIN = readRootDomain();

// Organon has no hosted service: the API is the local server on this machine
// (phase 1 step 4), and the project's own pages live in its repository.
export const CANONICAL_URLS = {
	MARKETING: "https://github.com/viko-nexus/organon",
	API: "http://127.0.0.1:4890",
	APP: "http://127.0.0.1:4890",
	DOCS: "https://github.com/viko-nexus/organon/tree/main/docs",
} as const;
