import type { AgentProfile } from "renderer/routes/_authenticated/hooks/useAgentProfiles";
import { DEFAULT_CHAT_PROVIDER_FALLBACK } from "renderer/routes/_authenticated/providers/CollectionsProvider/dashboardSidebarLocal/schema";

type Backups = NonNullable<AgentProfile["backupModels"]>;
type BackupItem = Backups["order"][number];

/** The agent whose backups stand in for an agent, or a chat, that has none of its own. */
export const DEFAULT_AGENT_ID = "default";
/** OpenBot's limit (agent_profiles.rs BACKUP_MAX). */
export const MAX_BACKUPS = 8;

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

/** The saved provider list as the default agent's backups. A list turned off moves no chat. */
export function defaultBackups(
	saved: {
		enabled: boolean;
		order: readonly string[];
	} = DEFAULT_CHAT_PROVIDER_FALLBACK,
): Backups {
	const order = saved.enabled ? saved.order : [];
	return {
		automatic: true,
		order: order.slice(0, MAX_BACKUPS).map(backupItemFromKey),
	};
}

/**
 * The backups a chat moves along, as the Rust host reads them (`backup_order`): its agent's own,
 * else the default agent's. `base` is undefined while the default agent has none saved.
 */
export function chatBackups(
	agents: readonly AgentProfile[] | undefined,
	agentProfileId: string | undefined,
): {
	own: string[] | null;
	base: { enabled: boolean; order: string[] } | undefined;
	/** The chat waits for the person instead of moving alone. */
	asks: boolean;
} {
	const find = (id: string) => agents?.find((agent) => agent.id === id);
	const named = agentProfileId !== undefined ? find(agentProfileId) : undefined;
	const own =
		agentProfileId === DEFAULT_AGENT_ID
			? null
			: agentBackupKeys(named?.backupModels);
	const shared = find(DEFAULT_AGENT_ID)?.backupModels;
	const order = agentBackupKeys(shared);
	// An agent with rules does not run where they cannot be kept (`RulesBy::None`).
	const keeps = (key: string) =>
		!named?.rules || !/^(opencode|pi)(:|$)/.test(key);
	return {
		own: own?.filter(keeps) ?? null,
		base: shared
			? { enabled: order !== null, order: order?.filter(keeps) ?? [] }
			: undefined,
		// An agent that is not read (loading, gone, host off) asks too.
		asks:
			(agentProfileId !== undefined && !named) ||
			(own ? named?.backupModels : shared)?.automatic === false,
	};
}
