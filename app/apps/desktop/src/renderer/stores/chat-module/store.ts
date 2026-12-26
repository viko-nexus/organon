import { create } from "zustand";
import { devtools, persist } from "zustand/middleware";

export const CHAT_MODULE_PARTS = [
	"pickers",
	"comments",
	"transcripts",
] as const;
export type ChatModulePart = (typeof CHAT_MODULE_PARTS)[number];

interface ChatModuleState {
	/**
	 * Each screen moves onto the shared chat module on its own (phase 23 steps 5 to 8): `pickers`
	 * the Brain picker, `comments` the comment boxes, `transcripts` the mini transcripts. All on
	 * since switch A; a part saved off stays off.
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
				},
				setPart: (part, on) =>
					set((state) => ({ parts: { ...state.parts, [part]: on } })),
			}),
			{
				name: "chat-module",
				partialize: (state) => ({ parts: state.parts }),
				merge: (persisted, current) => {
					const saved = (persisted as Partial<ChatModuleState> | undefined)
						?.parts;
					// A part whose old path was deleted (`terminal`, phase 23 step 5c) may still be saved.
					const parts = { ...current.parts };
					for (const part of CHAT_MODULE_PARTS)
						if (typeof saved?.[part] === "boolean") parts[part] = saved[part];
					return { ...current, parts };
				},
			},
		),
		{ name: "ChatModuleStore" },
	),
);

export const useChatModule = (part: ChatModulePart) =>
	useChatModuleStore((state) => state.parts[part] === true);
