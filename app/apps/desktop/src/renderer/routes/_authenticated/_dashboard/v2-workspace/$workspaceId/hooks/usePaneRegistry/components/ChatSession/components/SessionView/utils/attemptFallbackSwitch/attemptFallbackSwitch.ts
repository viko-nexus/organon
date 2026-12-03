export async function attemptFallbackSwitch(
	moved: { current: string | null },
	limitKey: string,
	switchProvider: () => Promise<boolean | void> | boolean | void,
): Promise<boolean> {
	try {
		if ((await switchProvider()) === false) return false;
		moved.current = limitKey;
		return true;
	} catch {
		return false;
	}
}
