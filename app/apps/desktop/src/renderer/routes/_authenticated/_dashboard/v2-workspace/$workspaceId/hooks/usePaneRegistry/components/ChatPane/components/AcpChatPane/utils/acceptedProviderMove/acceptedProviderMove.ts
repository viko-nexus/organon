export function acceptedProviderMove(
	accepted: boolean,
	commit: () => void,
): boolean {
	if (accepted) commit();
	return accepted;
}
