import type { UsageAccount } from "renderer/hooks/host-service/useHostUsageQuota";
import { isManagedAgent, type QuotaAgent } from "../visibleQuotaAgents";

/**
 * Every provider card offers the same actions (Add account, Switch sign-in,
 * Remove). One that cannot run is shown disabled with its reason, so the
 * cards read the same and nothing silently disappears.
 */
export type AccountAction =
	| { enabled: true }
	| {
			enabled: false;
			/**
			 * agent_own_login: the agent's own sign-in, which it also uses outside
			 * Organon; removing it would sign the agent out everywhere.
			 * signs_in_elsewhere: the provider signs in only in its own app or CLI.
			 */
			reason: "agent_own_login" | "signs_in_elsewhere";
	  };

const ENABLED: AccountAction = { enabled: true };
const ELSEWHERE: AccountAction = {
	enabled: false,
	reason: "signs_in_elsewhere",
};

export function addAccountAction(agent: QuotaAgent): AccountAction {
	return isManagedAgent(agent) ? ENABLED : ELSEWHERE;
}

export function accountActions(
	account: Pick<UsageAccount, "agent" | "selection">,
): { switchSignIn: AccountAction; remove: AccountAction } {
	if (!isManagedAgent(account.agent)) {
		return { switchSignIn: ELSEWHERE, remove: ELSEWHERE };
	}
	return {
		switchSignIn: ENABLED,
		remove:
			account.selection === null
				? { enabled: false, reason: "agent_own_login" }
				: ENABLED,
	};
}

/**
 * An agent with no sign-in of its own yet gets the new account as its own
 * (system-default) sign-in, the one it uses wherever it runs, as Claude Code's
 * Keychain login is. Only further accounts become separate Organon profiles.
 */
export function addsOwnLogin(
	accounts: ReadonlyArray<Pick<UsageAccount, "agent" | "selection">>,
	agent: QuotaAgent,
): boolean {
	return !accounts.some(
		(account) => account.agent === agent && account.selection === null,
	);
}
