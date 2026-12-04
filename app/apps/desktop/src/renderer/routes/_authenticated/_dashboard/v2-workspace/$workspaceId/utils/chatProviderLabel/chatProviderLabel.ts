type ChatIdentity = {
	providerEntryKey?: string;
	agent?: { id: string; configId?: string };
	chatTitle?: string;
	chatModelId?: string;
};

export function chatProviderLabel(
	chat: ChatIdentity,
	entries: ReadonlyArray<{ key: string; label: string }>,
	configs: ReadonlyArray<{ id: string; presetId: string; label: string }>,
): string | undefined {
	const entry = entries.find(
		(candidate) => candidate.key === chat.providerEntryKey,
	);
	if (entry) return entry.label;
	const config = configs.find(
		(candidate) =>
			candidate.id === chat.agent?.configId &&
			candidate.presetId === chat.agent?.id,
	);
	if (chat.providerEntryKey?.startsWith("9router:"))
		return `${config?.label ?? "9Router"} · ${chat.providerEntryKey.slice("9router:".length)}`;
	if (config) return config.label;
	return (
		configs.find((candidate) => candidate.presetId === chat.agent?.id)?.label ??
		(
			{
				claude: "Claude",
				codex: "Codex",
				agy: "Antigravity",
				opencode: "OpenCode",
				pi: "Pi",
			} as Record<string, string>
		)[chat.agent?.id ?? ""] ??
		chat.agent?.id
	);
}
