import rawManifest from "resources/public/file-icons/manifest.json";

/**
 * Shape of `resources/public/file-icons/manifest.json` — the vscode-icons
 * mapping we ship alongside the renderer (D-72). `defaultIcon` / `defaultFolder*` are
 * the catch-all icons used whenever a file/folder name or extension isn't
 * recognized, so every entity gets *some* icon.
 */
interface FileIconManifest {
	fileNames: Record<string, string>;
	/** Substring of a file name, checked after exact names, before extensions. */
	fileNameContains: Record<string, string>;
	fileExtensions: Record<string, string>;
	folderNames: Record<string, string>;
	folderNamesExpanded: Record<string, string>;
	defaultIcon: string;
	defaultFolderIcon: string;
	defaultFolderOpenIcon: string;
	/** A project's own folder, as VS Code draws a workspace root. */
	defaultRootFolderIcon: string;
	defaultRootFolderOpenIcon: string;
}

export const fileIconManifest = rawManifest as FileIconManifest;
