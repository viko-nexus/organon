import { afterEach, beforeEach, expect, mock, test } from "bun:test";
import type { ChatHost } from "@organon/chat-ui/ChatHost";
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
import type { DesignModePayload } from "shared/browser-design-mode";

mock.module("renderer/hooks/host-service/useTerminalAgentBindings", () => ({
	useTerminalAgentBindings: () => new Map(),
}));
mock.module("renderer/hooks/host-service/useWorkspaceHostUrl", () => ({
	useWorkspaceHostUrl: () => "http://host",
}));
mock.module("renderer/hooks/host-service/useSendToTerminalAgent", () => ({
	useSendToTerminalAgent: () => ({ send: async () => {} }),
}));
mock.module("renderer/hooks/useV2AgentConfigs", () => ({
	useV2AgentConfigs: () => ({
		data: [{ id: "claude-1", presetId: "claude", label: "Claude" }],
	}),
}));
const PANE =
	"renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/BrowserPane";
mock.module(`${PANE}/writeDesignModeAttachments`, () => ({
	writeDesignModeAttachments: async () => ({
		contextPath: "context.md",
		screenshotPath: "shot.png",
	}),
}));
const target = await import(
	"renderer/routes/_authenticated/_dashboard/components/AgentSessionPicker/hooks/useAgentSessionTarget"
);
mock.module(
	"renderer/routes/_authenticated/_dashboard/components/AgentSessionPicker",
	() => ({ ...target, AgentSessionPicker: () => null }),
);
const { ChatHostProvider } = await import("@organon/chat-ui/ChatHost");
const { TooltipProvider } = await import("@organon/ui/tooltip");
const { DesignModePopover } = await import("./DesignModePopover");

beforeEach(() => {
	window.localStorage.clear();
	useChatModuleStore.getState().setPart("comments", false);
});
afterEach(cleanup);

const host = {
	localFiles: { pathOf: () => undefined, reveal: () => {} },
	usePluginMentionProvider: () => ({
		id: "plugins",
		title: "Plugins",
		// One plugin, so the browse menu has a row to show.
		source: {
			kind: "static",
			load: () => [{ id: "plugin:docs", label: "Docs", select: () => {} }],
		},
	}),
	useDictation: () => undefined,
	useAttachmentPreview: () => ({ onAttachmentClick: () => {}, overlay: null }),
	FileIcon: () => null,
	PluginIcon: () => null,
} as unknown as ChatHost;
const silent: TRPCLink<AppRouter> = () => () => observable(() => {});
const trpcClient = workspaceTrpc.createClient({ links: [silent] });
const payload = {
	page: { sanitizedUrl: "http://localhost:3000/", title: "Home" },
	target: {
		tagName: "button",
		selector: "button.save",
		elementPath: "button.save",
		reactComponents: null,
		sourceFile: null,
		textSnippet: "Save",
		accessibility: { role: "button", accessibleName: "Save", ariaLabel: null },
	},
	nearbyText: [],
	ancestorPath: [],
	screenshot: null,
} as unknown as DesignModePayload;

function popover() {
	const onDismiss = mock(() => {});
	const onSent = mock(() => {});
	const prompts: string[] = [];
	const view = render(
		<workspaceTrpc.Provider client={trpcClient} queryClient={new QueryClient()}>
			<QueryClientProvider client={new QueryClient()}>
				<ChatHostProvider host={host}>
					<TooltipProvider>
						<DesignModePopover
							workspaceId="w1"
							paneId="p1"
							payload={payload}
							style={{}}
							onDismiss={onDismiss}
							onSent={onSent}
							onCreateNewAgentSession={async (input) => {
								prompts.push(input.prompt);
								return { terminalId: "t1" };
							}}
						/>
					</TooltipProvider>
				</ChatHostProvider>
			</QueryClientProvider>
		</workspaceTrpc.Provider>,
	);
	return { view, onDismiss, onSent, prompts };
}

type LexicalRoot = HTMLElement & {
	__lexicalEditor: {
		parseEditorState(json: string): unknown;
		setEditorState(state: unknown): void;
	};
};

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
	const root_ = {
		type: "root",
		version: 1,
		direction: null,
		format: "",
		indent: 0,
		children: [paragraph],
	};
	await act(async () => {
		editor.setEditorState(
			editor.parseEditorState(JSON.stringify({ root: root_ })),
		);
	});
}

test.each([
	false,
	true,
])("shared composer %p: Enter sends, Shift+Enter does not, Esc dismisses", async (shared) => {
	useChatModuleStore.getState().setPart("comments", shared);
	const { view, onDismiss, onSent, prompts } = popover();
	const box = shared
		? (view.container.querySelector("[contenteditable]") as LexicalRoot)
		: (view.container.querySelector("textarea") as HTMLTextAreaElement);
	expect(Boolean(view.container.querySelector("textarea"))).toBe(!shared);
	expect(view.queryByRole("button", { name: "Dictate" })).toBeNull();
	expect(view.queryByRole("button", { name: "Send message" })).toBeNull();
	const send = view.getByRole("button", {
		name: "Send to agent",
	}) as HTMLButtonElement;
	expect(send.disabled).toBe(true);

	if (shared) await typeIn(box as LexicalRoot, "make it blue");
	else fireEvent.change(box, { target: { value: "make it blue" } });
	expect(send.disabled).toBe(false);

	await act(async () => {
		fireEvent.keyDown(box, { key: "Enter", shiftKey: true });
	});
	expect(prompts).toEqual([]);
	await act(async () => {
		fireEvent.keyDown(box, { key: "Enter" });
	});
	await waitFor(() => expect(onSent).toHaveBeenCalledTimes(1));
	expect(prompts).toHaveLength(1);
	expect(prompts[0]).toContain("make it blue");

	fireEvent.keyDown(box, { key: "Escape" });
	expect(onDismiss).toHaveBeenCalledTimes(1);
});

test("shared composer: Esc in the browse menu closes the menu, not the popover", async () => {
	useChatModuleStore.getState().setPart("comments", true);
	const { view, onDismiss } = popover();
	const root = view.container.querySelector("[contenteditable]") as LexicalRoot;
	// The @ button shows once the plugin list has loaded.
	const browse = await view.findByRole("button", {
		name: /Add files, apps, and more/,
	});
	await act(async () => {
		fireEvent.click(browse);
	});
	const menu = () => view.container.querySelector("form [role=listbox]");
	await waitFor(() => expect(menu()).toBeTruthy());
	await act(async () => {
		fireEvent.keyDown(root, { key: "Escape" });
	});
	expect(menu()).toBeNull();
	expect(onDismiss).not.toHaveBeenCalled();
	fireEvent.keyDown(root, { key: "Escape" });
	expect(onDismiss).toHaveBeenCalledTimes(1);
});
