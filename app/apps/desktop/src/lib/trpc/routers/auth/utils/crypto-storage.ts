// The implementation lives in @organon/shared so a headless script (cloud
// sandbox setup, seeding a real session before the desktop ever launches) can
// produce a file this app can decrypt, without depending on apps/desktop.
export { decrypt, encrypt } from "@organon/shared/auth-token-crypto";
