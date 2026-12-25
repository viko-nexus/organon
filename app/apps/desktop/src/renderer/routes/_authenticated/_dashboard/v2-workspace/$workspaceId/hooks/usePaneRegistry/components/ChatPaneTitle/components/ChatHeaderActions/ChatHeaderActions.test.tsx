import { afterEach, expect, mock, test } from "bun:test";
import { act, cleanup, fireEvent, render } from "@testing-library/react";
import { useChatLookStore } from "renderer/stores/chat-look";
import { ChatHeaderActions } from "./ChatHeaderActions";

afterEach(() => {
	cleanup();
	act(() => useChatLookStore.getState().setPart("header", false));
});

test("shows nothing while the header look is off", () => {
	act(() => useChatLookStore.getState().setPart("header", false));
	const view = render(
		<ChatHeaderActions onNewChat={() => {}} onOpenHistory={() => {}} />,
	);
	expect(view.container.innerHTML).toBe("");
});

test("with the look on, its buttons act without reaching the pane header", () => {
	act(() => useChatLookStore.getState().setPart("header", true));
	const onNewChat = mock(() => {});
	const onOpenHistory = mock(() => {});
	const onHeaderClick = mock(() => {});
	const view = render(
		// biome-ignore lint/a11y/useKeyWithClickEvents: stands in for the pane header
		// biome-ignore lint/a11y/noStaticElementInteractions: stands in for the pane header
		<div onClick={onHeaderClick}>
			<ChatHeaderActions onNewChat={onNewChat} onOpenHistory={onOpenHistory} />
		</div>,
	);

	fireEvent.click(view.getByLabelText("New chat"));
	fireEvent.click(view.getByLabelText("Search all chats…"));
	expect(onNewChat).toHaveBeenCalledTimes(1);
	expect(onOpenHistory).toHaveBeenCalledTimes(1);
	expect(onHeaderClick).not.toHaveBeenCalled();
});

test("a middle-click on its buttons does not reach the pane header", () => {
	act(() => useChatLookStore.getState().setPart("header", true));
	const onHeaderAuxClick = mock(() => {});
	const view = render(
		<div onAuxClick={onHeaderAuxClick}>
			<ChatHeaderActions onNewChat={() => {}} onOpenHistory={() => {}} />
		</div>,
	);

	fireEvent(
		view.getByLabelText("New chat"),
		new MouseEvent("auxclick", { bubbles: true, button: 1 }),
	);
	fireEvent(
		view.getByLabelText("Search all chats…"),
		new MouseEvent("auxclick", { bubbles: true, button: 1 }),
	);
	expect(onHeaderAuxClick).not.toHaveBeenCalled();
});

test("without a new-chat action, only the history button shows", () => {
	act(() => useChatLookStore.getState().setPart("header", true));
	const view = render(<ChatHeaderActions onOpenHistory={() => {}} />);
	expect(view.queryByLabelText("New chat")).toBeNull();
	expect(view.getByLabelText("Search all chats…")).toBeTruthy();
});
