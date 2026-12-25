import { useLingui } from "@lingui/react/macro";
import { useTimeline } from "@organon/chat/react";
import { MessageScroller } from "@organon/chat-ui/MessageScroller";
import { Transcript } from "@organon/chat-ui/Transcript";
import { useChildrenByParent } from "@organon/chat-ui/Transcript/hooks/useChildrenByParent";
import { NestedItemsProvider } from "@organon/chat-ui/Transcript/providers/NestedItemsProvider";
import { useMemo } from "react";
import {
	type SubagentTranscriptEntry,
	subagentTranscriptSnapshot,
} from "../../utils/subagentTranscriptSnapshot";

const ignore = () => {};
const noOlder = async () => false;

/** A subagent's transcript drawn read-only by the chat's own transcript. */
export function SubagentTimeline({
	subagentId,
	entries,
	running,
}: {
	subagentId: string;
	entries: readonly SubagentTranscriptEntry[];
	running: boolean;
}) {
	const { t } = useLingui();
	const resultTitle = t({ message: "Output" });
	const snapshot = useMemo(
		() => subagentTranscriptSnapshot(entries, { running, resultTitle }),
		[entries, running, resultTitle],
	);
	const timeline = useTimeline(snapshot, { nestChildItems: true });
	const childrenByParent = useChildrenByParent(snapshot);
	const nestedItems = useMemo(
		() => ({
			snapshot,
			childrenByParent,
			requestItemBodies: ignore,
			respondToApproval: ignore,
			openSubagent: ignore,
		}),
		[snapshot, childrenByParent],
	);
	return (
		<MessageScroller.Provider
			autoScroll
			defaultScrollPosition="end"
			scrollEdgeThreshold={24}
			scrollPreviousItemPeek={0}
		>
			<div
				className="@container relative flex min-h-0 flex-1"
				data-subagent-timeline={subagentId}
			>
				<NestedItemsProvider value={nestedItems}>
					<Transcript
						approvals={[]}
						groups={timeline}
						hasOlder={false}
						onDiscardPrompt={ignore}
						onLoadOlder={noOlder}
						onRequestItemBodies={ignore}
						onRespond={ignore}
						onRetryPrompt={ignore}
						outbox={[]}
						sessionId={subagentId}
						snapshot={snapshot}
					/>
				</NestedItemsProvider>
			</div>
		</MessageScroller.Provider>
	);
}
