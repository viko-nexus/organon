import { useChatPaneActions } from "@organon/chat-ui/ChatPaneActionsProvider";
import { Chip } from "@organon/chat-ui/Chip";
import { LinkHoverCard } from "@organon/chat-ui/LinkHoverCard";
import { LinkMenu } from "@organon/chat-ui/LinkMenu";
import type { ComposerChip } from "@organon/chat-ui/PromptInput";
import { chipLink } from "../../../../../../../../utils/linkChip";

export function MessageChip({
	chip,
	link,
}: {
	chip: ComposerChip;
	link?: string | undefined;
}) {
	const { openLink } = useChatPaneActions();
	const href = link ?? chipLink(chip);
	if (!href) return <Chip chip={chip} />;
	return (
		<LinkHoverCard link={href}>
			<LinkMenu href={href}>
				<a
					className="no-underline outline-none focus-visible:ring-2 focus-visible:ring-ring/60"
					href={href}
					onClick={(event) => {
						if (openLink?.(href, event)) event.preventDefault();
					}}
					rel="noreferrer"
					target="_blank"
				>
					<Chip chip={chip} tooltip={false} />
				</a>
			</LinkMenu>
		</LinkHoverCard>
	);
}
