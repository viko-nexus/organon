import { expect, test } from "bun:test";
import { CHAT_MODULE_PARTS, useChatModuleStore } from "./store";

test("every part of the chat module is on by default", () => {
	const { parts } = useChatModuleStore.getInitialState();
	for (const part of CHAT_MODULE_PARTS) expect(parts[part]).toBe(true);
});

test("a part saved off stays off", () => {
	const merge = useChatModuleStore.persist.getOptions().merge;
	const merged = merge?.(
		{ parts: { terminal: false } },
		useChatModuleStore.getInitialState(),
	) as ReturnType<typeof useChatModuleStore.getState>;
	expect(merged.parts).toEqual({
		pickers: true,
		comments: true,
		transcripts: true,
		terminal: false,
	});
});
