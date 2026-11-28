import { useLingui } from "@lingui/react/macro";
import { BsTerminalPlus } from "react-icons/bs";
import { LuFolder } from "react-icons/lu";
import { TbWorld } from "react-icons/tb";
import { useDefaultBrowserUrl } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/useDefaultBrowserUrl";
import { EmptyTabActionButton } from "renderer/screens/main/components/WorkspaceView/ContentView/TabsContent/components/EmptyTabActionButton";
import { useLaptopPanelStore } from "renderer/stores/laptop-panel";

export function LaptopNewTab({ tabId }: { tabId: string }) {
	const { t } = useLingui();
	const choose = useLaptopPanelStore((state) => state.choose);
	const homepage = useDefaultBrowserUrl();
	const options = [
		{
			label: t({ message: "Browser" }),
			icon: TbWorld,
			open: () => choose(tabId, "browser", { url: homepage }),
		},
		{
			label: t({ message: "Files" }),
			icon: LuFolder,
			open: () => choose(tabId, "files"),
		},
		{
			label: t({ message: "Terminal" }),
			icon: BsTerminalPlus,
			open: () => choose(tabId, "terminal"),
		},
	];
	return (
		<div className="mx-auto w-full max-w-sm space-y-1 p-4">
			{options.map((option) => (
				<EmptyTabActionButton
					key={option.label}
					label={option.label}
					icon={option.icon}
					display={[]}
					className="bg-muted/40 hover:bg-accent/60"
					onClick={option.open}
				/>
			))}
		</div>
	);
}
