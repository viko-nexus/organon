import { CLIError, string } from "@organon/cli-framework";
import { getHostId } from "@organon/shared/host-info";
import type { CliContext } from "./command";
import { type HostServiceClient, resolveHostTarget } from "./host-target";

/** The agent this chat runs as, unless another is named. */
export const agentOption = {
	agent: string()
		.env("ORGANON_AGENT_PROFILE_ID")
		.desc("Agent ID (default: the agent this chat runs as)"),
};

/** The library is a folder of this machine, so its commands take no --host. */
export async function thisHost(ctx: CliContext): Promise<HostServiceClient> {
	const organizationId = ctx.config.organizationId;
	if (!organizationId)
		throw new CLIError("No active organization", "Run: organon auth login");
	const target = await resolveHostTarget({
		requestedHostId: getHostId(),
		organizationId,
		userJwt: ctx.bearer,
		api: ctx.api,
	});
	return target.client;
}
