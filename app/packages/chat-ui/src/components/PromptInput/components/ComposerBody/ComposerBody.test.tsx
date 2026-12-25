import { afterAll, afterEach, expect, test } from "bun:test";
import { GlobalRegistrator } from "@happy-dom/global-registrator";
import type { TextFormatType } from "lexical";

const alreadyRegistered = GlobalRegistrator.isRegistered;
if (!alreadyRegistered) GlobalRegistrator.register();
(
	globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
).IS_REACT_ACT_ENVIRONMENT = true;

const { act, cleanup, render } = await import("@testing-library/react");
const { IS_APPLE } = await import("@lexical/utils");
const {
	$getRoot,
	$getSelection,
	$isRangeSelection,
	getNearestEditorFromDOMNode,
} = await import("lexical");
const { PromptInput } = await import("../../PromptInput");

afterEach(cleanup);
afterAll(() => {
	if (!alreadyRegistered) GlobalRegistrator.unregister();
});

const SHORTCUTS: [key: string, format: TextFormatType][] = [
	["b", "bold"],
	["i", "italic"],
];

async function pressFormatShortcut(key: string, selection: "word" | "caret") {
	const view = render(
		<PromptInput
			commands={[]}
			draft={{ segments: [{ type: "text", text: "hello" }], attachments: [] }}
			mentionProviders={[]}
		/>,
	);
	const editable = view.container.querySelector(
		"[contenteditable]",
	) as HTMLElement;
	const editor = getNearestEditorFromDOMNode(editable);
	if (!editor) throw new Error("composer has no Lexical editor");
	const text = editable.querySelector("[data-lexical-text]")?.firstChild;
	if (!text) throw new Error("draft text did not load");
	await act(async () => {
		editable.focus();
		document
			.getSelection()
			?.setBaseAndExtent(text, selection === "word" ? 0 : 5, text, 5);
	});

	const reachedDocument: Event[] = [];
	const onDocumentKeyDown = (event: Event) => reachedDocument.push(event);
	const event = new KeyboardEvent("keydown", {
		key,
		code: `Key${key.toUpperCase()}`,
		...(IS_APPLE ? { metaKey: true } : { ctrlKey: true }),
		bubbles: true,
		cancelable: true,
	});
	document.addEventListener("keydown", onDocumentKeyDown);
	try {
		await act(async () => {
			editable.dispatchEvent(event);
		});
	} finally {
		document.removeEventListener("keydown", onDocumentKeyDown);
	}

	const formatted = (format: TextFormatType) =>
		editor.getEditorState().read(() => {
			const current = $getSelection();
			return (
				$getRoot()
					.getAllTextNodes()
					.some((node) => node.hasFormat(format)) ||
				($isRangeSelection(current) && current.hasFormat(format))
			);
		});
	return {
		event,
		reachedDocument: reachedDocument.includes(event),
		formatted,
	};
}

test.each(
	SHORTCUTS,
)("mod+%s formats selected text and keeps the key from app hotkeys", async (key, format) => {
	const result = await pressFormatShortcut(key, "word");
	expect(result.formatted(format)).toBe(true);
	expect(result.reachedDocument).toBe(false);
});

test.each(
	SHORTCUTS,
)("Ctrl+%s with a caret formats the next text and keeps the key from app hotkeys", async (key, format) => {
	expect(IS_APPLE).toBe(false);
	const result = await pressFormatShortcut(key, "caret");
	expect(result.formatted(format)).toBe(true);
	expect(result.reachedDocument).toBe(false);
});

test("one undo takes back a chip inserted right after typing", async () => {
	const { UNDO_COMMAND } = await import("lexical");
	const { createRef } = await import("react");
	const ref = createRef<import("../../types").PromptInputHandle>();
	const view = render(
		<PromptInput
			ref={ref}
			commands={[]}
			draft={{ segments: [{ type: "text", text: "use " }], attachments: [] }}
			mentionProviders={[]}
		/>,
	);
	const editable = view.container.querySelector(
		"[contenteditable]",
	) as HTMLElement;
	const editor = getNearestEditorFromDOMNode(editable);
	if (!editor) throw new Error("composer has no Lexical editor");
	await act(async () => {
		editor.update(() => $getRoot().selectEnd());
	});
	for (const char of "/find") {
		await act(async () => {
			editor.update(() => {
				const selection = $getSelection();
				if ($isRangeSelection(selection)) selection.insertText(char);
			});
		});
	}
	await act(async () => {
		editor.update(() => {
			const selection = $getSelection();
			if (!$isRangeSelection(selection)) return;
			const node = selection.anchor.getNode();
			node.setTextContent("use ");
			node.selectEnd();
		});
		ref.current?.insertChip({
			label: "Find skills",
			serialized: "$find-skills",
		});
	});
	await act(async () => {
		editor.dispatchCommand(UNDO_COMMAND, undefined);
	});
	expect(editor.getEditorState().read(() => $getRoot().getTextContent())).toBe(
		"use /find",
	);
});

