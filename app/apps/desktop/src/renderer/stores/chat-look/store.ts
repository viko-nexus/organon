import { create } from "zustand";
import { devtools, persist } from "zustand/middleware";

export const CHAT_LOOK_PARTS = [
	"header",
	"messages",
	"tools",
	"composer",
] as const;
export type ChatLookPart = (typeof CHAT_LOOK_PARTS)[number];

interface ChatLookState {
	/**
	 * Each part of the chat takes the VS Code look on its own (phase 23 step 4).
	 * All on since the switch step 4e (D-122); a part saved off stays off.
	 */
	parts: Record<ChatLookPart, boolean>;
	setPart: (part: ChatLookPart, on: boolean) => void;
}

export const useChatLookStore = create<ChatLookState>()(
	devtools(
		persist(
			(set) => ({
				parts: {
					header: true,
					messages: true,
					tools: true,
					composer: true,
				},
				setPart: (part, on) =>
					set((state) => ({ parts: { ...state.parts, [part]: on } })),
			}),
			{
				name: "chat-look",
				partialize: (state) => ({ parts: state.parts }),
				merge: (persisted, current) => ({
					...current,
					parts: {
						...current.parts,
						...(persisted as Partial<ChatLookState> | undefined)?.parts,
					},
				}),
			},
		),
		{ name: "ChatLookStore" },
	),
);

export const useChatLook = (part: ChatLookPart) =>
	useChatLookStore((state) => state.parts[part] === true);
