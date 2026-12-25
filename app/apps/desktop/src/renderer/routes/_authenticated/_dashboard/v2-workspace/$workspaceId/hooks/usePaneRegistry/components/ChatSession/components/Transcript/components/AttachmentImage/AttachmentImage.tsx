import { AttachmentFileCard } from "@organon/chat-ui/AttachmentFileCard";
import { useChatPaneActions } from "@organon/chat-ui/ChatPaneActionsProvider";
import type { ComponentProps } from "react";
import { HostAttachmentImage } from "./components/HostAttachmentImage";

export function AttachmentImage(
	props: ComponentProps<typeof HostAttachmentImage>,
) {
	const { workspaceId } = useChatPaneActions();
	if (!workspaceId)
		return (
			<AttachmentFileCard
				name={props.name || (props.path.split("/").pop() ?? props.path)}
				mediaType={props.type}
			/>
		);
	return <HostAttachmentImage {...props} />;
}
