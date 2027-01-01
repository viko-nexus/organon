import { number, string, table } from "@organon/cli-framework";
import { command } from "../../../../lib/command";

export default command({
	description: "List members of the active organization",
	options: {
		search: string().alias("s").desc("Search by name or email"),
		limit: number().default(50).desc("Max results"),
	},
	display: (data) =>
		table(
			data as Record<string, unknown>[],
			["name", "email", "role", "id"],
			["NAME", "EMAIL", "ROLE", "ID"],
		),
	run: async ({ ctx, options }) => {
		const search = options.search?.toLowerCase();
		const members = await ctx.api.organization.listMembers.query();
		return members
			.filter(
				({ user }) =>
					!search ||
					user.name.toLowerCase().includes(search) ||
					user.email.toLowerCase().includes(search),
			)
			.slice(0, options.limit)
			.map(({ role, user }) => ({
				id: user.id,
				name: user.name,
				email: user.email,
				image: user.image,
				role,
			}));
	},
});
