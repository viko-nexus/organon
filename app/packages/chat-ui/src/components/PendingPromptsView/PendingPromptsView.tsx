import type { UserContent, UserMessage } from "@organon/chat/protocol";
import { UserMessageRow } from "@organon/chat-ui/Transcript/components/UserMessageRow";
import {
	CHAT_COLUMN_CLASSNAME,
	CHAT_SCROLLER_GUTTER_CLASSNAME,
} from "@organon/chat-ui/utils/chatColumnClasses";
import { cn } from "@organon/ui/utils";
import { useMemo } from "react";

const NOTHING = () => {};
const DELIVERING = { failed: false, onRetry: NOTHING, onDiscard: NOTHING };

export function PendingPromptsView({
	prompts,
}: {
	prompts: readonly UserContent[][];
}) {
	const items = useMemo(
		() =>
			prompts.map(
				(content, index): UserMessage => ({
					id: `pending-prompt-${index}`,
					kind: "user_message",
					startedAtMs: 0,
					content,
				}),
			),
		[prompts],
	);
	return (
		<div
			className={cn(
				"min-h-0 flex-1 overflow-y-auto [scrollbar-gutter:stable_both-edges]",
				CHAT_SCROLLER_GUTTER_CLASSNAME,
			)}
		>
			<div className={cn(CHAT_COLUMN_CLASSNAME, "flex flex-col pt-4 pb-8")}>
				{items.map((item) => (
					<div className="px-4 pb-1" key={item.id}>
						<UserMessageRow
							harness={undefined}
							item={item}
							pending={DELIVERING}
						/>
					</div>
				))}
			</div>
		</div>
	);
}