test.each([
	["Use /zzzz", false],
	["Use /cod", true],
])("ArrowUp after %j is taken by the menu only when a command matches", async (typed, taken) => {
	const { KEY_ARROW_UP_COMMAND } = await import("lexical");
	const view = render(
		<PromptInput
			commands={[
				{
					id: "code-review",
					title: "/code-review",
					inline: true,
					onSelect: () => {},
				},
			]}
			mentionProviders={[]}
		/>,
	);
	const editable = view.container.querySelector(
		"[contenteditable]",
	) as HTMLElement;
	const editor = getNearestEditorFromDOMNode(editable);
	if (!editor) throw new Error("composer has no Lexical editor");
	await act(async () => {
		editable.focus();
		editor.update(() => $getRoot().selectEnd());
	});
	for (const char of typed) {
		await act(async () => {
			editor.update(() => {
				const selection = $getSelection();
				if ($isRangeSelection(selection)) selection.insertText(char);
			});
		});
	}
	const event = new KeyboardEvent("keydown", {
		key: "ArrowUp",
		cancelable: true,
	});
	let handled = false;
	await act(async () => {
		handled = editor.dispatchCommand(KEY_ARROW_UP_COMMAND, event);
	});
	expect(handled).toBe(taken);
});

const REVIEW_COMMAND = {
	id: "code-review",
	title: "/code-review",
	inline: true,
	onSelect: () => {},
};

test("the composer look's attach and / buttons stay hidden until the look is on", () => {
	const view = render(
		<PromptInput commands={[REVIEW_COMMAND]} mentionProviders={[]} />,
	);
	for (const name of ["Attach files", "Commands"]) {
		const classes = view.getByRole("button", { name }).classList;
		expect(classes.contains("hidden")).toBe(true);
		expect(classes.contains("chat-composer:flex")).toBe(true);
	}
});

test("the / button starts a command at the caret", async () => {
	const view = render(
		<PromptInput
			commands={[REVIEW_COMMAND]}
			draft={{ segments: [{ type: "text", text: "then" }], attachments: [] }}
			mentionProviders={[]}
		/>,
	);
	const editable = view.container.querySelector(
		"[contenteditable]",
	) as HTMLElement;
	const editor = getNearestEditorFromDOMNode(editable);
	if (!editor) throw new Error("composer has no Lexical editor");
	await act(async () => {
		editor.update(() => $getRoot().selectEnd());
	});
	await act(async () => {
		view.getByRole("button", { name: "Commands" }).click();
	});
	expect(editor.getEditorState().read(() => $getRoot().getTextContent())).toBe(
		"then /",
	);
});

test("the / button is left out when the chat has no commands", () => {
	const view = render(<PromptInput commands={[]} mentionProviders={[]} />);
	expect(view.queryByRole("button", { name: "Commands" })).toBeNull();
});

test("the attach button opens the file picker", () => {
	const view = render(<PromptInput commands={[]} mentionProviders={[]} />);
	const input = view.container.querySelector(
		'input[type="file"]',
	) as HTMLInputElement;
	let opened = 0;
	input.click = () => {
		opened += 1;
	};
	view.getByRole("button", { name: "Attach files" }).click();
	expect(opened).toBe(1);
});

async function composer(props: Record<string, unknown> = {}) {
	const { createRef } = await import("react");
	const ref = createRef<import("../../types").PromptInputHandle>();
	const sent: string[] = [];
	const drafts: import("../../types").ComposerDraft[] = [];
	const view = render(
		<PromptInput
			ref={ref}
			commands={[]}
			mentionProviders={[]}
			draft={{ segments: [{ type: "text", text: "fix it" }], attachments: [] }}
			onSubmit={(payload) => {
				sent.push(payload.text);
				return false;
			}}
			onDraftChange={(draft) => drafts.push(draft)}
			{...props}
		/>,
	);
	const editable = view.container.querySelector(
		"[contenteditable]",
	) as HTMLElement;
	const editor = getNearestEditorFromDOMNode(editable);
	if (!editor) throw new Error("composer has no Lexical editor");
	await act(async () => {
		editor.update(() => $getRoot().selectEnd());
	});
	const enter = async (init: KeyboardEventInit = {}) => {
		const { KEY_ENTER_COMMAND } = await import("lexical");
		const event = new KeyboardEvent("keydown", {
			key: "Enter",
			cancelable: true,
			...init,
		});
		let handled = false;
		await act(async () => {
			handled = editor.dispatchCommand(KEY_ENTER_COMMAND, event);
		});
		return handled;
	};
	return { view, editor, ref, sent, drafts, enter };
}

test("with submitKey mod-enter, ⌘/Ctrl+Enter sends and Enter is left to make a new line", async () => {
	const { sent, enter, editor } = await composer({ submitKey: "mod-enter" });
	await enter();
	expect(sent).toEqual([]);
	expect(editor.getEditorState().read(() => $getRoot().getChildrenSize())).toBe(
		2,
	);
	await enter(IS_APPLE ? { metaKey: true } : { ctrlKey: true });
	expect(sent).toEqual(["fix it"]);
});

