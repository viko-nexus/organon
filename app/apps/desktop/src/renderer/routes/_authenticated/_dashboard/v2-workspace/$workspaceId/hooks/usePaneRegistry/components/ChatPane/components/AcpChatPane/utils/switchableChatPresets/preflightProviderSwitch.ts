export async function preflightProviderSwitch(
	targetPresetId: string,
	currentPresetId: string,
	installedAgents: () => Promise<{ presetIds: string[] }>,
): Promise<void> {
	if (targetPresetId === currentPresetId) return;
	const { presetIds } = await installedAgents();
	if (!presetIds.includes(targetPresetId))
		throw new Error(`${targetPresetId} was not found on this host`);
}
