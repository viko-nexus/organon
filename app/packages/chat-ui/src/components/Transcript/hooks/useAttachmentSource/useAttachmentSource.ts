import { useQuery } from "@tanstack/react-query";
import {
	type AttachmentPart,
	attachmentSourceKey,
	isThumbnailable,
	readAttachmentSource,
} from "../../../../utils/attachmentSource";
import { useChatHost } from "../../../ChatHost";

const HOUR_MS = 60 * 60 * 1000;

export type HostAttachmentRead = (
	attachmentId: string,
) => Promise<{ mediaType: string; data: string }>;

/**
 * A data URL for an attachment part's thumbnail, or null for a name badge.
 * Without `hostRead`, only parts stored in the cloud can show.
 */
export function useAttachmentSource(
	part: AttachmentPart,
	hostRead: HostAttachmentRead | null,
): {
	src: string | null;
	isLoading: boolean;
} {
	const { resolveCloudUrl } = useChatHost().images;
	const showable =
		isThumbnailable(part) &&
		Boolean(part.fileId || (hostRead && part.attachmentId));
	const query = useQuery({
		queryKey: attachmentSourceKey(part),
		enabled: showable,
		staleTime: Number.POSITIVE_INFINITY,
		gcTime: HOUR_MS,
		retry: 1,
		queryFn: () =>
			readAttachmentSource(part, {
				cloudUrl: resolveCloudUrl,
				fetchBlob: async (url) => {
					const response = await fetch(url);
					return response.ok ? response.blob() : null;
				},
				hostRead: (attachmentId) => {
					if (!hostRead) throw new Error("No workspace host to read from");
					return hostRead(attachmentId);
				},
			}),
	});
	return {
		src: showable ? (query.data ?? null) : null,
		isLoading: showable && query.isPending,
	};
}
