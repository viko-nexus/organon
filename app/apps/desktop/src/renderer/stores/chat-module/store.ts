import { create } from "zustand";
import { devtools, persist } from "zustand/middleware";

export const CHAT_MODULE_PARTS = [
	"pickers",
	"comments",
	"transcripts",
	"terminal",
] as const;
export type ChatModulePart = (typeof CHAT_MODULE_PARTS)[number];

interface ChatModuleState {
	/**
	 * Each screen moves onto the shared chat module on its own (phase 23 steps 5 to 8): `pickers`
	 * the Brain picker, `comments` the comment boxes, `transcripts` the mini transcripts,
	 * `terminal` the terminal's rich input. All on since switch A; a part saved off stays off.
	 */
	parts: Record<ChatModulePart, boolean>;
	setPart: (part: ChatModulePart, on: boolean) => void;
}

export const useChatModuleStore = create<ChatModuleState>()(
	devtools(
		persist(
			(set) => ({
				parts: {
					pickers: true,
					comments: true,
					transcripts: true,
					terminal: true,
				},
				setPart: (part, on) =>
					set((state) => ({ parts: { ...state.parts, [part]: on } })),
			}),
			{
				name: "chat-module",
				partialize: (state) => ({ parts: state.parts }),
				merge: (persisted, current) => ({
					...current,
					parts: {
						...current.parts,
						...(persisted as Partial<ChatModuleState> | undefined)?.parts,
					},
				}),
			},
		),
		{ name: "ChatModuleStore" },
	),
);

export const useChatModule = (part: ChatModulePart) =>
	useChatModuleStore((state) => state.parts[part] === true);
