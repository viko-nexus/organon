import type { HostAgentConfig } from "@organon/host-service/settings";

type AgentLike = Pick<HostAgentConfig, "id" | "presetId" | "parentId">;

export interface BarPresetLike {
	id: string;
	agentId?: string;
	pinnedToBar?: boolean;
	tabOrder: number;
}

export interface AgentListRow<T extends AgentLike> {
	config: T;
	/** A provider runs a program; a role is a named variant of a provider. */
	kind: "provider" | "role";
	/** Shown in the workspace presets bar. Roles never are: they are launched
	 * from their provider's menu there. */
	shownInBar: boolean;
}

/** A role is a named variant of a provider agent (Claude › Tester). */
export function isRole(config: Pick<AgentLike, "parentId">): boolean {
	return config.parentId != null;
}

/** Presets linked to an agent. Older rows link by built-in preset id. */
export function linkedPresets<P extends BarPresetLike>(
	config: Pick<AgentLike, "id" | "presetId">,
	presets: readonly P[],
): P[] {
	return presets.filter(
		(preset) =>
			preset.agentId !== undefined &&
			(preset.agentId === config.id || preset.agentId === config.presetId),
	);
}

/** Same rule as the presets bar: only an explicit `false` hides a preset. */
function isVisibleInBar(preset: BarPresetLike): boolean {
	return preset.pinnedToBar !== false;
}

/** The first visible linked preset in bar order, or null when none is shown. */
export function primaryBarPreset<P extends BarPresetLike>(
	config: Pick<AgentLike, "id" | "presetId">,
	presets: readonly P[],
): P | null {
	let best: P | null = null;
	for (const preset of linkedPresets(config, presets)) {
		if (!isVisibleInBar(preset)) continue;
		if (best === null || preset.tabOrder < best.tabOrder) best = preset;
	}
	return best;
}

/**
 * The agent list: providers, with the ones shown in the bar first in bar
 * order and the rest in their configured order, each followed by its roles.
 * A role whose provider is missing is listed as a provider.
 */
export function buildAgentListRows<T extends AgentLike>(
	configs: readonly T[],
	presets: readonly BarPresetLike[],
): AgentListRow<T>[] {
	const ids = new Set(configs.map((config) => config.id));
	const rolesByParent = new Map<string, T[]>();
	const providers: T[] = [];
	for (const config of configs) {
		if (config.parentId && ids.has(config.parentId)) {
			const siblings = rolesByParent.get(config.parentId) ?? [];
			siblings.push(config);
			rolesByParent.set(config.parentId, siblings);
		} else {
			providers.push(config);
		}
	}

	const shown: Array<{ config: T; rank: number }> = [];
	const hidden: T[] = [];
	for (const config of providers) {
		const primary = primaryBarPreset(config, presets);
		if (primary) shown.push({ config, rank: primary.tabOrder });
		else hidden.push(config);
	}
	// Array.prototype.sort is stable, so ties keep the configured order.
	shown.sort((a, b) => a.rank - b.rank);

	const rows: AgentListRow<T>[] = [];
	const pushProvider = (config: T, shownInBar: boolean) => {
		rows.push({ config, kind: "provider", shownInBar });
		for (const role of rolesByParent.get(config.id) ?? []) {
			rows.push({ config: role, kind: "role", shownInBar: false });
		}
	};
	for (const entry of shown) pushProvider(entry.config, true);
	for (const config of hidden) pushProvider(config, false);
	return rows;
}

/** Providers can be dragged among providers with the same bar visibility. */
export function sameDragBucket(
	a: Pick<AgentListRow<AgentLike>, "kind" | "shownInBar">,
	b: Pick<AgentListRow<AgentLike>, "kind" | "shownInBar">,
): boolean {
	return (
		a.kind === "provider" &&
		b.kind === "provider" &&
		a.shownInBar === b.shownInBar
	);
}

/**
 * New bar positions after one agent is dragged onto another, the way the bar's
 * own drag works: the moved agent's first visible preset takes the target's
 * place in the whole bar and every preset is renumbered, so nothing else
 * changes its relative order.
 */
export function planBarMove(
	moved: Pick<AgentLike, "id" | "presetId">,
	target: Pick<AgentLike, "id" | "presetId">,
	presets: readonly BarPresetLike[],
): Array<{ presetId: string; tabOrder: number }> {
	const movedPreset = primaryBarPreset(moved, presets);
	const targetPreset = primaryBarPreset(target, presets);
	if (!movedPreset || !targetPreset || movedPreset.id === targetPreset.id) {
		return [];
	}
	// Array.prototype.sort is stable, so equal tabOrders keep their order.
	const ordered = [...presets].sort((a, b) => a.tabOrder - b.tabOrder);
	const from = ordered.findIndex((preset) => preset.id === movedPreset.id);
	const to = ordered.findIndex((preset) => preset.id === targetPreset.id);
	const [item] = ordered.splice(from, 1);
	if (!item) return [];
	ordered.splice(to, 0, item);
	return ordered.flatMap((preset, index) =>
		preset.tabOrder === index ? [] : [{ presetId: preset.id, tabOrder: index }],
	);
}

/**
 * Full configured order after one subset was reordered: the subset's ids take
 * the positions the subset held before, every other id stays where it was.
 */
export function mergeSubsetOrder(
	allIds: readonly string[],
	reorderedSubset: readonly string[],
): string[] {
	const subset = new Set(reorderedSubset);
	const next = [...reorderedSubset];
	return allIds.map((id) => (subset.has(id) ? (next.shift() ?? id) : id));
}

/** Ids of agents that are roles, whose presets the bar does not show. */
export function roleAgentIds(
	configs: ReadonlyArray<Pick<AgentLike, "id" | "parentId">>,
): Set<string> {
	return new Set(
		configs.filter((config) => isRole(config)).map((config) => config.id),
	);
}
