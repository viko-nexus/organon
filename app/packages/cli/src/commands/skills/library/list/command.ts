import { table } from "@organon/cli-framework";
import { command } from "../../../../lib/command";
import { thisHost } from "../../../../lib/skill-library";

export default command({
	description:
		"List the skills in the library, with the latest revision of each",
	display: (data) =>
		table(
			(data ?? []) as unknown as Record<string, unknown>[],
			["slug", "revision", "description"],
			["SKILL", "REVISION", "DESCRIPTION"],
			[30, 8, 80],
		),
	run: async ({ ctx }) => {
		const host = await thisHost(ctx);
		return (await host.skillLibrary.list.query()).skills;
	},
});
