import path from "node:path";
import { getHooksDir } from "./paths";

/**
 * The artifact guard hook steered Claude from artifacts to Organon Pages,
 * which were removed on 2026-12-24. Setup still recognizes its old entries
 * and script, so they are cleaned up instead of left pointing at nothing.
 */
export const LEGACY_ARTIFACT_GUARD_SCRIPT_NAME = "artifact-guard.sh";
export const LEGACY_ARTIFACT_GUARD_SCRIPT_MARKER =
	"# Organon artifact guard hook v1";

export function getLegacyArtifactGuardScriptPath(): string {
	return path.join(getHooksDir(), LEGACY_ARTIFACT_GUARD_SCRIPT_NAME);
}
