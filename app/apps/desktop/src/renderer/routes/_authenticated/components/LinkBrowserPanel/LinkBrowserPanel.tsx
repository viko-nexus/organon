import { useLingui } from "@lingui/react/macro";
import { LuX } from "react-icons/lu";
import { ResizablePanel } from "renderer/screens/main/components/ResizablePanel";
import {
	LINK_PANEL_WIDTH,
	useLinkBrowserStore,
} from "renderer/stores/link-browser";
import { LinkIconButton, LinkPage } from "../LinkPage/LinkPage";

/** A web page opened from Mail or Messages, beside the page, in Organon. */
export function LinkBrowserPanel() {
	const { t } = useLingui();
	const url = useLinkBrowserStore((state) => state.url);
	const requestId = useLinkBrowserStore((state) => state.requestId);
	const width = useLinkBrowserStore((state) => state.width);
	const setWidth = useLinkBrowserStore((state) => state.setWidth);
	const close = useLinkBrowserStore((state) => state.close);
	if (!url) return null;
	return (
		<ResizablePanel
			width={width}
			onWidthChange={setWidth}
			minWidth={LINK_PANEL_WIDTH.min}
			maxWidth={LINK_PANEL_WIDTH.max}
			handleSide="left"
			onDoubleClickHandle={() => setWidth(LINK_PANEL_WIDTH.default)}
			className="border-l border-border"
		>
			<LinkPage
				url={url}
				requestId={requestId}
				trailing={
					<LinkIconButton label={t({ message: "Close" })} onClick={close}>
						<LuX className="size-3.5" />
					</LinkIconButton>
				}
			/>
		</ResizablePanel>
	);
}
