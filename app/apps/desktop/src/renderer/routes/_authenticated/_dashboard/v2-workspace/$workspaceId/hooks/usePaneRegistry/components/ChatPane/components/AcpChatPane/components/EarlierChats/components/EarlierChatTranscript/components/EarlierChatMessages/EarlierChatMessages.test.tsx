import {
	afterAll,
	afterEach,
	beforeAll,
	beforeEach,
	expect,
	test,
} from "bun:test";
import type { SessionClient } from "@organon/chat/client";
import type { DurableEnvelope, DurableEvent } from "@organon/chat/protocol";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, render, waitFor } from "@testing-library/react";
import type { ContextType } from "react";
import { getDispatchChord } from "renderer/hotkeys";
import { DesktopChatHostProvider } from "renderer/routes/_authenticated/providers/DesktopChatHostProvider";
import { HostWorkspacesContext } from "renderer/routes/_authenticated/providers/HostWorkspacesProvider";
import { LocalHostServiceContext } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { useChatModuleStore } from "renderer/stores/chat-module";
import { EarlierChatMessages } from "./EarlierChatMessages";

// File icons resolve against the page URL, and the test DOM starts on about:blank.
const page = (
	window as unknown as { happyDOM: { setURL: (url: string) => void } }
).happyDOM;
beforeAll(() => page.setURL("http://localhost/"));
afterAll(() => page.setURL("about:blank"));
beforeEach(() => {
	window.localStorage.clear();
	useChatModuleStore.getState().setPart("transcripts", false);
});
afterEach(cleanup);

const events: DurableEvent[] = [
	{
		type: "item",
		turnId: "t1",
		item: {
			id: "u1",
			kind: "user_message",
			clientId: "c1",
			startedAtMs: 1,
			content: [{ type: "text", text: "fix the button" }],
		},
	},
	{
		type: "item",
		turnId: "t1",
		item: {
			id: "tool-1",
			kind: "tool_call",
			title: "Edit",
			toolKind: "edit",
			toolName: "Edit",
			status: "completed",
			startedAtMs: 2,
			content: [
				{
					type: "diff",
					path: "/workspace/src/app.ts",
					oldText: "a\n",
					newText: "b\n",
				},
			],
		},
	},
	{
		type: "item",
		turnId: "t1",
		item: {
			id: "a1",
			kind: "agent_message",
			startedAtMs: 3,
			text: "Fixed the button.",
		},
	},
	{
		type: "turn",
		turn: { id: "t1", status: "completed", startedAtMs: 1, completedAtMs: 3 },
	},
];
const envelopes: DurableEnvelope[] = events.map((event, index) => ({
	v: 1,
	sessionId: "old-1",
	ts: index,
	cursor: { epoch: "e1", seq: index + 1 },
	event,
}));

// A stopped chat: read once, never live.
const client = {
	sessionId: "old-1",
	getSession: async () => ({ live: false, session: null, cursor: null }),
	getOutline: async () => {
		throw new Error("use the items page");
	},
	getItems: async () => ({ ok: true, envelopes, nextBefore: null }),
	getItemBodies: async () => ({ ok: true, items: [] }),
	subscribe: (options: { onStatusChange?: (status: string) => void }) => {
		queueMicrotask(() => options.onStatusChange?.("open"));
		return { cursor: () => null, close: () => {} };
	},
	close: () => {},
} as unknown as SessionClient;

function view() {
	return render(
		<QueryClientProvider client={new QueryClient()}>
			<LocalHostServiceContext.Provider
				value={
					{ machineId: "machine-1", activeHostUrl: null } as NonNullable<
						ContextType<typeof LocalHostServiceContext>
					>
				}
			>
				<HostWorkspacesContext.Provider
					value={
						{ workspaces: [], isReady: true } as unknown as NonNullable<
							ContextType<typeof HostWorkspacesContext>
						>
					}
				>
					<DesktopChatHostProvider>
						<EarlierChatMessages
							chat={{ sessionId: "old-1", label: "Claude" }}
							client={client}
						/>
					</DesktopChatHostProvider>
				</HostWorkspacesContext.Provider>
			</LocalHostServiceContext.Provider>
		</QueryClientProvider>,
	);
}

test("off: the earlier chat is plain lines of what was said", async () => {
	const screen = view();
	await waitFor(() =>
		expect(screen.getByText("Fixed the button.")).toBeTruthy(),
	);
	expect(screen.getByText("fix the button")).toBeTruthy();
	expect(screen.getByText("You")).toBeTruthy();
	expect(screen.queryByText("Edited 1 file")).toBeNull();
	expect(
		screen.container.querySelector("[data-earlier-chat-timeline]"),
	).toBeNull();
});

test("on: the earlier chat is the chat's own transcript in a short box", async () => {
	useChatModuleStore.getState().setPart("transcripts", true);
	const screen = view();
	await waitFor(() =>
		expect(screen.getByText("Fixed the button.")).toBeTruthy(),
	);
	expect(screen.getByText("Edited 1 file")).toBeTruthy();
	expect(screen.queryByText("You")).toBeNull();
	const box = screen.container.querySelector("[data-earlier-chat-timeline]");
	expect(box?.className).toContain("max-h-72");
	// Read-only: no composer and no approval buttons.
	expect(screen.container.querySelector("[contenteditable]")).toBeNull();
	expect(screen.queryByRole("button", { name: /Allow|Approve/ })).toBeNull();
});

test("on: ⌘F opens no find bar in the earlier-chat box", async () => {
	useChatModuleStore.getState().setPart("transcripts", true);
	const screen = view();
	await waitFor(() =>
		expect(screen.getByText("Fixed the button.")).toBeTruthy(),
	);
	const parts = (getDispatchChord("FIND_IN_CHAT") ?? "").split("+");
	const letter = parts.at(-1) ?? "";
	const init: KeyboardEventInit = {
		key: letter,
		code: `Key${letter.toUpperCase()}`,
		metaKey: parts.includes("meta"),
		ctrlKey: parts.includes("ctrl"),
		shiftKey: parts.includes("shift"),
		bubbles: true,
		cancelable: true,
	};
	await act(async () => {
		document.dispatchEvent(new KeyboardEvent("keydown", init));
		document.dispatchEvent(new KeyboardEvent("keyup", init));
	});
	expect(screen.queryByLabelText("Find in Chat")).toBeNull();
});
