import { z } from "zod";
import { protectedProcedure, queryProcedure, router } from "../../index";
import { needsRustHost } from "../agent-profiles";

const provider = z.enum(["claude", "codex"]);
const strategy = z.enum(["fillFirst", "spread"]);

/** One for each provider whose chats the Rust host runs. A login is named by
 * its profile folder, empty for the system login. */
export interface AccountPool {
	provider: z.infer<typeof provider>;
	enabled: boolean;
	strategy: z.infer<typeof strategy>;
	leftOut: string[];
	inUse: string | null;
}

// Answered by the Rust host (app-rs account_pools.rs), as agentProfiles.
export const accountPoolsRouter = router({
	get: queryProcedure.query((): { pools: AccountPool[] } => needsRustHost()),
	set: protectedProcedure
		.input(
			z.object({
				provider,
				enabled: z.boolean(),
				strategy,
				leftOut: z.array(z.string()).max(64),
			}),
		)
		.mutation((): { pools: AccountPool[] } => needsRustHost()),
});
