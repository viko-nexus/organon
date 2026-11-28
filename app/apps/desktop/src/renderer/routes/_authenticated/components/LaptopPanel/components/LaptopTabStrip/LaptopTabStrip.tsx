import { useLingui } from "@lingui/react/macro";
import { cn } from "@organon/ui/utils";
import type { ReactNode } from "react";
import { LuFolder, LuGlobe, LuPlus, LuTerminal, LuX } from "react-icons/lu";
import {
	type LaptopTab,
	useLaptopPanelStore,
} from "renderer/stores/laptop-panel";

const ICONS: Record<LaptopTab["kind"], ReactNode> = {
	new: <LuPlus className="size-3.5 shrink-0" />,
	browser: <LuGlobe className="size-3.5 shrink-0" />,
	files: <LuFolder className="size-3.5 shrink-0" />,
	terminal: <LuTerminal className="size-3.5 shrink-0" />,
};

export function LaptopTabStrip() {
	const { t } = useLingui();
	const tabs = useLaptopPanelStore((state) => state.tabs);
	const activeId = useLaptopPanelStore((state) => state.activeId);
	const activate = useLaptopPanelStore((state) => state.activate);
	const close = useLaptopPanelStore((state) => state.close);
	const openTab = useLaptopPanelStore((state) => state.openTab);

	const label = (tab: LaptopTab) => {
		switch (tab.kind) {
			case "new":
				return t({ message: "New tab" });
			case "browser":
				return tab.title || t({ message: "Browser" });
			case "files":
				return (
					tab.file?.split("/").pop() ||
					tab.folder?.split("/").pop() ||
					t({ message: "Files" })
				);
			case "terminal":
				return t({ message: "Terminal" });
		}
	};

	return (
		<div className="flex h-12 shrink-0 items-center gap-1 overflow-x-auto border-b border-border px-1.5">
			{tabs.map((tab) => (
				<div
					key={tab.id}
					className={cn(
						"group flex h-7 min-w-0 max-w-44 shrink-0 items-center gap-1.5 rounded-md pl-2 pr-1 text-xs",
						tab.id === activeId
							? "bg-accent text-foreground"
							: "text-muted-foreground hover:bg-fill-hover",
					)}
				>
					<button
						type="button"
						onClick={() => activate(tab.id)}
						className="flex min-w-0 items-center gap-1.5"
					>
						{ICONS[tab.kind]}
						<span className="truncate">{label(tab)}</span>
					</button>
					<button
						type="button"
						aria-label={t({ message: "Close tab" })}
						onClick={() => close(tab.id)}
						className="flex size-5 shrink-0 items-center justify-center rounded opacity-60 hover:bg-fill-hover hover:opacity-100"
					>
						<LuX className="size-3" />
					</button>
				</div>
			))}
			<button
				type="button"
				aria-label={t({ message: "New tab" })}
				onClick={() => openTab("new")}
				className="flex size-7 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-fill-hover"
			>
				<LuPlus className="size-3.5" />
			</button>
		</div>
	);
}
