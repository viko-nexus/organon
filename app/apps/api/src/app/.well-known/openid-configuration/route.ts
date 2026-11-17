import { oauthProviderOpenIdConfigMetadata } from "@better-auth/oauth-provider";
import { auth } from "@organon/auth/server";

export const GET = oauthProviderOpenIdConfigMetadata(auth);
