import type { AgentMessage } from "@organon/chat/protocol";
import { isImageAttachment } from "@organon/chat/protocol";
import { MarkdownView } from "@organon/chat-ui/MarkdownView";
import type { ChatForkTarget } from "../../../../types";
import { AttachmentRail } from "@organon/chat-ui/Transcript/components/AttachmentRail";
import { ReplyFooter } from "../ReplyFooter";
import { useBlockFading } from "./hooks/useBlockFading";
import { usePacedText } from "./hooks/usePacedText";

export function AgentMessageRow({
	canForkToWorktree = true,
	lastReply,
	item,
	onFork,
	text,
}: {
	item: AgentMessage;
	text: string;
	/** Absent when this agent cannot branch its own session. */
	onFork?: ((target: ChatForkTarget) => void) | undefined;
	/** False when there is no project to cut a worktree from. */
	canForkToWorktree?: boolean;
	lastReply: boolean;
}) {
	const streaming = item.completedAtMs === undefined;
	const paced = usePacedText(text, streaming);
	const fading = useBlockFading(streaming || paced.revealing);

	const images = (item.attachments ?? [])
		.filter(isImageAttachment)
		.map((image) => ({ owner: item.id, image }));

	return (
		// Actions stay out of the way until the message is pointed at, and stay
		// reachable by keyboard regardless.
		<div className="group/message flex flex-col gap-1">
			<MarkdownView
				className="text-foreground"
				fading={fading}
				findItemId={item.id}
				text={paced.text}
			/>
			{images.length > 0 && <AttachmentRail className="mt-1" images={images} />}
			{lastReply && !streaming && (
				<ReplyFooter
					canForkToWorktree={canForkToWorktree}
					className="group-hover/message:opacity-100"
					item={item}
					onFork={onFork}
					text={text}
				/>
			)}
		</div>
	);
}
