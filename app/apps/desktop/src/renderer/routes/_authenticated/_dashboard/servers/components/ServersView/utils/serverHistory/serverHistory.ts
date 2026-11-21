import { create } from "zustand";

export interface HistoryPoint {
	at: number;
	cpu: number | null;
	memory: number | null;
	disk: number | null;
}

/** About an hour at one reading a minute; kept in memory for this session only. */
export const HISTORY_LIMIT = 120;

export function appendHistoryPoint(
	points: HistoryPoint[],
	point: HistoryPoint,
): HistoryPoint[] {
	if (points.at(-1)?.at === point.at) return points;
	return [...points, point].slice(-HISTORY_LIMIT);
}

export const useServerHistory = create<{
	byAlias: Record<string, HistoryPoint[]>;
	add: (alias: string, point: HistoryPoint) => void;
}>((set) => ({
	byAlias: {},
	add: (alias, point) =>
		set((state) => {
			const current = state.byAlias[alias] ?? [];
			const next = appendHistoryPoint(current, point);
			return next === current
				? state
				: { byAlias: { ...state.byAlias, [alias]: next } };
		}),
}));
