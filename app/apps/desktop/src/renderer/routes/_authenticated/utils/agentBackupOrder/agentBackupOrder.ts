import type { AgentProfile } from "renderer/routes/_authenticated/hooks/useAgentProfiles";

type BackupItem = NonNullable<AgentProfile["backupModels"]>["order"][number];

const NINE_ROUTER = "9router";
/** The model of an entry that names none: the provider's own default. */
const DEFAULT_MODEL = "default";
/** The system login (`claude:`): its selection is empty, which the agent store refuses. */
const SYSTEM_LOGIN = "system-login";

/**
 * An agent's backup models as provider list keys (D-88): `claude:<login>`, `9router:<model>`, or a
 * provider alone. A login is the account; 9Router's detail is its model.
 */
export function backupItemKey(item: BackupItem): string {
	if (item.provider === NINE_ROUTER) {
		return item.model !== DEFAULT_MODEL
			? `${NINE_ROUTER}:${item.model}`
			: NINE_ROUTER;
	}
	if (item.providerAccountId === SYSTEM_LOGIN) return `${item.provider}:`;
	return item.providerAccountId
		? `${item.provider}:${item.providerAccountId}`
		: item.provider;
}

export function backupItemFromKey(key: string): BackupItem {
	const at = key.indexOf(":");
	const provider = at < 0 ? key : key.slice(0, at);
	const detail = at < 0 ? null : key.slice(at + 1);
	if (provider === NINE_ROUTER) {
		return { provider, model: detail ?? DEFAULT_MODEL };
	}
	return {
		provider,
		model: DEFAULT_MODEL,
		providerAccountId: detail === "" ? SYSTEM_LOGIN : detail,
	};
}

/** The keys an agent's chats fall back along, or null when the agent has none of its own. */
export function agentBackupKeys(
	backupModels: AgentProfile["backupModels"] | undefined,
): string[] | null {
	const order = backupModels?.order ?? [];
	return order.length > 0 ? order.map(backupItemKey) : null;
}
