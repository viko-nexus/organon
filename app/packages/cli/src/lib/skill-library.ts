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
		throw new CLIError(
			"No active organization",
			"Run: organon organization switch <id-or-slug>",
		);
	const target = await resolveHostTarget({
		requestedHostId: getHostId(),
		organizationId,
		userJwt: ctx.bearer,
		api: ctx.api,
	});
	return target.client;
}

export const givenNote = (given: "on" | "off" | "missing") =>
	given === "on"
		? "New chats use it."
		: "It is switched off for this agent, so chats do not use it.";

/**
 * Gives an agent a revision of the library. The host asks for a yes only for changes by hand;
 * a skill of that name from elsewhere would be lost as well, so that is the user's to decide.
 */
export async function giveSkill(
	host: HostServiceClient,
	agent: string,
	{ slug, path }: { slug: string; path: string },
	{ onlyUpdate }: { onlyUpdate: boolean },
): Promise<"on" | "off" | "missing"> {
	const { skills } = await host.agentProfiles.listSkills.query({ id: agent });
	const has = skills.filter((skill) => skill.slug === slug);
	if (!has.length && onlyUpdate) return "missing";
	if (has.some((skill) => skill.revision === null))
		throw new CLIError(
			`It has another ${slug}, changed by hand or not from the library`,
			"The user can replace it in Settings, Agents, Skills",
		);
	await host.agentProfiles.installSkill.mutate({ id: agent, path });
	// An update leaves a skill that is switched off as it is.
	return has.some((skill) => !skill.enabled) ? "off" : "on";
}
