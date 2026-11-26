import { fileIconManifest as manifest } from "./manifest";

const GAP = "4px";

const cssString = (value: string) => `"${value.replaceAll('"', '\\"')}"`;

// Relative, like resolveFileIconAssetUrl: CSS resolves it against the page,
// so the module needs no `location` when it loads.
const iconUrl = (icon: string) => `url(${cssString(`file-icons/${icon}.svg`)})`;

/** A folder row by its name; a flattened chain row ends with " / name". */
const byName = (name: string, state: string) =>
	[
		`[data-item-type="folder"]${state}[aria-label=${cssString(name)} i]`,
		`[data-item-type="folder"]${state}[aria-label$=${cssString(` / ${name}`)} i]`,
	].map((row) => `${row} [data-item-section="icon"]::after`);

/**
 * `unsafeCSS` for the file trees: a folder icon after each folder's chevron,
 * open while expanded, and a file's icon moved one column right so names line
 * up as in VS Code with vscode-icons (D-72). Pierre draws only the chevron.
 */
export function buildFolderIconTreeCss(): string {
	const rules = [
		`[data-item-type="folder"] [data-item-section="icon"] {
			width: auto;
			gap: ${GAP};
		}`,
		`[data-item-type="folder"] [data-item-section="icon"]::after {
			content: "";
			flex: none;
			width: var(--trees-icon-width);
			height: var(--trees-icon-width);
			background: ${iconUrl(manifest.defaultFolderIcon)} center / contain no-repeat;
		}`,
		`[data-item-type="folder"][aria-expanded="true"] [data-item-section="icon"]::after {
			background-image: ${iconUrl(manifest.defaultFolderOpenIcon)};
		}`,
		`[data-item-type="file"] [data-item-section="icon"] {
			margin-inline-start: calc(var(--trees-icon-width) + ${GAP});
		}`,
	];
	for (const [name, icon] of Object.entries(manifest.folderNames)) {
		rules.push(
			`${byName(name, "").join(", ")} { background-image: ${iconUrl(icon)}; }`,
		);
		const open = manifest.folderNamesExpanded[name];
		if (open) {
			rules.push(
				`${byName(name, '[aria-expanded="true"]').join(", ")} { background-image: ${iconUrl(open)}; }`,
			);
		}
	}
	return rules.join("\n");
}

export const FOLDER_ICON_TREE_CSS = buildFolderIconTreeCss();
