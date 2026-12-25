import { Trans, useLingui } from "@lingui/react/macro";
import {
	attachmentDisplayName,
	parseAttachmentTags,
	readBookkeeping,
	transcriptItemKey,
	userMessageText,
} from "@organon/chat/core";
import type { AvailableCommand, UserMessage } from "@organon/chat/protocol";
import { AttachmentFileCard } from "@organon/chat-ui/AttachmentFileCard";
import { useChatPaneActions } from "@organon/chat-ui/ChatPaneActionsProvider";
import { CopyButton } from "@organon/chat-ui/CopyButton";
import { AttachmentImage } from "@organon/chat-ui/Transcript/components/AttachmentImage";
import { MessageTime } from "@organon/chat-ui/Transcript/components/MessageTime";
import { Message, MessageContent } from "@organon/ui/ai-elements/message";
import { Badge } from "@organon/ui/badge";
import { Button } from "@organon/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@organon/ui/tooltip";
import { cn } from "@organon/ui/utils";
import { Pencil } from "lucide-react";
import { useRef, useState } from "react";
import {
	type MessageSegment,
	splitByElements,
} from "../../../../utils/messageElements";
import { AttachmentPartImage } from "./components/AttachmentPartImage";
import { PastedTextBlock } from "./components/PastedTextBlock";
import { UserMessageEditor } from "./components/UserMessageEditor";
import { UserMessageText } from "./components/UserMessageText";
import { useFitsOneLine } from "./hooks/useFitsOneLine";
import { textElementsFromText } from "./utils/textElementsFromText";

function BookkeepingRow({ label }: { label: string }) {
	return (
		<div className="flex min-w-0 items-center py-1 font-sans text-foreground/50 text-sm">
			<span className="min-w-0 truncate first-letter:uppercase">{label}</span>
		</div>
	);
}

export type PendingPrompt = {
	failed: boolean;
	onRetry: () => void;
	onDiscard: () => void;
};

