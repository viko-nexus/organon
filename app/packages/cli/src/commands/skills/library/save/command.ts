import { resolve } from "node:path";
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
		const done = (given: "on" | "off" | "missing", note: string) => ({
			data: {
				slug,
				revision,
				path,
				installed: given !== "missing",
				enabled: given === "on",
			},
			message: `${saved}${note}`,
		});
		const agent = options.agent;
		if (!agent)
			return done(
				"missing",
				". No agent has it yet: this chat runs without one.",
			);
		try {
			const given = await giveSkill(
				host,
				agent,
				{ slug, path },
				// A revision reaches only an agent that has the skill already.
				{ onlyUpdate: !!options.revise },
			);
			if (given === "missing")
				return done(given, `. Agent ${agent} does not have this skill.`);
			return done(given, ` and gave it to agent ${agent}. ${givenNote(given)}`);
		} catch (error) {
			throw new CLIError(
				`${saved}, but agent ${agent} did not get it: ${error instanceof Error ? error.message : String(error)}`,
				`Do not save it again. Once that is solved, run: organon skills library add --name ${slug} --revision ${revision} --agent ${agent}`,
			);
		}
	},
});
