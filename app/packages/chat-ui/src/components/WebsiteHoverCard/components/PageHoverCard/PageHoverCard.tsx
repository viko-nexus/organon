import { type ReactNode, useState } from "react";
import { useChatHost } from "../../../ChatHost";
import { PreviewHoverCard } from "../PreviewHoverCard";

export function PageHoverCard({
	children,
	url,
	workspaceId,
}: {
	children: ReactNode;
	url: string;
	workspaceId: string;
}) {
	const [open, setOpen] = useState(false);
	const [wanted, setWanted] = useState(false);
	const load = useChatHost().previews.useWebsitePreview(url, {
		active: wanted || open,
		workspaceId,
	});
	return (
		<PreviewHoverCard
			load={load}
			onOpenChange={(next) => {
				setOpen(next);
				if (!next) setWanted(false);
			}}
			onWanted={() => setWanted(true)}
			open={open}
			url={url}
		>
			{children}
		</PreviewHoverCard>
	);
}
