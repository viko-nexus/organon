import type { ReactNode } from "react";
import type { GithubWorkItemLink } from "../../utils/githubWorkItem";
import { useChatPaneActions } from "../ChatPaneActionsProvider";
import { HostGithubWorkItemHoverCard } from "./components/HostGithubWorkItemHoverCard";

export function GithubWorkItemHoverCard({
	children,
	link,
	url,
}: {
	children: ReactNode;
	link: GithubWorkItemLink;
	url: string;
}) {
	const { workspaceId } = useChatPaneActions();
	if (!workspaceId) return children;
	return (
		<HostGithubWorkItemHoverCard link={link} url={url}>
			{children}
		</HostGithubWorkItemHoverCard>
	);
}