test("by default Enter sends", async () => {
	const { sent, enter } = await composer();
	expect(await enter()).toBe(true);
	expect(sent).toEqual(["fix it"]);
});

test("without its send button, the page sends through the handle", async () => {
	const { view, ref, sent } = await composer({
		sendButton: false,
		dictation: { transcribe: () => "" },
	});
	expect(view.queryByRole("button", { name: "Send message" })).toBeNull();
	expect(view.queryByRole("button", { name: "Dictate" })).toBeNull();
	await act(async () => ref.current?.submit());
	expect(sent).toEqual(["fix it"]);
});

test.each([
	[true, 2],
	[false, 0],
])("acceptFiles %p: a file and a long paste make %p attachments", async (acceptFiles, count) => {
	const { PASTE_COMMAND } = await import("lexical");
	const { view, editor, ref, drafts } = await composer({ acceptFiles });
	expect(Boolean(view.queryByRole("button", { name: "Attach files" }))).toBe(
		acceptFiles,
	);
	await act(async () => {
		ref.current?.addFiles([new File(["x"], "shot.png", { type: "image/png" })]);
	});
	const long = "line\n".repeat(1200);
	const paste = new ClipboardEvent("paste", { cancelable: true });
	Object.defineProperty(paste, "clipboardData", {
		value: {
			getData: (type: string) => (type === "text/plain" ? long : ""),
			types: ["text/plain"],
			files: [],
			items: [],
		},
	});
	await act(async () => {
		editor.dispatchCommand(PASTE_COMMAND, paste);
	});
	expect(drafts.at(-1)?.attachments.length).toBe(count);
	const text = editor.getEditorState().read(() => $getRoot().getTextContent());
	expect(text.includes("line\nline")).toBe(!acceptFiles);
});

test.each([
	[true, 1],
	[false, 0],
])("the @ button shows only when there is something to browse (files: %p)", (acceptFiles, count) => {
	const view = render(
		<PromptInput
			commands={[]}
			mentionProviders={[]}
			acceptFiles={acceptFiles}
		/>,
	);
	expect(
		view.queryAllByRole("button", { name: /Add files, apps, and more/ }),
	).toHaveLength(count);
});

test.each([
	[true, 1],
	[false, 0],
])("pasteAsAttachment %p: a long paste makes %p attachments, a file still one", async (pasteAsAttachment, pasted) => {
	const { PASTE_COMMAND } = await import("lexical");
	const { editor, ref, drafts } = await composer({ pasteAsAttachment });
	const long = "line\n".repeat(1200);
	const paste = new ClipboardEvent("paste", { cancelable: true });
	Object.defineProperty(paste, "clipboardData", {
		value: {
			getData: (type: string) => (type === "text/plain" ? long : ""),
			types: ["text/plain"],
			files: [],
			items: [],
		},
	});
	await act(async () => {
		editor.dispatchCommand(PASTE_COMMAND, paste);
	});
	expect(drafts.at(-1)?.attachments.length ?? 0).toBe(pasted);
	const text = editor.getEditorState().read(() => $getRoot().getTextContent());
	expect(text.includes("line\nline")).toBe(!pasteAsAttachment);
	await act(async () => {
		ref.current?.addFiles([
			new File(["x"], "notes.txt", { type: "text/plain" }),
		]);
	});
	expect(drafts.at(-1)?.attachments.length).toBe(pasted + 1);
});

test("the @ button appears when a list that loads late gains an entry", async () => {
	const { waitFor } = await import("@testing-library/react");
	const provider = (labels: string[]) => [
		{
			id: "plugins",
			title: "Plugins",
			priority: 0,
			source: {
				kind: "static" as const,
				load: () =>
					labels.map((label) => ({ id: label, label, select: () => {} })),
			},
		},
	];
	const ui = (labels: string[]) => (
		<PromptInput
			commands={[]}
			mentionProviders={provider(labels)}
			acceptFiles={false}
		/>
	);
	const browse = () =>
		view.queryAllByRole("button", { name: /Add files, apps, and more/ });
	const view = render(ui([]));
	await act(async () => {});
	expect(browse()).toHaveLength(0);
	view.rerender(ui(["Docs"]));
	await waitFor(() => expect(browse()).toHaveLength(1));
});

test("clear() empties the text and the attachments, as a send does", async () => {
	const { editor, ref, drafts, sent } = await composer();
	await act(async () => {
		ref.current?.addFiles([
			new File(["x"], "notes.txt", { type: "text/plain" }),
		]);
	});
	expect(drafts.at(-1)?.attachments.length).toBe(1);
	await act(async () => {
		ref.current?.clear();
	});
	expect(editor.getEditorState().read(() => $getRoot().getTextContent())).toBe(
		"",
	);
	expect(drafts.at(-1)?.attachments.length).toBe(0);
	expect(sent).toEqual([]);
});
