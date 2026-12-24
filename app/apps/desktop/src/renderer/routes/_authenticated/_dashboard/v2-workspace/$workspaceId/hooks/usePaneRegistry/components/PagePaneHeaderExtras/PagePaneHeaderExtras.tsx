import { CommentModeButton, PageShareButton } from "@organon/ui/page-comments";
import { PagePresenceStack } from "@organon/ui/presence";
import { usePageHeaderData } from "renderer/routes/_authenticated/_dashboard/hooks/usePageHeaderData";
import type { PagePaneData } from "../../../../types";
import { usePagePaneUi } from "../../hooks/usePagePaneUi";

interface PagePaneHeaderExtrasProps {
	data: PagePaneData;
	paneId: string;
}

export function PagePaneHeaderExtras({
	data,
	paneId,
}: PagePaneHeaderExtrasProps) {
	const {
		page,
		versions,
		threads,
		currentUserId,
		onSetVisibility,
		onSetSharedVersion,
		sharing,
		canComment,
	} = usePageHeaderData(data);
	const { commentsEnabled, setCommentsEnabled, shareOpen, setShareOpen } =
		usePagePaneUi(paneId);

	const editable =
		page?.canEdit ??
		(currentUserId !== undefined && currentUserId === page?.createdByUserId);

	return (
		<>
			<PagePresenceStack pageId={page?.id} viewerId={currentUserId} />
			{canComment ? (
				<CommentModeButton
					compact
					enabled={commentsEnabled}
					openCount={threads.filter((thread) => !thread.resolved).length}
					onToggle={() => setCommentsEnabled(!commentsEnabled)}
				/>
			) : null}
			{page ? (
				<PageShareButton
					compact
					labelClassName="hidden @min-[360px]/pane-header:inline"
					page={page}
					versions={versions}
					editable={editable}
					open={shareOpen}
					onOpenChange={setShareOpen}
					onSetVisibility={onSetVisibility}
					onSetSharedVersion={onSetSharedVersion}
					currentUserId={currentUserId}
					sharing={sharing}
				/>
			) : null}
		</>
	);
}
