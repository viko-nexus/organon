import fs from "node:fs";
import path from "node:path";
import {
	MARKETPLACE_FILE,
	type Marketplace,
	type MarketplaceEntry,
} from "@organon/agent-setup";
import { CLIError } from "@organon/cli-framework";

export {
	assertSafeSegment,
	MARKETPLACE_FILE,
	type Marketplace,
	type MarketplaceEntry,
	releaseTag,
} from "@organon/agent-setup";

export const ORGANON_EXTENSION = "organon";

export interface PluginMcp {
	type: "streamable-http";
	url: string;
	headers?: Record<string, string>;
}

export interface PluginBind {
	headers?: Record<string, string>;
	env?: Record<string, string>;
}

export interface PluginConnectorRef {
	slug: string;
}

export interface OrganonExtension {
	interface?: { displayName: string; category?: string; icon?: string };
	connector?: PluginConnectorRef;
	bind?: PluginBind;
	mcp?: PluginMcp;
}

export interface PluginManifest {
	name: string;
	version: string;
	description?: string;
	extensions?: Record<string, OrganonExtension>;
}

export function organonExtension(
	manifest: PluginManifest,
): OrganonExtension | undefined {
	return manifest.extensions?.[ORGANON_EXTENSION];
}

export function pluginConnector(manifest: PluginManifest): string | undefined {
	return organonExtension(manifest)?.connector?.slug;
}

export interface ResolvedPlugin {
	entry: MarketplaceEntry;
	dir: string;
	manifest: PluginManifest;
	hasSkills: boolean;
	hasRemoteServer: boolean;
}

export interface MarketplaceContext {
	root: string;
	file: string;
	marketplace: Marketplace;
}

function readJson<T>(file: string): T {
	try {
		return JSON.parse(fs.readFileSync(file, "utf8")) as T;
	} catch (error) {
		throw new CLIError(
			`Could not parse ${file}: ${error instanceof Error ? error.message : String(error)}`,
		);
	}
}

export function writeJson(file: string, value: unknown): void {
	fs.writeFileSync(file, `${JSON.stringify(value, null, "\t")}\n`);
}

export function findMarketplace(from = process.cwd()): MarketplaceContext {
	let dir = path.resolve(from);
	for (;;) {
		const candidate = path.join(dir, MARKETPLACE_FILE);
		if (fs.existsSync(candidate)) {
			return {
				root: dir,
				file: candidate,
				marketplace: readJson<Marketplace>(candidate),
			};
		}
		const parent = path.dirname(dir);
		if (parent === dir) {
			throw new CLIError(
				`No ${MARKETPLACE_FILE} found in ${from} or any parent directory.`,
			);
		}
		dir = parent;
	}
}

export function resolvePlugin(
	ctx: MarketplaceContext,
	entry: MarketplaceEntry,
): ResolvedPlugin {
	if (typeof entry.source !== "string") {
		throw new CLIError(
			`Plugin "${entry.name}" uses a non-string source; only "./path" sources are supported.`,
		);
	}

	const dir = path.resolve(ctx.root, entry.source);
	const realRoot = fs.existsSync(ctx.root)
		? fs.realpathSync(ctx.root)
		: ctx.root;
	const realDir = fs.existsSync(dir) ? fs.realpathSync(dir) : dir;
	if (
		!dir.startsWith(`${ctx.root}${path.sep}`) ||
		!realDir.startsWith(`${realRoot}${path.sep}`)
	) {
		throw new CLIError(
			`Plugin "${entry.name}" resolves outside the marketplace root.`,
		);
	}

	const manifestPath = path.join(dir, "plugin.json");
	if (!fs.existsSync(manifestPath)) {
		throw new CLIError(`Plugin "${entry.name}" has no plugin.json at ${dir}.`);
	}

	const manifest = readJson<PluginManifest>(manifestPath);
	if (manifest.name !== entry.name) {
		throw new CLIError(
			`Plugin "${entry.name}" declares name "${manifest.name}" in plugin.json; they must match.`,
		);
	}

	return {
		entry,
		dir,
		manifest,
		hasSkills: fs.existsSync(path.join(dir, "skills")),
		hasRemoteServer: Boolean(organonExtension(manifest)?.mcp),
	};
}

export function resolvePlugins(
	ctx: MarketplaceContext,
	names?: string[],
): ResolvedPlugin[] {
	const wanted = names?.length ? new Set(names) : null;
	if (wanted) {
		const known = new Set(ctx.marketplace.plugins.map((p) => p.name));
		for (const name of wanted) {
			if (!known.has(name)) {
				throw new CLIError(
					`Unknown plugin "${name}". Known: ${[...known].sort().join(", ")}`,
				);
			}
		}
	}
	return ctx.marketplace.plugins
		.filter((entry) => !wanted || wanted.has(entry.name))
		.map((entry) => resolvePlugin(ctx, entry));
}

export function compareVersions(a: string, b: string): number {
	const pa = a.split(".").map(Number);
	const pb = b.split(".").map(Number);
	for (let i = 0; i < 3; i++) {
		const diff = (pa[i] ?? 0) - (pb[i] ?? 0);
		if (diff !== 0) return diff;
	}
	return 0;
}

export function bumpVersion(
	version: string,
	level: "major" | "minor" | "patch",
): string {
	const [major = 0, minor = 0, patch = 0] = version.split(".").map(Number);
	if (Number.isNaN(major) || Number.isNaN(minor) || Number.isNaN(patch)) {
		throw new CLIError(`Version "${version}" is not semver.`);
	}
	if (level === "major") return `${major + 1}.0.0`;
	if (level === "minor") return `${major}.${minor + 1}.0`;
	return `${major}.${minor}.${patch + 1}`;
}
