import { afterEach, beforeEach, expect, mock, test } from "bun:test";
import type { ChatHost } from "@organon/chat-ui/ChatHost";
import type { AppRouter } from "@organon/host-service";
import { workspaceTrpc } from "@organon/workspace-client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
	act,
	render as baseRender,
	cleanup,
	fireEvent,
	waitFor,
} from "@testing-library/react";
import type { TRPCLink } from "@trpc/client";
import { observable } from "@trpc/server/observable";
import type { ReactNode } from "react";
import { useChatModuleStore } from "renderer/stores/chat-module";

const bindingCalls: unknown[][] = [];
mock.module("renderer/hooks/host-service/useTerminalAgentBindings", () => ({
	useTerminalAgentBindings: (...args: unknown[]) => {
		bindingCalls.push(args);
		return new Map();
	},
}));
mock.module("renderer/hooks/host-service/useWorkspaceHostUrl", () => ({
	useWorkspaceHostUrl: () => "http://host",
}));
mock.module("renderer/hooks/useV2AgentConfigs", () => ({
	useV2AgentConfigs: () => ({
		data: [{ id: "claude-1", presetId: "claude", label: "Claude" }],
	}),
}));
const attached: File[][] = [];
mock.module(
	"renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/hooks/useSendAttachments",
	() => ({
		useSendAttachments: () => async (files: File[]) => {
			attached.push(files);
			return files.map((file) => `.organon/attachments/${file.name}`);
		},
	}),
);
const { ChatHostProvider } = await import("@organon/chat-ui/ChatHost");
// The picker draws the hosts' sessions; the composer only needs its pick.
const target = await import(
	"renderer/routes/_authenticated/_dashboard/components/AgentSessionPicker/hooks/useAgentSessionTarget"
);
mock.module(
	"renderer/routes/_authenticated/_dashboard/components/AgentSessionPicker",
	() => ({ ...target, AgentSessionPicker: () => null }),
);
const { AgentCommentComposer } = await import(
	"renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/AgentCommentComposer"
);
const { PullRequestCommentComposer } = await import(
	"renderer/routes/_authenticated/_dashboard/pull-requests/components/PullRequestCodeTab/components/PullRequestCommentComposer"
);

