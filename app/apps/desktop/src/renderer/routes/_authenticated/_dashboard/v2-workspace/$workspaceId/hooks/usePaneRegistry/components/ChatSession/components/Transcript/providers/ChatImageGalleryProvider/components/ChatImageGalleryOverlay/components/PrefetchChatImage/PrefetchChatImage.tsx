import type { GalleryImage } from "@organon/chat-ui/Transcript/utils/galleryImages";
import { useChatImageSource } from "../../../../../../hooks/useChatImageSource";

/** Pulls an image's bytes into the query cache so stepping to it is instant. */
export function PrefetchChatImage({ image }: { image: GalleryImage }) {
	useChatImageSource(image, { full: true });
	return null;
}