export function UserMessageRow({
	commands,
	harness,
	item,
	pending,
	sender,
}: {
	item: UserMessage;
	sender?: string | undefined;
	commands?: ReadonlyMap<string, AvailableCommand> | undefined;
	/** Which harness spelled this turn; its reader decides what is bookkeeping. */
	harness: string | undefined;
	pending?: PendingPrompt | undefined;
}) {
	const { t } = useLingui();
	const raw = userMessageText(item);
	const note = readBookkeeping(harness, raw);
	const { text, attachments, pastedTexts } = parseAttachmentTags(raw);
	const elements = item.content.find((part) => part.type === "text")?.elements;
	const segments: MessageSegment[] = splitByElements(
		text,
		elements?.length ? elements : textElementsFromText(text, commands),
	);
	const textRef = useRef<HTMLDivElement>(null);
	const oneLine = useFitsOneLine(textRef);
	const { editMessage, editableMessageIds } = useChatPaneActions();
	const [editing, setEditing] = useState(false);
	if (note && !pending) return <BookkeepingRow label={note.label} />;

	const images = attachments.filter((attachment) =>
		attachment.type.startsWith("image/"),
	);
	const parts = item.content.flatMap((content) =>
		content.type === "attachment" ? [content] : [],
	);
	const partKey = (part: (typeof parts)[number], index: number) =>
		part.fileId ?? part.attachmentId ?? `${part.name}-${index}`;
	const imageParts = parts.filter((part) => part.mimeType.startsWith("image/"));
	const files = [
		...attachments
			.filter((attachment) => !attachment.type.startsWith("image/"))
			.map((attachment) => ({
				key: attachment.path,
				name: attachmentDisplayName(attachment),
				mediaType: attachment.type,
			})),
		...parts
			.filter((part) => !part.mimeType.startsWith("image/"))
			.map((part, index) => ({
				key: partKey(part, index),
				name: part.name,
				mediaType: part.mimeType,
			})),
	];
	const copyable = (text.length > 0 || pastedTexts.length > 0) && !pending;
	const copyText = [text, ...pastedTexts].filter(Boolean).join("\n\n");
	const editable =
		copyable &&
		editMessage !== undefined &&
		editableMessageIds?.has(item.id) === true &&
		attachments.length === 0 &&
		pastedTexts.length === 0 &&
		files.length === 0 &&
		imageParts.length === 0;
	if (editing && editable) {
		return (
			<Message className="pt-1.5 pb-5 pl-10 chat-messages:pl-0" from="user">
				<UserMessageEditor
					initialText={text}
					onCancel={() => setEditing(false)}
					onSubmit={(edited) => {
						setEditing(false);
						editMessage(item.id, edited);
					}}
				/>
			</Message>
		);
	}
	return (
		<Message
			className={cn(
				"group/message pt-1.5 pl-10 chat-messages:pl-0",
				copyable ? "pb-0" : "pb-5",
			)}
			from="user"
		>
			{sender && (
				<span className="self-end font-sans text-foreground/45 text-xs chat-messages:self-start">
					{sender}
				</span>
			)}
			{(images.length > 0 || imageParts.length > 0) && (
				<div
					className={cn(
						"ml-auto flex max-w-[min(100%,36rem)] flex-wrap justify-end gap-2 transition-opacity chat-messages:ml-0 chat-messages:justify-start",
						pending && !pending.failed && "opacity-60",
					)}
				>
					{images.map((image) => (
						<AttachmentImage
							key={image.path}
							owner={transcriptItemKey(item)}
							name={attachmentDisplayName(image)}
							path={image.path}
							type={image.type}
						/>
					))}
					{imageParts.map((part, index) => (
						<AttachmentPartImage key={partKey(part, index)} part={part} />
					))}
				</div>
			)}
			{files.length > 0 && (
				<div
					className={cn(
						"ml-auto flex max-w-[min(100%,36rem)] flex-wrap justify-end gap-2 transition-opacity chat-messages:ml-0 chat-messages:justify-start",
						pending && !pending.failed && "opacity-60",
					)}
				>
					{files.map((file) => (
						<AttachmentFileCard
							className="w-auto min-w-40 max-w-72"
							key={file.key}
							name={file.name}
							mediaType={file.mediaType}
						/>
					))}
				</div>
			)}
			{pastedTexts.length > 0 && (
				<div
					className={cn(
						"ml-auto flex w-full flex-col items-end gap-1.5 transition-opacity chat-messages:ml-0 chat-messages:items-start",
						pending && !pending.failed && "opacity-60",
					)}
				>
					{pastedTexts.map((pasted, index) => (
						// biome-ignore lint/suspicious/noArrayIndexKey: pastes have no identity beyond their order
						<PastedTextBlock key={index} text={pasted} />
					))}
				</div>
			)}
			{text && (
				<MessageContent
					className={cn(
						"max-w-[min(100%,36rem)] font-sans transition-opacity group-[.is-user]:bg-foreground/10 group-[.is-user]:px-3 group-[.is-user]:py-2",
						// The VS Code look: a bordered block across the column.
						"chat-messages:max-w-full chat-messages:group-[.is-user]:ml-0 chat-messages:group-[.is-user]:w-full chat-messages:group-[.is-user]:rounded-md chat-messages:group-[.is-user]:border chat-messages:group-[.is-user]:border-border chat-messages:group-[.is-user]:bg-muted/40",
						oneLine
							? "group-[.is-user]:rounded-full"
							: "group-[.is-user]:rounded-xl",
						pending && !pending.failed && "opacity-60",
					)}
				>
					<div
						className="break-words text-sm"
						data-find-item={item.id}
						ref={textRef}
					>
						<UserMessageText commands={commands} segments={segments} />
					</div>
				</MessageContent>
			)}
			{copyable && (
				<div className="-mt-1.5 flex items-center justify-end gap-2 text-muted-foreground/60 opacity-0 transition-opacity focus-within:opacity-100 group-hover/message:opacity-100 chat-messages:mt-0 chat-messages:justify-start">
					<MessageTime atMs={item.startedAtMs} />
					<Tooltip>
						<TooltipTrigger asChild>
							<span>
								<CopyButton
									label={t({ message: "Copy message" })}
									text={copyText}
								/>
							</span>
						</TooltipTrigger>
						<TooltipContent>
							<Trans>Copy message</Trans>
						</TooltipContent>
					</Tooltip>
					{editable && (
						<Tooltip>
							<TooltipTrigger asChild>
								<button
									aria-label={t({ message: "Edit message" })}
									className="rounded p-1 text-muted-foreground/60 transition-colors hover:bg-secondary hover:text-foreground"
									onClick={() => setEditing(true)}
									type="button"
								>
									<Pencil className="size-3.5" />
								</button>
							</TooltipTrigger>
							<TooltipContent>
								<Trans>Edit message</Trans>
							</TooltipContent>
						</Tooltip>
					)}
				</div>
			)}
			{pending?.failed && (
				<div className="flex items-center gap-2 self-end chat-messages:self-start">
					<Badge variant="destructive">
						<Trans>Failed to send</Trans>
					</Badge>
					<Button onClick={pending.onRetry} size="sm" variant="ghost">
						<Trans>Retry</Trans>
					</Button>
					<Button onClick={pending.onDiscard} size="sm" variant="ghost">
						<Trans>Discard</Trans>
					</Button>
				</div>
			)}
		</Message>
	);
}
