import { number, string } from "@organon/cli-framework";
import { command } from "../../../../lib/command";
import { thisHost } from "../../../../lib/skill-library";

export default command({
	description:
		"Read a skill of the library: its folder, instructions, files and revisions",
	options: {
		name: string().required().desc("Skill name"),
		revision: number().int().min(1).desc("Revision (default: the latest)"),
	},
	run: async ({ ctx, options }) => {
		const host = await thisHost(ctx);
		const skill = await host.skillLibrary.get.query({
			slug: options.name,
			revision: options.revision,
		});
		return {
			data: skill,
			message: `${skill.slug}, revision ${skill.revision}: ${skill.description}\n${skill.path}\n\n${skill.instructions}`,
		};
	},
});
