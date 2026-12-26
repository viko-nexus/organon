import { expect, test } from "bun:test";
import { CHAT_MODULE_PARTS, useChatModuleStore } from "./store";

const merge = (persisted: unknown) =>
	useChatModuleStore.persist
		.getOptions()
		.merge?.(persisted, useChatModuleStore.getInitialState()) as ReturnType<
		typeof useChatModuleStore.getState
	>;

test("every part of the chat module is on by default", () => {
	const { parts } = useChatModuleStore.getInitialState();
	for (const part of CHAT_MODULE_PARTS) expect(parts[part]).toBe(true);
});

test("a part saved off stays off", () => {
	expect(merge({ parts: { comments: false } }).parts).toEqual({
		pickers: true,
		comments: false,
		transcripts: true,
	});
});

test("a saved part that no longer exists is dropped", () => {
	expect(merge({ parts: { terminal: false, pickers: false } }).parts).toEqual({
		pickers: false,
		comments: true,
		transcripts: true,
	});
});
