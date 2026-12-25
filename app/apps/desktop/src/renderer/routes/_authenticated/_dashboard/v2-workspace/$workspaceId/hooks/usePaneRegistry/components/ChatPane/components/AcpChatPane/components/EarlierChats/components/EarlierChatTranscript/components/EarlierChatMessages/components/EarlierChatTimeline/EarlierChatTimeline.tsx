import type { SessionSnapshot } from "@organon/chat/core";
import { useTimeline } from "@organon/chat/react";
import { MessageScroller } from "@organon/chat-ui/MessageScroller";
import { Transcript } from "@organon/chat-ui/Transcript";
import { useChildrenByParent } from "@organon/chat-ui/Transcript/hooks/useChildrenByParent";
import { NestedItemsProvider } from "@organon/chat-ui/Transcript/providers/NestedItemsProvider";
import { useMemo } from "react";

const ignore = () => {};
const noOlder = async () => false;

/**
 * An earlier chat drawn read-only by the chat pane's own transcript, in a short box of
 * its own above the live chat.
 */
export function EarlierChatTimeline({
	chatId,
	snapshot,
	requestItemBodies,
}: {
	chatId: string;
	snapshot: SessionSnapshot;
	requestItemBodies: (itemIds: readonly string[]) => void;
}) {
	const timeline = useTimeline(snapshot, { nestChildItems: true });
	const childrenByParent = useChildrenByParent(snapshot);
	const nestedItems = useMemo(
		() => ({
			snapshot,
			childrenByParent,
			requestItemBodies,
			respondToApproval: ignore,
			openSubagent: ignore,
		}),
		[snapshot, childrenByParent, requestItemBodies],
	);
	return (
		<MessageScroller.Provider
			autoScroll
			defaultScrollPosition="end"
			scrollEdgeThreshold={24}
			scrollPreviousItemPeek={0}
		>
			<div
				className="@container relative flex max-h-72 min-h-0 flex-col overflow-hidden rounded-md border border-border"
				data-earlier-chat-timeline={chatId}
			>
				<NestedItemsProvider value={nestedItems}>
					<Transcript
						approvals={[]}
						groups={timeline}
						hasOlder={false}
						// The live chat below owns ⌘F.
						isActive={false}
						onDiscardPrompt={ignore}
						onLoadOlder={noOlder}
						onRequestItemBodies={requestItemBodies}
						onRespond={ignore}
						onRetryPrompt={ignore}
						outbox={[]}
						sessionId={chatId}
						snapshot={snapshot}
					/>
				</NestedItemsProvider>
			</div>
		</MessageScroller.Provider>
	);
}
