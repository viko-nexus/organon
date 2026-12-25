import type { ReactNode } from "react";
import { parseGithubWorkItemUrl } from "../../utils/githubWorkItem";
import { parseOrganonAppLink } from "../../utils/organonAppLink";
import { useChatHost } from "../ChatHost";
import { ChatPreviewHoverCard } from "../ChatPreviewHoverCard";
import { GithubWorkItemHoverCard } from "../GithubWorkItemHoverCard";
import { WebsiteHoverCard } from "../WebsiteHoverCard";

export function LinkHoverCard({
	link,
	children,
}: {
	link: string;
	children: ReactNode;
}) {
	const { webUrl } = useChatHost();
	const workItem = parseGithubWorkItemUrl(link);
	if (workItem) {
		return (
			<GithubWorkItemHoverCard link={workItem} url={link}>
				{children}
			</GithubWorkItemHoverCard>
		);
	}
	const app = parseOrganonAppLink(link, webUrl);
	if (app?.kind === "chat") {
		return (
			<ChatPreviewHoverCard
				sessionId={app.sessionId}
				workspaceId={app.workspaceId}
			>
				{children}
			</ChatPreviewHoverCard>
		);
	}
	if (app) return children;
	return <WebsiteHoverCard url={link}>{children}</WebsiteHoverCard>;
}
