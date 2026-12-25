import type { WebsitePreviewLoad } from "@organon/chat-ui/WebsiteHoverCard/components/WebsitePreviewCard";
import { useIsDarkTheme } from "renderer/assets/app-icons/preset-icons";
import { getPluginIconUrl } from "renderer/components/PluginIcon";
import { cloudTrpc } from "renderer/lib/cloud-trpc";

const FRESH_FOR_MS = 60_000;

/** A Slack message or profile, read with the viewer's own Slack connection. */
export function useSlackLinkPreview(
	url: string,
	{ enabled }: { enabled: boolean },
): WebsitePreviewLoad {
	const isDark = useIsDarkTheme();
	const query = cloudTrpc.plugins.slackLinkPreview.useQuery(
		{ url },
		{ enabled, staleTime: FRESH_FOR_MS, retry: false },
	);
	const data = query.data;
	if (data?.status === "ready") {
		return {
			status: "ready",
			preview: {
				title: data.title,
				description: data.description,
				iconDataUrl: getPluginIconUrl("slack", isDark) ?? null,
				image: null,
			},
		};
	}
	return data || query.isError
		? { status: "unavailable" }
		: { status: "loading" };
}
