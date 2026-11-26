import type { FileTreeIconConfig } from "@pierre/trees";
import { fileIconManifest as manifest } from "./manifest";
import { resolveFileIconAssetUrl } from "./resolveFileIconAssetUrl";

/** Symbol ids in sprite.svg, which scripts/generate-file-icons.ts writes. */
const SYMBOL_PREFIX = "vsi-";
const SPRITE = "sprite";

interface TreeIconRules {
	byFileName: NonNullable<FileTreeIconConfig["byFileName"]>;
	byFileNameContains: NonNullable<FileTreeIconConfig["byFileNameContains"]>;
	byFileExtension: NonNullable<FileTreeIconConfig["byFileExtension"]>;
	/** The generic file slot, for a file type no table names. */
	remap: NonNullable<FileTreeIconConfig["remap"]>;
}

interface FallthroughIconConfig extends TreeIconRules {
	spriteSheet: string;
}

let cached: Promise<FallthroughIconConfig> | null = null;

/**
 * The file trees' icons in the style of VS Code's vscode-icons (D-72): every
 * file name and extension the manifest knows, over Pierre's own set, from one
 * sprite fetched on the first tree mount. Folder icons come from CSS
 * (`FOLDER_ICON_TREE_CSS`), since Pierre draws only a chevron for a folder.
 *
 * Apply the result via `model.setIcons({ set, colored, ...result })`.
 */
export function loadFallthroughIcons(): Promise<FallthroughIconConfig> {
	if (cached) return cached;
	cached = doLoad().catch((error) => {
		// Reset on failure so a future tree mount can retry.
		cached = null;
		throw error;
	});
	return cached;
}

async function doLoad(): Promise<FallthroughIconConfig> {
	const response = await fetch(resolveFileIconAssetUrl(SPRITE));
	const spriteSheet = response.ok ? await response.text() : "";
	// A missing asset resolves to the SPA's index.html (HTTP 200); Pierre would
	// parse that HTML into the sprite and drop every symbol after it.
	if (
		!/<svg[\s>]/i.test(spriteSheet) ||
		/<!doctype html|<html[\s>]/i.test(spriteSheet)
	) {
		throw new Error("file icon sprite is not an SVG");
	}
	return { spriteSheet, ...treeIconRules(spriteSheet) };
}

/** The manifest's tables as Pierre rules, for the icons the sprite holds. */
export function treeIconRules(spriteSheet: string): TreeIconRules {
	const available = new Set(
		Array.from(spriteSheet.matchAll(/<symbol id="vsi-([^"]+)"/g), (m) => m[1]),
	);
	const toSymbols = (table: Record<string, string>) => {
		const out: Record<string, string> = {};
		for (const [key, icon] of Object.entries(table)) {
			if (available.has(icon)) out[key] = SYMBOL_PREFIX + icon;
		}
		return out;
	};
	const remap: NonNullable<FileTreeIconConfig["remap"]> = {};
	if (available.has(manifest.defaultIcon)) {
		remap.file = SYMBOL_PREFIX + manifest.defaultIcon;
	}
	return {
		byFileName: toSymbols(manifest.fileNames),
		byFileNameContains: toSymbols(manifest.fileNameContains),
		byFileExtension: toSymbols(manifest.fileExtensions),
		remap,
	};
}
