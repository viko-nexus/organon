import { cn } from "@organon/ui/utils";
import { useSleepingHiddenPages } from "renderer/hooks/useSleepingHiddenPages";
import { ResizablePanel } from "renderer/screens/main/components/ResizablePanel";
import {
	LAPTOP_PANEL_WIDTH,
	type LaptopTab,
	useLaptopPanelStore,
} from "renderer/stores/laptop-panel";
import { LaptopBrowser } from "./components/LaptopBrowser";
import { LaptopFiles } from "./components/LaptopFiles";
import { LaptopNewTab } from "./components/LaptopNewTab";
import { LaptopTabStrip } from "./components/LaptopTabStrip";
import { LaptopTerminal } from "./components/LaptopTerminal";

function TabContent({ tab }: { tab: LaptopTab }) {
	switch (tab.kind) {
		case "new":
			return <LaptopNewTab tabId={tab.id} />;
		case "browser":
			return <LaptopBrowser tab={tab} />;
		case "files":
			return <LaptopFiles tab={tab} />;
		case "terminal":
			return <LaptopTerminal />;
	}
}

/**
 * A browser, the laptop's files and a terminal beside Mail or Messages. It and
 * its tabs stay mounted while hidden, so a shell or a page keeps running.
 */
export function LaptopPanel({ shown }: { shown: boolean }) {
	const isOpen = useLaptopPanelStore((state) => state.isOpen);
	const width = useLaptopPanelStore((state) => state.width);
	const setWidth = useLaptopPanelStore((state) => state.setWidth);
	const tabs = useLaptopPanelStore((state) => state.tabs);
	const activeId = useLaptopPanelStore((state) => state.activeId);
	// Only browser tabs sleep: a terminal keeps its shell running.
	const asleep = useSleepingHiddenPages(
		tabs.filter((tab) => tab.kind === "browser").map((tab) => tab.id),
		isOpen && shown ? activeId : null,
	);
	if (tabs.length === 0) return null;
	return (
		<div className={isOpen && shown ? "contents" : "hidden"}>
			<ResizablePanel
				width={width}
				onWidthChange={setWidth}
				minWidth={LAPTOP_PANEL_WIDTH.min}
				maxWidth={LAPTOP_PANEL_WIDTH.max}
				handleSide="left"
				onDoubleClickHandle={() => setWidth(LAPTOP_PANEL_WIDTH.default)}
				className="border-l border-border"
			>
				<div className="flex h-full min-w-0 flex-col">
					<LaptopTabStrip />
					<div className="relative min-h-0 flex-1">
						{tabs.map((tab) => (
							<div
								key={tab.id}
								inert={tab.id !== activeId}
								className={cn(
									"absolute inset-0 flex flex-col",
									tab.id !== activeId && "invisible",
								)}
							>
								{!asleep.has(tab.id) && <TabContent tab={tab} />}
							</div>
						))}
					</div>
				</div>
			</ResizablePanel>
		</div>
	);
}
