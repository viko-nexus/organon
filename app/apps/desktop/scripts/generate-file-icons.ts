import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import icons from "@iconify-json/vscode-icons/icons.json" with { type: "json" };
import { FileExtensions1ToIcon } from "vscode-icons-js/dist/generated/FileExtensions1ToIcon";
import { FileExtensions2ToIcon } from "vscode-icons-js/dist/generated/FileExtensions2ToIcon";
import { FileNamesToIcon } from "vscode-icons-js/dist/generated/FileNamesToIcon";
import { FolderNamesToIcon } from "vscode-icons-js/dist/generated/FolderNamesToIcon";
import { LanguagesToIcon } from "vscode-icons-js/dist/generated/LanguagesToIcon";

/**
 * File and folder icons in the style of VS Code's vscode-icons extension
 * (decision D-72). Mappings come from vscode-icons-js (MIT), the artwork from
 * Iconify's vscode-icons set (vscode-icons by Roberto Huertas). Writes, under
 * src/resources/public/file-icons:
 * - one SVG per icon, for the <img> surfaces (tabs, search, the sidebar);
 * - sprite.svg with every icon as a <symbol>, for the file tree;
 * - manifest.json, the lookup tables.
 */

const ROOT = resolve(import.meta.dirname, "..");
const OUT_DIR = resolve(ROOT, "src/resources/public/file-icons");

interface IconifyIcon {
	body: string;
	width?: number;
	height?: number;
}

interface IconifySet {
	icons: Record<string, IconifyIcon>;
	aliases?: Record<string, { parent: string; width?: number; height?: number }>;
	width?: number;
	height?: number;
}

interface CondensedManifest {
	fileNames: Record<string, string>;
	/** Substring of a file name, checked after exact names, before extensions. */
	fileNameContains: Record<string, string>;
	fileExtensions: Record<string, string>;
	folderNames: Record<string, string>;
	folderNamesExpanded: Record<string, string>;
	defaultIcon: string;
	defaultFolderIcon: string;
	defaultFolderOpenIcon: string;
	defaultRootFolderIcon: string;
	defaultRootFolderOpenIcon: string;
}

const set = icons as unknown as IconifySet;

/** "file_type_js.svg" → "file-type-js", Iconify's name for the same icon. */
const toIconName = (file: string) =>
	file.replace(/\.svg$/, "").replaceAll("_", "-");

function resolveIcon(name: string): IconifyIcon | null {
	const icon = set.icons[name];
	if (icon) return icon;
	const alias = set.aliases?.[name];
	if (!alias) return null;
	const parent = resolveIcon(alias.parent);
	return parent ? { ...parent, ...pick(alias) } : null;
}

const pick = (value: { width?: number; height?: number }) => ({
	...(value.width ? { width: value.width } : {}),
	...(value.height ? { height: value.height } : {}),
});

function viewBoxOf(icon: IconifyIcon): string {
	return `0 0 ${icon.width ?? set.width ?? 32} ${icon.height ?? set.height ?? 32}`;
}

/**
 * The dark-theme icon: vscode-icons swaps in a `-light-` variant only on a
 * light theme, and some of its tables name the light one.
 */
function darkVariant(name: string): string {
	const dark = name.replace(/^(file|folder)-type-light-/, "$1-type-");
	return dark !== name && resolveIcon(dark) ? dark : name;
}

/** Keeps only the entries whose icon exists in the artwork set. */
function mapTable(table: Record<string, string>, lower: boolean) {
	const out: Record<string, string> = {};
	for (const [key, file] of Object.entries(table)) {
		const name = darkVariant(toIconName(file));
		if (!resolveIcon(name)) continue;
		out[lower ? key.toLowerCase() : key] = name;
	}
	return out;
}

/**
 * vscode-icons draws VS Code's `dotenv` language with its dotenv icon, but the
 * vscode-icons-js tables predate it and map `env` to the config icon. The
 * language covers `.env`, `.flaskenv`, `user-dirs.dirs`, `*.env` and `.env.*`
 * (microsoft/vscode extensions/dotenv/package.json); a substring rule is the
 * closest Pierre's trees can express for `.env.*`.
 */
const DOTENV = "file-type-dotenv";
const DOTENV_FILE_NAMES = [".env", ".flaskenv", "user-dirs.dirs"];

function run() {
	// vscode-icons-js falls back from an extension to its language table, which
	// is keyed by extension too; an explicit extension entry wins.
	const fileExtensions = {
		...mapTable(LanguagesToIcon, true),
		...mapTable(FileExtensions1ToIcon, true),
		...mapTable(FileExtensions2ToIcon, true),
		env: DOTENV,
	};
	const fileNames = mapTable(FileNamesToIcon, false);
	for (const name of DOTENV_FILE_NAMES) fileNames[name] = DOTENV;
	const folderNames = mapTable(FolderNamesToIcon, true);
	const folderNamesExpanded: Record<string, string> = {};
	for (const [folder, name] of Object.entries(folderNames)) {
		const opened = `${name}-opened`;
		if (resolveIcon(opened)) folderNamesExpanded[folder] = opened;
	}

	const manifest: CondensedManifest = {
		fileNames,
		fileNameContains: { ".env.": DOTENV },
		fileExtensions,
		folderNames,
		folderNamesExpanded,
		defaultIcon: "default-file",
		defaultFolderIcon: "default-folder",
		defaultFolderOpenIcon: "default-folder-opened",
		defaultRootFolderIcon: "default-root-folder",
		defaultRootFolderOpenIcon: "default-root-folder-opened",
	};

	const referenced = new Set<string>([
		manifest.defaultIcon,
		manifest.defaultFolderIcon,
		manifest.defaultFolderOpenIcon,
		manifest.defaultRootFolderIcon,
		manifest.defaultRootFolderOpenIcon,
		...Object.values(manifest.fileNames),
		...Object.values(manifest.fileNameContains),
		...Object.values(manifest.fileExtensions),
		...Object.values(manifest.folderNames),
		...Object.values(manifest.folderNamesExpanded),
	]);

	if (existsSync(OUT_DIR)) rmSync(OUT_DIR, { recursive: true });
	mkdirSync(OUT_DIR, { recursive: true });

	const symbols: string[] = [];
	let written = 0;
	for (const name of [...referenced].sort()) {
		const icon = resolveIcon(name);
		if (!icon) continue;
		const viewBox = viewBoxOf(icon);
		writeFileSync(
			resolve(OUT_DIR, `${name}.svg`),
			`<svg xmlns="http://www.w3.org/2000/svg" viewBox="${viewBox}" width="16" height="16">${icon.body}</svg>`,
		);
		symbols.push(
			`<symbol id="vsi-${name}" viewBox="${viewBox}">${icon.body}</symbol>`,
		);
		written++;
	}

	writeFileSync(
		resolve(OUT_DIR, "sprite.svg"),
		`<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0" aria-hidden="true">${symbols.join("")}</svg>`,
	);
	writeFileSync(
		resolve(OUT_DIR, "manifest.json"),
		JSON.stringify(manifest, null, 2),
	);

	console.log(
		`Generated vscode-icons: ${written} SVGs, ${Object.keys(manifest.fileNames).length} file names, ${Object.keys(manifest.fileExtensions).length} extensions, ${Object.keys(manifest.folderNames).length} folder names`,
	);
}

run();