beforeEach(() => {
	bindingCalls.length = 0;
	attached.length = 0;
	window.localStorage.clear();
	useChatModuleStore.getState().setPart("comments", false);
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
} as unknown as ChatHost;
// No call reaches the host: file search runs only on an `@` query.
const silent: TRPCLink<AppRouter> = () => () => observable(() => {});
const trpcClient = workspaceTrpc.createClient({ links: [silent] });
const render = (ui: ReactNode) =>
	baseRender(
		<workspaceTrpc.Provider client={trpcClient} queryClient={new QueryClient()}>
			<QueryClientProvider client={new QueryClient()}>
				<ChatHostProvider host={host}>{ui}</ChatHostProvider>
			</QueryClientProvider>
		</workspaceTrpc.Provider>,
	);

const callers = [
	{
		name: "the diff pane",
		root: "diff-comment",
		shortcut: true,
		render: (onSubmit: (input: unknown) => void, onCancel: () => void) =>
			render(
				<AgentCommentComposer
					workspaceId="w1"
					contextLabel="Line 3"
					placeholder="Ask the AI about these lines…"
					onCancel={onCancel}
					onSubmit={onSubmit}
				/>,
			),
	},
	{
		name: "the pull request",
		root: "pr-diff-comment",
		shortcut: false,
		render: (onSubmit: (input: unknown) => void, onCancel: () => void) =>
			render(
				<PullRequestCommentComposer
					contextLabel="Line 3"
					hostUrl="http://host"
					linkedWorkspaceId={null}
					onCancel={onCancel}
					onSubmit={onSubmit}
				/>,
			),
	},
];

for (const caller of callers) {
	test(`${caller.name}: ⌘↩ sends the trimmed comment, Enter is a new line, Esc dismisses`, async () => {
		const onSubmit = mock((_input: unknown) => {});
		const onCancel = mock(() => {});
		const view = caller.render(onSubmit, onCancel);
		const form = view.container.querySelector("form");
		expect(form?.classList.contains(caller.root)).toBe(true);
		expect(view.getByText("Line 3")).toBeTruthy();
		const box = view.container.querySelector("textarea") as HTMLTextAreaElement;
		expect(document.activeElement).toBe(box);
		// The shortcut chip next to Comment.
		expect(
			Boolean(view.container.querySelector("button[type=submit] svg")),
		).toBe(caller.shortcut);

		fireEvent.change(box, { target: { value: "  fix it  " } });
		fireEvent.keyDown(box, { key: "Enter" });
		expect(onSubmit).not.toHaveBeenCalled();
		await act(async () => {
			fireEvent.keyDown(box, { key: "Enter", metaKey: true });
		});
		expect(onSubmit).toHaveBeenCalledTimes(1);
		expect(onSubmit.mock.calls[0]?.[0]).toMatchObject({
			comment: "fix it",
			target: { kind: "new", configId: "claude-1" },
		});

		fireEvent.keyDown(box, { key: "Escape" });
		expect(onCancel).toHaveBeenCalledTimes(1);
	});

	test(`${caller.name}: an empty comment does not send`, async () => {
		const onSubmit = mock((_input: unknown) => {});
		const view = caller.render(onSubmit, () => {});
		const box = view.container.querySelector("textarea") as HTMLTextAreaElement;
		fireEvent.change(box, { target: { value: "   " } });
		await act(async () => {
			fireEvent.keyDown(box, { key: "Enter", ctrlKey: true });
		});
		expect(onSubmit).not.toHaveBeenCalled();
		const send = view.container.querySelector(
			"button[type=submit]",
		) as HTMLButtonElement;
		expect(send.disabled).toBe(true);
	});
}

test("the pull request reads no sessions without a linked workspace", () => {
	callers[1]?.render(
		() => {},
		() => {},
	);
	expect(bindingCalls[0]).toEqual(["", { enabled: false }]);
});

type LexicalRoot = HTMLElement & {
	__lexicalEditor: {
		parseEditorState(json: string): unknown;
		setEditorState(state: unknown): void;
	};
};

function editorIn(container: HTMLElement) {
	const root = container.querySelector("[contenteditable]") as LexicalRoot;
	const type = async (text: string) => {
		const editor = root.__lexicalEditor;
		const paragraph = {
			type: "paragraph",
			version: 1,
			direction: null,
			format: "",
			indent: 0,
			textFormat: 0,
			textStyle: "",
			children: [
				{
					type: "text",
					version: 1,
					text,
					detail: 0,
					format: 0,
					mode: "normal",
					style: "",
				},
			],
		};
		await act(async () => {
			editor.setEditorState(
				editor.parseEditorState(
					JSON.stringify({
						root: {
							type: "root",
							version: 1,
							direction: null,
							format: "",
							indent: 0,
							children: [paragraph],
						},
					}),
				),
			);
		});
	};
	const drop = async (file: File) => {
		const event = new Event("drop", { bubbles: true, cancelable: true });
		Object.defineProperty(event, "dataTransfer", {
			value: { files: [file], types: ["Files"], getData: () => "" },
		});
		await act(async () => {
			root.dispatchEvent(event);
		});
	};
	return { root, type, drop };
}

for (const caller of callers) {
	test(`${caller.name}, shared composer: ⌘↩ and Comment send, Enter does not, Esc dismisses`, async () => {
		useChatModuleStore.getState().setPart("comments", true);
		const onSubmit = mock((_input: unknown) => {});
		const onCancel = mock(() => {});
		const view = caller.render(onSubmit, onCancel);
		expect(view.container.querySelector("textarea")).toBeNull();
		// No mic and no send arrow of its own: the form's Comment button sends.
		expect(view.queryByRole("button", { name: "Dictate" })).toBeNull();
		expect(view.queryByRole("button", { name: "Send message" })).toBeNull();
		const { root, type } = editorIn(view.container);
		const comment = view.getByRole("button", { name: /Comment/ });
		expect((comment as HTMLButtonElement).disabled).toBe(true);

		await type("  fix it  ");
		expect((comment as HTMLButtonElement).disabled).toBe(false);
		await act(async () => {
			fireEvent.keyDown(root, { key: "Enter" });
		});
		expect(onSubmit).not.toHaveBeenCalled();
		await act(async () => {
			fireEvent.keyDown(root, { key: "Enter", metaKey: true, ctrlKey: true });
		});
		await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
		expect(onSubmit.mock.calls[0]?.[0]).toMatchObject({
			comment: expect.stringContaining("fix it"),
			target: { kind: "new", configId: "claude-1" },
		});
		// The draft stays until the page closes the composer.
		await act(async () => {
			fireEvent.click(comment);
		});
		await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(2));

		fireEvent.keyDown(root, { key: "Escape" });
		expect(onCancel).toHaveBeenCalledTimes(1);
	});
}

