import type { AttachmentPart } from "../../../../../../../../utils/attachmentSource";
import { useChatHost } from "../../../../../../../ChatHost";
import { AttachmentThumbnail } from "../AttachmentThumbnail";

export function HostAttachmentPartImage({ part }: { part: AttachmentPart }) {
	const hostRead = useChatHost().images.useAttachmentRead();
	return <AttachmentThumbnail hostRead={hostRead} part={part} />;
}
