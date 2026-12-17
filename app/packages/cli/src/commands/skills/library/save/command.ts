import { resolve } from "node:path";
import { CLIError, number, string } from "@organon/cli-framework";
import { command } from "../../../../lib/command";
import {
	agentOption,
	giveSkill,
	thisHost,
} from "../../../../lib/skill-library";

export default command({
	description:
		"Save a folder with a SKILL.md as a new skill, or as the next revision of one, and give it to the agent",
	options: {
		path: string().required().desc("Folder with the SKILL.md"),
		revise: number()
			.int()
			.min(1)
			.desc("Revision this one is based on; leave out for a new skill"),
		...agentOption,
	},
	run: async ({ ctx, options }) => {
		const host = await thisHost(ctx);
		const { slug, revision, path } = await host.skillLibrary.saveFolder.mutate({
			path: resolve(options.path),
			expectedRevision: options.revise ?? 0,
		});
		const saved = `Saved ${slug} as revision ${revision}`;
		const done = (installed: boolean, note: string) => ({
			data: { slug, revision, path, installed },
			message: `${saved}${note}`,
		});
		const agent = options.agent;
		if (!agent)
			return done(false, ". No agent has it yet: this chat runs without one.");
		try {
			const given = await giveSkill(
				host,
				agent,
				{ slug, path },
				// A revision reaches only an agent that has the skill already.
				{ onlyUpdate: !!options.revise },
			);
			if (!given)
				return done(false, `. Agent ${agent} does not have this skill.`);
		} catch (error) {
			throw new CLIError(
				`${saved}, but agent ${agent} did not get it: ${error instanceof Error ? error.message : String(error)}`,
				`Do not save it again. Once that is solved, run: organon skills library add --name ${slug} --revision ${revision} --agent ${agent}`,
			);
		}
		return done(true, ` and gave it to agent ${agent}. New chats use it.`);
	},
});
