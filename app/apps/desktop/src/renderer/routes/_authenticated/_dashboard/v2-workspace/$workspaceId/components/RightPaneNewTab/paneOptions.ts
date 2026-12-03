import type { MessageDescriptor } from "@lingui/core";
import { msg } from "@lingui/core/macro";
import type { CreatePaneInput } from "@organon/panes";
import type { IconType } from "react-icons";
import { BsTerminalPlus } from "react-icons/bs";
import { LuFileDiff, LuFileText, LuFolderTree } from "react-icons/lu";
import { TbSpy, TbWorld } from "react-icons/tb";
import type { HotkeyId } from "renderer/hotkeys";
import type {
	BrowserPaneData,
	PaneViewerData,
	TerminalPaneData,
} from "../../types";
import { NEW_DIFF_PANE } from "../../utils/openChangesPaneInStore";
import type { RightPaneKind } from "./types";

export interface RightPaneOption {
	kind: RightPaneKind;
	label: MessageDescriptor;
	Icon: IconType;
	hotkeyId?: HotkeyId;
}

const RIGHT_PANE_OPTIONS: RightPaneOption[] = [
	{
		kind: "terminal",
		label: msg({ message: "Terminal" }),
		Icon: BsTerminalPlus,
		hotkeyId: "NEW_GROUP",
	},
	{
		kind: "browser",
		label: msg({ message: "Browser" }),
		Icon: TbWorld,
		hotkeyId: "NEW_BROWSER",
	},
	{
		kind: "incognito-browser",
		label: msg({ message: "Incognito browser" }),
		Icon: TbSpy,
	},
	{
		kind: "diff",
		label: msg({ message: "Changes" }),
		Icon: LuFileDiff,
		hotkeyId: "OPEN_DIFF_VIEWER",
	},
	{ kind: "files", label: msg({ message: "Files" }), Icon: LuFolderTree },
	{ kind: "pages-list", label: msg({ message: "Pages" }), Icon: LuFileText },
];

export function getRightPaneOptions(): RightPaneOption[] {
	return RIGHT_PANE_OPTIONS;
}

export function createRightPane(
	kind: RightPaneKind,
	{
		mintTerminalId,
		browserUrl,
	}: { mintTerminalId: () => string; browserUrl: string },
): CreatePaneInput<PaneViewerData> {
	switch (kind) {
		case "files":
		case "pages-list":
			return { kind, data: { kind } };
		case "diff":
			return { kind, data: { ...NEW_DIFF_PANE.data } };
		case "browser":
			return { kind, data: { url: browserUrl } as BrowserPaneData };
		case "incognito-browser":
			return {
				kind: "browser",
				data: { url: browserUrl, incognito: true } as BrowserPaneData,
			};
		case "terminal":
			return {
				kind,
				data: {
					terminalId: mintTerminalId(),
					createOnAttach: true,
				} as TerminalPaneData,
			};
	}
}
