import type { HostAttachmentRead } from "@organon/chat-ui/Transcript/hooks/useAttachmentSource";
import { workspaceTrpc } from "@organon/workspace-client";
import { useCallback } from "react";

/** Reads a host attachment through the workspace's host client. */
export function useAttachmentRead(): HostAttachmentRead {
	const host = workspaceTrpc.useUtils().client;
	return useCallback<HostAttachmentRead>(
		(attachmentId) => host.attachments.read.query({ attachmentId }),
		[host],
	);
}
