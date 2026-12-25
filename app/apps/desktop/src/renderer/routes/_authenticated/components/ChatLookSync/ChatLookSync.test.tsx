import { afterEach, expect, test } from "bun:test";
import { act, cleanup, render } from "@testing-library/react";
import { useChatLookStore } from "renderer/stores/chat-look";
import { ChatLookSync } from "./ChatLookSync";

afterEach(() => {
	cleanup();
	act(() => useChatLookStore.getState().setPart("header", false));
});

test("marks <html> only for the parts that are on", () => {
	render(<ChatLookSync />);
	const root = document.documentElement;
	expect(root.dataset.chatLookHeader).toBeUndefined();

	act(() => useChatLookStore.getState().setPart("header", true));
	expect(root.dataset.chatLookHeader).toBe("on");
	expect(root.dataset.chatLookMessages).toBeUndefined();

	act(() => useChatLookStore.getState().setPart("header", false));
	expect(root.dataset.chatLookHeader).toBeUndefined();
});
