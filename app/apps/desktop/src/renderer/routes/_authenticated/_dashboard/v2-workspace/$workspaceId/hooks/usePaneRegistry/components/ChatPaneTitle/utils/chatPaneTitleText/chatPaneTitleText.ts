/**
 * The pane title names the agent; with the VS Code header look on it names the chat,
 * as the extension's title does, and the agent moves to the tooltip.
 */
export function chatPaneTitleText({
	chatLook,
	chatName,
	fallback,
	providerLabel,
}: {
	chatLook: boolean;
	chatName?: string;
	fallback: string;
	providerLabel?: string;
}): { text: string; tooltip: string } {
	if (!chatLook) {
		const text = providerLabel ?? chatName ?? fallback;
		return { text, tooltip: text };
	}
	const text = chatName ?? providerLabel ?? fallback;
	const tooltip =
		chatName && providerLabel ? `${providerLabel} · ${chatName}` : text;
	return { text, tooltip };
}
