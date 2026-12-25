import { afterEach, beforeEach, expect, mock, test } from "bun:test";
import type { ChatHost } from "@organon/chat-ui/ChatHost";
import { isDropHandled } from "@organon/chat-ui/utils/handledDrops";
import type { AppRouter } from "@organon/host-service";
import { workspaceTrpc } from "@organon/workspace-client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
	act,
	cleanup,
	fireEvent,
	render,
	waitFor,
} from "@testing-library/react";
import type { TRPCLink } from "@trpc/client";
import { observable } from "@trpc/server/observable";
import { useChatModuleStore } from "renderer/stores/chat-module";

const sends: { terminalId: string; text: string; submit: boolean }[] = [];
let failUpload = false;
let heldSend: Promise<void> | undefined;
const uploads: string[][] = [];
mock.module("renderer/hooks/host-service/useSendToTerminalAgent", () => ({
	useSendToTerminalAgent: () => ({
		send: async (input: {
			terminalId: string;
			text: string;
			submit: boolean;
		}) => {
			sends.push(input);
			await heldSend;
		},
	}),
}));
mock.module("renderer/hooks/usePluginMentionOptions", () => ({
	usePluginMentionOptions: () => [],
}));
const PANE =
	"renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry";
mock.module(`${PANE}/hooks/useSendAttachments`, () => ({
	useSendAttachments: () => async (files: File[]) => {
		uploads.push(files.map((file) => file.name));
		if (failUpload) throw new Error("host is away");
		return files.map((file) => `.organon/attachments/${file.name}`);
	},
}));
mock.module(
	`${PANE}/components/TerminalPane/components/TerminalPaneIcon`,
	() => ({
		TerminalPaneIcon: () => null,
	}),
);
const { ChatHostProvider } = await import("@organon/chat-ui/ChatHost");
const { TerminalRichInput } = await import("./TerminalRichInput");

beforeEach(() => {
	sends.length = 0;
	uploads.length = 0;
	failUpload = false;
	heldSend = undefined;
	window.localStorage.clear();
	useChatModuleStore.getState().setPart("terminal", false);
});
afterEach(cleanup);

const host = {
	localFiles: { pathOf: () => undefined, reveal: () => {} },
	usePluginMentionProvider: () => ({
		id: "plugins",
		title: "Plugins",
		source: { kind: "search", search: async () => [] },
	}),
	useDictation: () => undefined,
	useAttachmentPreview: () => ({ onAttachmentClick: () => {}, overlay: null }),
	FileIcon: () => null,
	PluginIcon: () => null,
	fileIconUrl: (name: string) => `icons/${name}`,
} as unknown as ChatHost;
const silent: TRPCLink<AppRouter> = () => () => observable(() => {});
const trpcClient = workspaceTrpc.createClient({ links: [silent] });

function input(terminalId: string, onClose = () => {}) {
	const ui = (id: string) => (
		<workspaceTrpc.Provider client={trpcClient} queryClient={new QueryClient()}>
			<QueryClientProvider client={new QueryClient()}>
				<ChatHostProvider host={host}>
					<TerminalRichInput
						workspaceId="w1"
						terminalId={id}
						terminalInstanceId="i1"
						isOpen
						onClose={onClose}
					/>
				</ChatHostProvider>
			</QueryClientProvider>
		</workspaceTrpc.Provider>
	);
	const view = render(ui(terminalId));
	return { view, switchTo: (id: string) => view.rerender(ui(id)) };
}

type LexicalRoot = HTMLElement & {
	__lexicalEditor: {
		parseEditorState(json: string): unknown;
		setEditorState(state: unknown): void;
	};
};
const lexical = (container: HTMLElement) =>
	container.querySelector("[data-lexical-editor]") as LexicalRoot | null;

async function typeIn(root: LexicalRoot, text: string) {
	const editor = root.__lexicalEditor;
	const textNode = {
		type: "text",
		version: 1,
		text,
		detail: 0,
		format: 0,
		mode: "normal",
		style: "",
	};
	const paragraph = {
		type: "paragraph",
		version: 1,
		direction: null,
		format: "",
		indent: 0,
		textFormat: 0,
		textStyle: "",
		children: [textNode],
	};
	const rootNode = {
		type: "root",
		version: 1,
		direction: null,
		format: "",
		indent: 0,
		children: [paragraph],
	};
	await act(async () => {
		editor.setEditorState(
			editor.parseEditorState(JSON.stringify({ root: rootNode })),
		);
	});
}

async function drop(root: HTMLElement, file: File) {
	const event = new Event("drop", { bubbles: true, cancelable: true });
	Object.defineProperty(event, "dataTransfer", {
		value: { files: [file], types: ["Files"], getData: () => "" },
	});
	await act(async () => {
		root.dispatchEvent(event);
	});
}

test("off: the terminal keeps its own rich input", () => {
	const { view } = input("t1");
	expect(lexical(view.container)).toBeNull();
	expect(view.container.querySelector("[contenteditable]")).toBeTruthy();
});