test("the diff pane, shared composer: a dropped file is written first and named in the comment", async () => {
	useChatModuleStore.getState().setPart("comments", true);
	const onSubmit = mock((_input: unknown) => {});
	const view = callers[0]?.render(onSubmit, () => {});
	if (!view) throw new Error("no diff pane caller");
	const { root, type, drop } = editorIn(view.container);
	await type("look");
	await drop(new File(["x"], "notes one.txt", { type: "text/plain" }));
	await act(async () => {
		fireEvent.keyDown(root, { key: "Enter", metaKey: true, ctrlKey: true });
	});
	await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
	expect(attached.map((files) => files.map((file) => file.name))).toEqual([
		["notes one.txt"],
	]);
	expect(onSubmit.mock.calls[0]?.[0]).toMatchObject({
		comment: "look '.organon/attachments/notes one.txt'",
	});
});

test("the pull request, shared composer: a dropped file adds nothing", async () => {
	useChatModuleStore.getState().setPart("comments", true);
	const onSubmit = mock((_input: unknown) => {});
	const view = callers[1]?.render(onSubmit, () => {});
	if (!view) throw new Error("no pull request caller");
	const { root, type, drop } = editorIn(view.container);
	await type("look");
	await drop(new File(["x"], "shot.png", { type: "image/png" }));
	await act(async () => {
		fireEvent.keyDown(root, { key: "Enter", metaKey: true, ctrlKey: true });
	});
	await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
	expect(attached).toEqual([]);
	expect(onSubmit.mock.calls[0]?.[0]).toMatchObject({ comment: "look" });
});

test("shared composer: Esc in the browse menu closes the menu, not the comment", async () => {
	useChatModuleStore.getState().setPart("comments", true);
	const onCancel = mock(() => {});
	const view = callers[0]?.render(() => {}, onCancel);
	if (!view) throw new Error("no diff pane caller");
	const { root, type } = editorIn(view.container);
	await type("keep me");
	await act(async () => {
		fireEvent.click(
			view.getByRole("button", { name: /Add files, apps, and more/ }),
		);
	});
	const menu = () => view.container.querySelector("form [role=listbox]");
	expect(menu()).toBeTruthy();
	await act(async () => {
		fireEvent.keyDown(root, { key: "Escape" });
	});
	expect(menu()).toBeNull();
	expect(onCancel).not.toHaveBeenCalled();
	expect(root.textContent).toContain("keep me");
	// With the menu closed, Esc closes the comment as before.
	fireEvent.keyDown(root, { key: "Escape" });
	expect(onCancel).toHaveBeenCalledTimes(1);
});
