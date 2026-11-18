import { join } from "node:path";
import { PROJECT_CONFIG_DIR } from "./constants";

/**
 * The config folder a checkout uses. Organon reads and writes only its own
 * folder, never another app's (decision D-11).
 */
export function resolveProjectConfigDirName(_root: string): string {
	return PROJECT_CONFIG_DIR;
}

export function resolveProjectConfigDir(root: string): string {
	return join(root, resolveProjectConfigDirName(root));
}
