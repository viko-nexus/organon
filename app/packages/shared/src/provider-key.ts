/**
 * A custom provider's API key lives in the login keychain (D-96). Its agent config carries only
 * the keychain account in this variable; the claude wrapper reads the key at launch.
 */
export const PROVIDER_KEY_ENV = "ORGANON_PROVIDER_KEY";
export const PROVIDER_KEYCHAIN_SERVICE = "Organon provider";
/** Sent when no wrapper replaces it, so Claude Code never sends its own login to the provider. */
export const PROVIDER_KEY_PLACEHOLDER = "organon-keychain";

/**
 * `/usr/bin/security`, by absolute path so nothing on `PATH` stands in for it. Tests and dev E2E
 * set `ORGANON_SECURITY_BIN` to a fake so they never reach the real Keychain. The release bundle
 * replaces `process.env.NODE_ENV` with "production" at build time, so it never reads the variable.
 */
export function providerKeySecurityBin(
	env: Record<string, string | undefined> = process.env,
): string {
	const devOrTest =
		process.env.NODE_ENV === "development" || process.env.NODE_ENV === "test";
	return (devOrTest && env.ORGANON_SECURITY_BIN) || "/usr/bin/security";
}
