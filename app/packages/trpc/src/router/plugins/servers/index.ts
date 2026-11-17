import type { CallToolResult, Tool } from "@modelcontextprotocol/sdk/types.js";
import {
	isOrganonHosted,
	type OrganonHostedPlugin,
} from "@organon/shared/plugins";
import type { ConnectionSecrets } from "../../../lib/connectors/upsert";
import { gmailServer } from "./gmail";
import { googleCalendarServer } from "./google-calendar";
import { slackServer } from "./slack";
import { ynabServer } from "./ynab";

export interface FirstPartyServer {
	getTools(): Tool[];
	callTool(
		name: string,
		args: Record<string, unknown>,
		credential: string,
	): Promise<CallToolResult>;
	credential(secrets: ConnectionSecrets): string;
}

export const FIRST_PARTY_SERVERS: Record<
	OrganonHostedPlugin,
	FirstPartyServer
> = {
	gmail: gmailServer,
	"google-calendar": googleCalendarServer,
	slack: slackServer,
	ynab: ynabServer,
};

export function firstPartyServer(name: string): FirstPartyServer | undefined {
	return isOrganonHosted(name)
		? FIRST_PARTY_SERVERS[name as OrganonHostedPlugin]
		: undefined;
}
