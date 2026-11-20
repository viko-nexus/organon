import { delimiter } from "node:path";
import { getBinDir } from "@organon/agent-setup";
import { chatPresetBinaries } from "./acpCatalogue";
import { findOnPath } from "./agentCli";

/**
 * The chat presets whose CLI is installed. Organon's own wrapper in its bin
 * dir does not count: it exists for every agent and only forwards to the CLI.
 */
export function installedChatPresets(
	env: NodeJS.ProcessEnv,
	wrapperDir: string = getBinDir(),
): string[] {
	const pathKey =
		Object.keys(env).find((name) => name.toUpperCase() === "PATH") ?? "PATH";
	const path = (env[pathKey] ?? "")
		.split(delimiter)
		.filter((entry) => entry && entry !== wrapperDir)
		.join(delimiter);
	return chatPresetBinaries()
		.filter(({ binary }) => findOnPath(binary, { PATH: path }) !== null)
		.map(({ presetId }) => presetId);
}
