import type { ChatHost } from "@organon/chat-ui/ChatHost";
import { useHotkey } from "renderer/hotkeys";
import { usePaneHotkeyEnabled } from "renderer/routes/_authenticated/_dashboard/hooks/usePaneHotkeyEnabled";

/** The app's FIND_IN_CHAT shortcut, live only in the active pane. */
export const useFindHotkey: ChatHost["useFindHotkey"] = (
	show,
	{ isActive, ignoreEventWhen },
) => {
	const enabled = usePaneHotkeyEnabled(isActive);
	useHotkey("FIND_IN_CHAT", show, {
		enabled,
		preventDefault: true,
		ignoreEventWhen,
	});
};
