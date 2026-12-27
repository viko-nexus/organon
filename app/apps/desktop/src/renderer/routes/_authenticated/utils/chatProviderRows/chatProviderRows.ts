import { acpHarnessForPreset } from "@organon/chat/core";
import type { AgentChoice } from "@organon/chat-ui/ModelPicker";
import { getAgentModelSupport } from "@organon/shared/agent-models";
import { switchableChatPresets } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/ChatPane/components/AcpChatPane/utils/switchableChatPresets";
import { isCustomProvider } from "renderer/routes/_authenticated/settings/providers/components/ProviderList/utils/customProviders";
import {
	type FallbackAccount,
	fallbackAccountKey,
	switchableAccounts,
} from "../fallbackOrder";
import {
	isCustomProviderKey,
	isNineRouterConfig,
	NINE_ROUTER_KEY,
	type ProviderEntry,
} from "../providerEntries";

interface Config {
	id: string;
	presetId: string;
	label: string;
	env?: Record<string, string>;
}

type Account = FallbackAccount & {
	status: string;
	email?: string | null;
	sourceLabel: string;
};

export type ChatProviderRow = AgentChoice & { key: string };

/**
 * The rows of the chat panel's agent picker (phase 25): the provider list's entries this host
 * can run as a chat, in its order, then each chat agent the list does not name, then 9Router.
 * `currentPresetId` is the chat's own agent, offered even when the host did not report it.
 */
export function chatProviderRows<A extends Account>({
	configs,
	installedPresetIds,
	currentPresetId,
	providerList,
	usageQuota,
}: {
	configs: readonly Config[];
	installedPresetIds: readonly string[] | undefined;
	currentPresetId?: string;
	providerList: readonly ProviderEntry[];
	usageQuota: readonly A[];
}) {
	const presetIds = switchableChatPresets(
		[...new Set(configs.map((config) => config.presetId))].filter((presetId) =>
			acpHarnessForPreset(presetId),
		),
		installedPresetIds,
		currentPresetId ?? "",
	);
	const nineRouter = presetIds.includes("claude")
		? configs.find(isNineRouterConfig)
		: undefined;
	const labelOf = (presetId: string) =>
		configs.find(
			(config) =>
				config.presetId === presetId &&
				config.id !== nineRouter?.id &&
				!isCustomProvider(config),
		)?.label ?? presetId;
	const modelsOf = (presetId: string) =>
		(getAgentModelSupport(presetId)?.models ?? []).map(({ id, label }) => ({
			id,
			label,
		}));
	const accounts = switchableAccounts(usageQuota).filter((account) =>
		presetIds.includes(account.agent),
	);
	// An entry this chat cannot run keeps its place, so the chat still knows where it stands.
	const entries = providerList.map((entry) =>
		entry.launch &&
		presetIds.includes(entry.launch.presetId) &&
		(!entry.launch.configId ||
			entry.launch.configId === nineRouter?.id ||
			isCustomProviderKey(entry.key))
			? entry
			: { ...entry, launch: null },
	);
	// The tabs are the provider list's entries, in its order.
	const rows: ChatProviderRow[] = entries.flatMap(
		({ key, label, iconId, launch }) => {
			if (!launch) return [];
			const login = accounts.find(
				(account) => fallbackAccountKey(account) === launch.account,
			);
			const tabLabel = launch.configId
				? launch.configId === nineRouter?.id
					? nineRouter?.label
					: undefined
				: login
					? (login.email?.split("@")[0] ?? login.sourceLabel)
					: undefined;
			return [
				{
					key,
					presetId: launch.presetId,
					...(launch.configId ? { configId: launch.configId } : {}),
					iconId,
					label,
					...(tabLabel ? { tabLabel } : {}),
					// A custom endpoint serves its own models, never Claude's.
					models: launch.model
						? [{ id: launch.model, label: launch.model }]
						: isCustomProviderKey(key)
							? []
							: modelsOf(launch.presetId),
				},
			];
		},
	);
	// Agents the list does not name keep a tab, after it.
	for (const presetId of presetIds) {
		if (!rows.some((row) => row.presetId === presetId && !row.configId)) {
			rows.push({
				key: presetId,
				presetId,
				label: labelOf(presetId),
				models: modelsOf(presetId),
			});
		}
	}
	if (nineRouter && !rows.some((row) => row.configId === nineRouter.id)) {
		rows.push({
			key: NINE_ROUTER_KEY,
			presetId: "claude",
			configId: nineRouter.id,
			label: nineRouter.label,
			models: modelsOf("claude"),
		});
	}
	return { presetIds, nineRouter, accounts, entries, rows, labelOf };
}
