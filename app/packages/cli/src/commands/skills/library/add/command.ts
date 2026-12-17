import { CLIError, number, string } from "@organon/cli-framework";
import { command } from "../../../../lib/command";
import {
	agentOption,
	givenNote,
	giveSkill,
	thisHost,
} from "../../../../lib/skill-library";

export default command({
	description:
		"Give an agent a skill of the library, or another revision of it",
	options: {
		name: string().required().desc("Skill name"),
		revision: number().int().min(1).desc("Revision (default: the latest)"),
		...agentOption,
	},
	run: async ({ ctx, options }) => {
		const agent = options.agent;
		if (!agent)
			throw new CLIError(
				"No agent",
				"This chat runs without one: pass --agent",
			);
		const host = await thisHost(ctx);
		const { slug, revision, path } = await host.skillLibrary.get.query({
			slug: options.name,
			revision: options.revision,
		});
		const given = await giveSkill(
			host,
			agent,
			{ slug, path },
			{ onlyUpdate: false },
		);
		return {
			data: { slug, revision, agent, enabled: given === "on" },
			message: `Agent ${agent} has ${slug}, revision ${revision}. ${givenNote(given)}`,
		};
	},
});
