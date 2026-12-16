import type { HostAgentConfig } from "@organon/host-service/settings";

type AgentLike = Pick<HostAgentConfig, "id" | "presetId">;

export interface BarPresetLike {
	id: string;
	agentId?: string;
	pinnedToBar?: boolean;
	tabOrder: number;
}

export interface AgentListRow<T extends AgentLike> {
	config: T;
	/** Shown in the workspace presets bar. */
	shownInBar: boolean;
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
 * The provider list: the ones shown in the bar first, in bar order, and the
 * rest in their configured order.
 */
export function buildAgentListRows<T extends AgentLike>(
	configs: readonly T[],
	presets: readonly BarPresetLike[],
): AgentListRow<T>[] {
	const shown: Array<{ config: T; rank: number }> = [];
	const hidden: T[] = [];
	for (const config of configs) {
		const primary = primaryBarPreset(config, presets);
		if (primary) shown.push({ config, rank: primary.tabOrder });
		else hidden.push(config);
	}
	// Array.prototype.sort is stable, so ties keep the configured order.
	shown.sort((a, b) => a.rank - b.rank);

	return [
		...shown.map(({ config }) => ({ config, shownInBar: true })),
		...hidden.map((config) => ({ config, shownInBar: false })),
	];
}

/** Providers can be dragged among providers with the same bar visibility. */
export function sameDragBucket(
	a: Pick<AgentListRow<AgentLike>, "shownInBar">,
	b: Pick<AgentListRow<AgentLike>, "shownInBar">,
): boolean {
	return a.shownInBar === b.shownInBar;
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
