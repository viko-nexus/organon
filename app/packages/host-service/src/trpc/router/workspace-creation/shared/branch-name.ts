import { TRPCError } from "@trpc/server";

/** git reads a name starting with "-" as an option (`-b -D` deletes a branch). */
export function assertBranchNotOption(branch: string): void {
	if (branch.startsWith("-")) {
		throw new TRPCError({
			code: "BAD_REQUEST",
			message: `"${branch}" is not a valid branch name`,
		});
	}
}
