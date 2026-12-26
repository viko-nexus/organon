import { type ComponentProps, useState } from "react";
import { TerminalChatInput } from "./components/TerminalChatInput";

/**
 * Rich input docked under a terminal pane, on the shared chat composer. It mounts on first open
 * and stays mounted, so a draft survives close and reopen; keyed by terminalId so each terminal
 * keeps its own composer.
 */
export function TerminalRichInput(
	props: ComponentProps<typeof TerminalChatInput>,
) {
	const [opened, setOpened] = useState(props.isOpen);
	if (props.isOpen && !opened) setOpened(true);
	if (!opened) return null;
	return <TerminalChatInput key={props.terminalId} {...props} />;
}