test("on: Enter sends the sanitized prompt into the terminal and clears the composer", async () => {
	useChatModuleStore.getState().setPart("terminal", true);
	const { view } = input("t1");
	const root = lexical(view.container);
	if (!root) throw new Error("no shared composer");
	expect(view.queryByRole("button", { name: "Dictate" })).toBeNull();
	await typeIn(root, "run\u001b[31m the tests");
	await act(async () => {
		fireEvent.keyDown(root, { key: "Enter", shiftKey: true });
	});
	expect(sends).toEqual([]);
	await act(async () => {
		fireEvent.keyDown(root, { key: "Enter" });
	});
	await waitFor(() => expect(sends).toHaveLength(1));
	expect(sends[0]).toMatchObject({
		terminalId: "t1",
		text: "run the tests",
		submit: true,
	});
	await waitFor(() => expect(root.textContent).toBe(""));
});

test("on: text typed while the send runs is kept", async () => {
	useChatModuleStore.getState().setPart("terminal", true);
	let release = () => {};
	heldSend = new Promise((resolve) => {
		release = resolve;
	});
	const { view } = input("t1");
	const root = lexical(view.container);
	if (!root) throw new Error("no shared composer");
	await typeIn(root, "first");
	await act(async () => {
		fireEvent.keyDown(root, { key: "Enter" });
	});
	await waitFor(() => expect(sends).toHaveLength(1));
	await typeIn(root, "second");
	await act(async () => release());
	expect(root.textContent).toBe("second");
});

test("on: a file is written first and named after the text; a failed upload keeps the draft", async () => {
	useChatModuleStore.getState().setPart("terminal", true);
	const { view } = input("t1");
	const root = lexical(view.container);
	if (!root) throw new Error("no shared composer");
	await typeIn(root, "look");
	await drop(root, new File(["x"], "my shot.png"));
	failUpload = true;
	await act(async () => {
		fireEvent.keyDown(root, { key: "Enter" });
	});
	await waitFor(() => expect(uploads).toHaveLength(1));
	expect(sends).toEqual([]);
	expect(root.textContent).toContain("look");

	failUpload = false;
	await act(async () => {
		fireEvent.keyDown(root, { key: "Enter" });
	});
	await waitFor(() => expect(sends).toHaveLength(1));
	expect(uploads).toEqual([["my shot.png"], ["my shot.png"]]);
	expect(sends[0]?.text).toBe("look '.organon/attachments/my shot.png'");
});

test("on: a dropped file is marked handled, so the terminal pane pastes nothing", async () => {
	useChatModuleStore.getState().setPart("terminal", true);
	const { view } = input("t1");
	const root = lexical(view.container);
	if (!root) throw new Error("no shared composer");
	const handled: boolean[] = [];
	const onDrop = (event: Event) => handled.push(isDropHandled(event));
	document.addEventListener("drop", onDrop);
	try {
		await drop(root, new File(["x"], "a.txt"));
	} finally {
		document.removeEventListener("drop", onDrop);
	}
	expect(handled).toEqual([true]);
});

test("on: the hide hint sits in the footer, not over the text", () => {
	useChatModuleStore.getState().setPart("terminal", true);
	const { view } = input("t1");
	const hint = view.getByText(/to hide$/);
	expect(hint.closest("[data-composer-footer]")).toBeTruthy();
});

test("on: a long paste stays text in the terminal", async () => {
	useChatModuleStore.getState().setPart("terminal", true);
	const { view } = input("t1");
	const root = lexical(view.container);
	if (!root) throw new Error("no shared composer");
	const long = "line\n".repeat(1200);
	const paste = new ClipboardEvent("paste", {
		bubbles: true,
		cancelable: true,
	});
	Object.defineProperty(paste, "clipboardData", {
		value: {
			getData: (type: string) => (type === "text/plain" ? long : ""),
			types: ["text/plain"],
			files: [],
			items: [],
		},
	});
	await waitFor(() => expect(root.contains(document.activeElement)).toBe(true));
	await act(async () => {
		root.dispatchEvent(paste);
	});
	expect(root.textContent).toContain("line");
	await act(async () => {
		fireEvent.keyDown(root, { key: "Enter" });
	});
	await waitFor(() => expect(sends).toHaveLength(1));
	expect(uploads).toEqual([]);
	expect(sends[0]?.text.startsWith("line\nline")).toBe(true);
});

test("on: Esc closes; each terminal keeps its own draft", async () => {
	useChatModuleStore.getState().setPart("terminal", true);
	const onClose = mock(() => {});
	const { view, switchTo } = input("t1", onClose);
	let root = lexical(view.container);
	if (!root) throw new Error("no shared composer");
	await typeIn(root, "draft for one");
	fireEvent.keyDown(root, { key: "Escape" });
	expect(onClose).toHaveBeenCalledTimes(1);

	switchTo("t2");
	root = lexical(view.container);
	expect(root?.textContent).toBe("");
	switchTo("t1");
	root = lexical(view.container);
	await waitFor(() => expect(root?.textContent).toBe("draft for one"));
});
