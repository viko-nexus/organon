import { expect, type Mock, test } from "bun:test";
import { Menu } from "electron";
import { MAIL_BODY_FRAME_NAME } from "shared/mail/frame";
import {
	attachMailContextMenu,
	buildMailContextMenu,
} from "./mail-context-menu";

function params(
	overrides: Partial<Electron.ContextMenuParams> = {},
): Electron.ContextMenuParams {
	return {
		linkURL: "",
		selectionText: "",
		isEditable: false,
		frame: { name: MAIL_BODY_FRAME_NAME },
		editFlags: { canCopy: true, canPaste: false, canSelectAll: true },
		...overrides,
	} as unknown as Electron.ContextMenuParams;
}

const calls: string[] = [];
const wc = {
	copy: () => calls.push("copy"),
	selectAll: () => calls.push("selectAll"),
	reload: () => calls.push("reload"),
} as unknown as Electron.WebContents;

type Template = ReturnType<typeof buildMailContextMenu>;
const labels = (items: Template) =>
	items.map((item) => ("label" in item ? item.label : "---"));
const click = (item: Template[number] | undefined) =>
	(item as Electron.MenuItemConstructorOptions).click?.(
		{} as Electron.MenuItem,
		undefined,
		{} as Electron.KeyboardEvent,
	);

test("a link in a message can open in a tab or the default browser, or be copied", () => {
	const opened: string[] = [];
	const items = buildMailContextMenu(
		wc,
		params({ linkURL: "https://app.notion.com/p/abc" }),
		(url) => opened.push(url),
	);

	expect(labels(items)).toEqual([
		"Open Link in New Tab",
		"Open Link in Default Browser",
		"Copy Link Address",
		"---",
		"Select All",
	]);
	click(items[0]);
	expect(opened).toEqual(["https://app.notion.com/p/abc"]);
});

test("a mail address link has no tab to open in", () => {
	const items = buildMailContextMenu(
		wc,
		params({ linkURL: "mailto:someone@example.com" }),
		() => {},
	);

	expect(labels(items)).not.toContain("Open Link in New Tab");
	expect(labels(items)).toContain("Copy Link Address");
});

test("selected text can be copied, and the menu never reloads the app around the message", () => {
	calls.length = 0;
	const items = buildMailContextMenu(
		wc,
		params({ selectionText: "invoice 42" }),
		() => {},
	);

	expect(labels(items)).toEqual(["Copy", "Select All"]);
	click(items[0]);
	expect(calls).toEqual(["copy"]);
	for (const label of ["Back", "Forward", "Reload", "Copy Page URL"]) {
		expect(labels(items)).not.toContain(label);
	}
});

test("only a right-click inside the message body shows the mail menu", () => {
	let onContextMenu:
		| ((event: unknown, params: Electron.ContextMenuParams) => void)
		| undefined;
	const window = {
		...wc,
		on: (name: string, listener: typeof onContextMenu) => {
			if (name === "context-menu") onContextMenu = listener;
		},
	} as unknown as Electron.WebContents;
	const buildFromTemplate = Menu.buildFromTemplate as unknown as Mock<
		(template: Template) => unknown
	>;
	let template: Template = [];
	let shown = 0;
	buildFromTemplate.mockImplementation((items) => {
		template = items;
		return {
			popup: () => {
				shown += 1;
			},
		};
	});
	const opened: string[] = [];
	try {
		attachMailContextMenu(window, (url) => opened.push(url));
		const link = "https://example.com/invoice";
		// The app's own page, another frame, and an editable field are not the message.
		onContextMenu?.({}, params({ linkURL: link, frame: null }));
		onContextMenu?.(
			{},
			params({
				linkURL: link,
				frame: { name: "" } as unknown as Electron.WebFrameMain,
			}),
		);
		onContextMenu?.({}, params({ isEditable: true }));
		expect(shown).toBe(0);

		onContextMenu?.({}, params({ linkURL: link }));
	} finally {
		buildFromTemplate.mockImplementation(() => ({}));
	}

	expect(shown).toBe(1);
	click(template[0]);
	expect(opened).toEqual(["https://example.com/invoice"]);
});
