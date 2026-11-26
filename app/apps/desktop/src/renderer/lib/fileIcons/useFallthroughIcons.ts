import type { FileTree } from "@pierre/trees";
import { useEffect } from "react";
import { loadFallthroughIcons } from "./loadFallthroughIcons";

/**
 * Puts the vscode-icons set (D-72) on a `@pierre/trees` model once its sprite
 * has loaded. The model renders with Pierre's icons first; ours replace them
 * async. The cache inside `loadFallthroughIcons` makes repeat mounts a no-op.
 */
export function useFallthroughIcons(model: FileTree): void {
	useEffect(() => {
		let cancelled = false;
		loadFallthroughIcons()
			.then((config) => {
				if (cancelled) return;
				model.setIcons({ set: "complete", colored: true, ...config });
			})
			// Without the sprite the tree keeps Pierre's icons; the next mount retries.
			.catch(() => {});
		return () => {
			cancelled = true;
		};
	}, [model]);
}
