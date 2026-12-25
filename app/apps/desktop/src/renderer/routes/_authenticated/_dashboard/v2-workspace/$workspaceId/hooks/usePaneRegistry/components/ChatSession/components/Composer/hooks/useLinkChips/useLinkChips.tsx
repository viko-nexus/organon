import { useLingui } from "@lingui/react/macro";
import { useChatHost } from "@organon/chat-ui/ChatHost";
import { LinkHoverCard } from "@organon/chat-ui/LinkHoverCard";
import type { ComposerChip } from "@organon/chat-ui/PromptInput";
import { chipLink, linkChip } from "@organon/chat-ui/utils/linkChip";
import { type ReactNode, useCallback } from "react";

/**
 * Links in the composer: a pasted link becomes a named chip with its app's
 * icon, and gets the same hover card it would have in the transcript.
 */
export function useLinkChips() {
	const { t } = useLingui();
	const host = useChatHost();
	const isDark = host.useIsDarkTheme();
	const chatLabel = t({ message: "Chat" });

	const chipForPaste = useCallback(
		(text: string) =>
			linkChip(text, { webUrl: host.webUrl, isDark, chatLabel }, host),
		[host, isDark, chatLabel],
	);

	const renderChip = useCallback((chip: ComposerChip, rendered: ReactNode) => {
		const link = chipLink(chip);
		if (!link) return null;
		return (
			<LinkHoverCard link={link}>
				<span>{rendered}</span>
			</LinkHoverCard>
		);
	}, []);

	return { chipForPaste, renderChip };
}
