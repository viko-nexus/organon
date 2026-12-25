import { useLayoutEffect } from "react";
import { CHAT_LOOK_PARTS, useChatLookStore } from "renderer/stores/chat-look";

/** Puts `data-chat-look-<part>` on <html>, which the `chat-<part>:` Tailwind variants key on. */
export function ChatLookSync() {
	const parts = useChatLookStore((state) => state.parts);

	useLayoutEffect(() => {
		const root = document.documentElement;
		for (const part of CHAT_LOOK_PARTS) {
			const name = `chatLook${part[0].toUpperCase()}${part.slice(1)}`;
			if (parts[part]) root.dataset[name] = "on";
			else delete root.dataset[name];
		}
	}, [parts]);

	return null;
}
