import { useHotkey } from "renderer/hotkeys";
import { RightSidebarToggle } from "renderer/routes/_authenticated/_dashboard/components/RightSidebarToggle";
import { useLaptopPanelStore } from "renderer/stores/laptop-panel";

/** Opens the browser, files and terminal panel beside Mail or Messages. */
export function LaptopPanelToggle() {
	const isOpen = useLaptopPanelStore((state) => state.isOpen);
	const toggle = useLaptopPanelStore((state) => state.toggle);
	useHotkey("TOGGLE_SIDEBAR", toggle);
	return <RightSidebarToggle isOpen={isOpen} onToggle={toggle} compact />;
}
