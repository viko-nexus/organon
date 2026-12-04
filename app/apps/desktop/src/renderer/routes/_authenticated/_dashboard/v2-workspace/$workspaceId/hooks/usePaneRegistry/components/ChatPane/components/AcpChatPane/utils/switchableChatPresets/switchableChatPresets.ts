/**
 * The agents a chat can switch to: those whose CLI the host found, plus the
 * chat's own. Unknown availability never advertises a new destination.
 */
export function switchableChatPresets(
	presetIds: readonly string[],
	installed: readonly string[] | undefined,
	currentPresetId: string,
): string[] {
	if (!installed)
		return presetIds.filter((presetId) => presetId === currentPresetId);
	return presetIds.filter(
		(presetId) => presetId === currentPresetId || installed.includes(presetId),
	);
}
