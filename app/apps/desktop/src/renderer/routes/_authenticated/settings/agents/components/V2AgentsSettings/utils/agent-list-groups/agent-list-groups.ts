import type { HostAgentConfig } from "@organon/host-service/settings";

type AgentLike = Pick<HostAgentConfig, "id" | "presetId" | "args">;

export interface BarPresetLike {
	id: string;
	agentId?: string;
	pinnedToBar?: boolean;
	tabOrder: number;
}

export type AgentGroupId = "roles" | "providers";

export interface AgentListRow<T extends AgentLike> {
	config: T;
	/** Shown in the workspace presets bar: a linked preset is visible there. */
	shownInBar: boolean;
	group: AgentGroupId;
}

export interface AgentListGroups<T extends AgentLike> {
	roles: AgentListRow<T>[];
	providers: AgentListRow<T>[];
}

/** A role agent runs Claude Code as a named agent (`--agent <role>`). */
export function isRoleAgent(config: Pick<AgentLike, "args">): boolean {
	return config.args.some(
		(arg) => arg === "--agent" || arg.startsWith("--agent="),
	);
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
 * Splits agents into roles and providers. In each group the agents shown in
 * the bar come first, in bar order; the rest keep their configured order.
 */
export function groupAgentConfigs<T extends AgentLike>(
	configs: readonly T[],
	presets: readonly BarPresetLike[],
): AgentListGroups<T> {
	const build = (group: AgentGroupId, members: T[]): AgentListRow<T>[] => {
		const shown: Array<{ row: AgentListRow<T>; rank: number }> = [];
		const hidden: AgentListRow<T>[] = [];
		for (const config of members) {
			const primary = primaryBarPreset(config, presets);
			if (primary) {
				shown.push({
					row: { config, shownInBar: true, group },
					rank: primary.tabOrder,
				});
			} else {
				hidden.push({ config, shownInBar: false, group });
			}
		}
		// Array.prototype.sort is stable, so ties keep the configured order.
		shown.sort((a, b) => a.rank - b.rank);
		return [...shown.map((entry) => entry.row), ...hidden];
	};
	return {
		roles: build("roles", configs.filter(isRoleAgent)),
		providers: build(
			"providers",
			configs.filter((config) => !isRoleAgent(config)),
		),
	};
}

/** Rows that can be dragged among each other: same group, same visibility. */
export function sameDragBucket(
	a: Pick<AgentListRow<AgentLike>, "group" | "shownInBar">,
	b: Pick<AgentListRow<AgentLike>, "group" | "shownInBar">,
): boolean {
	return a.group === b.group && a.shownInBar === b.shownInBar;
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
