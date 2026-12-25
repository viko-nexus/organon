import { afterEach, expect, test } from "bun:test";
import { act, cleanup, render } from "@testing-library/react";
import { useChatLookStore } from "renderer/stores/chat-look";
import { ChatLookSync } from "./ChatLookSync";

afterEach(() => {
	cleanup();
	act(() => useChatLookStore.getState().setPart("header", false));
});

test("every part is on by default (step 4e)", () => {
	const fresh = useChatLookStore.getInitialState().parts;
	expect(Object.values(fresh).every(Boolean)).toBe(true);
});

test("marks <html> only for the parts that are on", () => {
	act(() => {
		useChatLookStore.getState().setPart("header", false);
		useChatLookStore.getState().setPart("messages", false);
	});
	render(<ChatLookSync />);
	const root = document.documentElement;
	expect(root.dataset.chatLookHeader).toBeUndefined();

	act(() => useChatLookStore.getState().setPart("header", true));
	expect(root.dataset.chatLookHeader).toBe("on");
	expect(root.dataset.chatLookMessages).toBeUndefined();

	act(() => useChatLookStore.getState().setPart("header", false));
	expect(root.dataset.chatLookHeader).toBeUndefined();
});
