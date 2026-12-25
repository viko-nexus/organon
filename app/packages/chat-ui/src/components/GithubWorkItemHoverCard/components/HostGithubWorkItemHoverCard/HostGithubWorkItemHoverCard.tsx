import {
	HoverCard,
	HoverCardContent,
	HoverCardTrigger,
} from "@organon/ui/hover-card";
import { type ReactNode, useState } from "react";
import type { GithubWorkItemLink } from "../../../../utils/githubWorkItem";
import { useChatHost } from "../../../ChatHost";
import { GithubWorkItemCard } from "../GithubWorkItemCard";

const OPEN_DELAY_MS = 220;
const CLOSE_DELAY_MS = 100;

/**
 * A card on hover or focus of a pull request or issue link. The host asks
 * GitHub when the pointer arrives, so the card usually opens already filled.
 */
export function HostGithubWorkItemHoverCard({
	children,
	link,
	url,
}: {
	children: ReactNode;
	link: GithubWorkItemLink;
	url: string;
}) {
	const [open, setOpen] = useState(false);
	const [wanted, setWanted] = useState(false);
	const load = useChatHost().previews.useGithubWorkItem(link, {
		enabled: wanted || open,
	});
	return (
		<HoverCard
			closeDelay={CLOSE_DELAY_MS}
			onOpenChange={setOpen}
			open={open}
			openDelay={OPEN_DELAY_MS}
		>
			<HoverCardTrigger
				asChild
				onClick={() => setOpen(false)}
				onContextMenu={() => setOpen(false)}
				onFocus={() => setWanted(true)}
				onPointerEnter={(event) => {
					if (event.pointerType !== "touch") setWanted(true);
				}}
			>
				{children}
			</HoverCardTrigger>
			<HoverCardContent
				align="start"
				className="w-[360px] max-w-[calc(100vw-2rem)] rounded-xl border-foreground/[0.08] p-0 shadow-xl"
				side="top"
				sideOffset={6}
			>
				<GithubWorkItemCard
					link={link}
					load={load}
					onOpen={() => setOpen(false)}
					url={url}
				/>
			</HoverCardContent>
		</HoverCard>
	);
}
