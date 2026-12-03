/** A picker tab's id: the preset, or the preset and the agent config that has a tab of its own. */
export function agentChoiceKey({
	presetId,
	configId,
}: {
	presetId: string;
	configId?: string;
}): string {
	return configId ? `${presetId}:${configId}` : presetId;
}
