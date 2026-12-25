import type { AvailableCommand, Decision, Item } from "@organon/chat/protocol";
import { isKnownItem } from "@organon/chat/protocol";
import { AgentMessageRow } from "@organon/chat-ui/Transcript/components/AgentMessageRow";
import { ApprovalRow } from "@organon/chat-ui/Transcript/components/ApprovalRow";
import { NestedToolCallRow } from "@organon/chat-ui/Transcript/components/NestedToolCallRow";
import { NoticeRow } from "@organon/chat-ui/Transcript/components/NoticeRow";
import { PlanRow } from "@organon/chat-ui/Transcript/components/PlanRow";
import { ReasoningRow } from "@organon/chat-ui/Transcript/components/ReasoningRow";
import { ToolCallRow } from "@organon/chat-ui/Transcript/components/ToolCallRow";
import { UnknownItemRow } from "@organon/chat-ui/Transcript/components/UnknownItemRow";
import {
	type PendingPrompt,
	UserMessageRow,
} from "@organon/chat-ui/Transcript/components/UserMessageRow";
import { rowKindForItem } from "@organon/chat-ui/Transcript/utils/rowKind";
import {
	isNestedTool,
	subagentLines,
} from "@organon/chat-ui/Transcript/utils/subagentLines";
import { memo } from "react";
import type { ChatForkTarget } from "../../../../../../types";
import { RailStep } from "../RailStep";

export type ItemRowProps = {
	item: Item;
	childItems?: readonly Item[] | undefined;
	approvalTarget?: Item | undefined;
	asker?: string | undefined;
	afterTarget?: boolean;
	text: string;
	harness: string | undefined;
	commands?: ReadonlyMap<string, AvailableCommand> | undefined;
	pending?: PendingPrompt | undefined;
	onRespond: (approvalId: string, decision: Decision) => void;
	onFork?: ((target: ChatForkTarget) => void) | undefined;
	canForkToWorktree?: boolean;
	lastReply?: boolean;
};

export const ItemRow = memo(function ItemRow({
	afterTarget = false,
	approvalTarget,
	asker,
	canForkToWorktree,
	childItems,
	commands,
	lastReply = false,
	harness,
	item,
	onFork,
	onRespond,
	pending,
	text,
}: ItemRowProps) {
	if (rowKindForItem(item) === "unknown" || !isKnownItem(item)) {
		return <UnknownItemRow item={item} />;
	}
	switch (item.kind) {
		case "user_message":
			return (
				<UserMessageRow
					commands={commands}
					harness={harness}
					item={item}
					pending={pending}
				/>
			);
		case "agent_message":
			return (
				<AgentMessageRow
					canForkToWorktree={canForkToWorktree}
					lastReply={lastReply}
					item={item}
					onFork={onFork}
					text={text}
				/>
			);
		case "reasoning":
			return <ReasoningRow item={item} text={text} />;
		case "tool_call":
			if (subagentLines(item, childItems)) {
				return <NestedToolCallRow item={item} />;
			}
			return (
				<RailStep>
					{isNestedTool(item, childItems) ? (
						<NestedToolCallRow item={item} />
					) : (
						<ToolCallRow item={item} />
					)}
				</RailStep>
			);
		case "plan":
			return <PlanRow item={item} />;
		case "approval_request":
			return (
				<ApprovalRow
					afterTarget={afterTarget}
					asker={asker}
					item={item}
					onRespond={onRespond}
					target={approvalTarget}
				/>
			);
		case "notice":
			return <NoticeRow item={item} />;
	}
});
