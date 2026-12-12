/**
 * A custom provider's API key lives in the login keychain (D-96). Its agent config carries only
 * the keychain account in this variable; the claude wrapper reads the key at launch.
 */
export const PROVIDER_KEY_ENV = "ORGANON_PROVIDER_KEY";
export const PROVIDER_KEYCHAIN_SERVICE = "Organon provider";
/** Sent when no wrapper replaces it, so Claude Code never sends its own login to the provider. */
export const PROVIDER_KEY_PLACEHOLDER = "organon-keychain";
