import { FEATURE_FLAGS } from "@organon/shared/constants";
import { isAgentPresetEnabled } from "@organon/shared/host-agent-presets";
import { useCallback } from "react";
import { useFeatureFlagEnabled } from "renderer/lib/feature-flags";

export function useIsAgentPresetEnabled(): (presetId: string) => boolean {
	const pdevAgent = useFeatureFlagEnabled(FEATURE_FLAGS.PDEV_AGENT) === true;
	return useCallback(
		(presetId: string) =>
			isAgentPresetEnabled(
				presetId,
				pdevAgent ? [FEATURE_FLAGS.PDEV_AGENT] : [],
			),
		[pdevAgent],
	);
}
