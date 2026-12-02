import { FEATURE_FLAGS } from "@organon/shared/constants";
import { useFeatureFlagEnabled } from "renderer/lib/feature-flags";

/** Whether this launch runs the redesigned shell. Every flag is off in Organon. */
export function useOrganonShell(): boolean {
	return useFeatureFlagEnabled(FEATURE_FLAGS.ORGANON_SHELL);
}
