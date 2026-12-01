import { DEFAULT_BROWSER_URL } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/BrowserPane/constants";
import { LinkPage } from "renderer/routes/_authenticated/components/LinkPage/LinkPage";
import {
	type LaptopTab,
	useLaptopPanelStore,
} from "renderer/stores/laptop-panel";

export function LaptopBrowser({ tab }: { tab: LaptopTab }) {
	const update = useLaptopPanelStore((state) => state.update);
	return (
		<LinkPage
			url={tab.url ?? DEFAULT_BROWSER_URL}
			editable
			onTitle={(title, url) => update(tab.id, { title, url })}
		/>
	);
}
