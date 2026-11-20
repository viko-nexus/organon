/**
 * The agents a chat can switch to: those whose CLI the host found, plus the
 * chat's own. Before the host answers (or on a host too old to say), all.
 */
export function switchableChatPresets(
	presetIds: readonly string[],
	installed: readonly string[] | undefined,
	currentPresetId: string,
): string[] {
	if (!installed) return [...presetIds];
	return presetIds.filter(
		(presetId) => presetId === currentPresetId || installed.includes(presetId),
	);
}
