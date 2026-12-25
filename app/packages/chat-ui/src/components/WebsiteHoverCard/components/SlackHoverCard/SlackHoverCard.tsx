import { type ReactNode, useState } from "react";
import { useChatHost } from "../../../ChatHost";
import { PreviewHoverCard } from "../PreviewHoverCard";

/** A Slack message or profile, read with the viewer's own Slack connection. */
export function SlackHoverCard({
	children,
	url,
}: {
	children: ReactNode;
	url: string;
}) {
	const [open, setOpen] = useState(false);
	// Only an opened card asks: these calls share the Slack rate limit with the
	// agents' Slack tools, and a pointer crossing a link is not worth one.
	const load = useChatHost().previews.useSlackLinkPreview(url, {
		enabled: open,
	});
	return (
		<PreviewHoverCard load={load} onOpenChange={setOpen} open={open} url={url}>
			{children}
		</PreviewHoverCard>
	);
}
