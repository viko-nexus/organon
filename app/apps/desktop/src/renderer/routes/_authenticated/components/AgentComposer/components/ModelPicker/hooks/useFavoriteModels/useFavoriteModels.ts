import { useCallback, useState } from "react";

const STORAGE_KEY = "chatFavoriteModels";
const MAX_FAVORITES = 24;

export type FavoriteModel = {
	presetId: string;
	/** Absent in favorites saved before agent configs had tabs of their own. */
	configId?: string;
	id: string;
	label: string;
};

function isFavoriteModel(value: unknown): value is FavoriteModel {
	if (typeof value !== "object" || value === null) return false;
	const { presetId, configId, id, label } = value as Record<string, unknown>;
	return (
		typeof presetId === "string" &&
		(configId === undefined || typeof configId === "string") &&
		typeof id === "string" &&
		typeof label === "string"
	);
}

function readFavorites(): FavoriteModel[] {
	try {
		const parsed: unknown = JSON.parse(
			window.localStorage.getItem(STORAGE_KEY) ?? "[]",
		);
		return Array.isArray(parsed)
			? parsed.filter(isFavoriteModel).slice(-MAX_FAVORITES)
			: [];
	} catch {
		return [];
	}
}

const same = (a: FavoriteModel, b: FavoriteModel) =>
	a.presetId === b.presetId && a.configId === b.configId && a.id === b.id;

export function toggleFavorite(
	favorites: FavoriteModel[],
	model: FavoriteModel,
): FavoriteModel[] {
	return favorites.some((favorite) => same(favorite, model))
		? favorites.filter((favorite) => !same(favorite, model))
		: [...favorites, model].slice(-MAX_FAVORITES);
}

export function useFavoriteModels() {
	const [favorites, setFavorites] = useState(readFavorites);
	const toggle = useCallback((model: FavoriteModel) => {
		setFavorites((previous) => {
			const next = toggleFavorite(previous, model);
			try {
				if (next.length === 0) window.localStorage.removeItem(STORAGE_KEY);
				else window.localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
			} catch {}
			return next;
		});
	}, []);
	return { favorites, toggle };
}
