import { Trans } from "@lingui/react/macro";
import {
	DropdownMenuCheckboxItem,
	DropdownMenuItem,
	DropdownMenuSeparator,
} from "@organon/ui/dropdown-menu";
import { BsTerminalPlus } from "react-icons/bs";
import { LuGitCompareArrows, LuMessageSquare } from "react-icons/lu";
import { TbWorld } from "react-icons/tb";
import { HotkeyMenuShortcut } from "renderer/components/HotkeyMenuShortcut";

interface AddTabMenuProps {
	onAddTerminal: () => void;
	runAfterClose: (action: () => void) => void;
	onAddChat?: (() => void) | undefined;
	onAddBrowser?: (() => void) | undefined;
	onAddChanges?: (() => void) | undefined;
	showPresetsBar: boolean;
	onToggleShowPresetsBar: (enabled: boolean) => void;
}

export function AddTabMenu({
	onAddTerminal,
	runAfterClose,
	onAddChat,
	onAddBrowser,
	onAddChanges,
	showPresetsBar,
	onToggleShowPresetsBar,
}: AddTabMenuProps) {
	return (
		<>
			<DropdownMenuItem
				className="gap-2"
				onClick={() => runAfterClose(onAddTerminal)}
			>
				<BsTerminalPlus className="size-4" />
				<span>
					<Trans>Terminal</Trans>
				</span>
				<HotkeyMenuShortcut hotkeyId="NEW_GROUP" />
			</DropdownMenuItem>
			{onAddChat && (
				<DropdownMenuItem className="gap-2" onClick={onAddChat}>
					<LuMessageSquare className="size-4" />
					<span>
						<Trans>Chat</Trans>
					</span>
					<HotkeyMenuShortcut hotkeyId="NEW_CHAT" />
				</DropdownMenuItem>
			)}
			{onAddBrowser && (
				<DropdownMenuItem className="gap-2" onClick={onAddBrowser}>
					<TbWorld className="size-4" />
					<span>
						<Trans>Browser</Trans>
					</span>
					<HotkeyMenuShortcut hotkeyId="NEW_BROWSER" />
				</DropdownMenuItem>
			)}
			{onAddChanges && (
				<DropdownMenuItem className="gap-2" onClick={onAddChanges}>
					<LuGitCompareArrows className="size-4" />
					<span>
						<Trans>Changes</Trans>
					</span>
					<HotkeyMenuShortcut hotkeyId="OPEN_DIFF_VIEWER" />
				</DropdownMenuItem>
			)}
			<DropdownMenuSeparator />
			<DropdownMenuCheckboxItem
				checked={showPresetsBar}
				onCheckedChange={(checked) => onToggleShowPresetsBar(checked === true)}
				onSelect={(event) => event.preventDefault()}
			>
				<Trans>Show Shortcuts Bar</Trans>
			</DropdownMenuCheckboxItem>
		</>
	);
}
