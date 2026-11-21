import { create } from "zustand";
import type { ServerHealth } from "../../servers/components/ServersView/utils/serverHealth";

export interface ServersAttention {
	count: number;
	critical: boolean;
}

export function serversAttention(
	byAlias: Record<string, ServerHealth>,
): ServersAttention {
	const levels = Object.values(byAlias).filter(
		(health) => health !== "ok" && health !== "unknown",
	);
	return {
		count: levels.length,
		critical: levels.includes("critical"),
	};
}

/** The last health of each shown server, from readings taken this session. */
export const useServersHealth = create<{
	byAlias: Record<string, ServerHealth>;
	set: (alias: string, health: ServerHealth) => void;
	retain: (aliases: string[]) => void;
}>((set) => ({
	byAlias: {},
	set: (alias, health) =>
		set((state) =>
			state.byAlias[alias] === health
				? state
				: { byAlias: { ...state.byAlias, [alias]: health } },
		),
	retain: (aliases) =>
		set((state) => {
			const kept = Object.fromEntries(
				Object.entries(state.byAlias).filter(([alias]) =>
					aliases.includes(alias),
				),
			);
			return Object.keys(kept).length === Object.keys(state.byAlias).length
				? state
				: { byAlias: kept };
		}),
}));
