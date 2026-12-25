import { msg } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import type {
	ApprovalRequest,
	Decision,
	Item,
	ToolCall,
} from "@organon/chat/protocol";
import { MarkdownView } from "@organon/chat-ui/MarkdownView";
import { isUnrestrictedMode } from "@organon/chat-ui/utils/isUnrestrictedMode";
import { i18n } from "@organon/i18n";
import { Badge } from "@organon/ui/badge";
import { Button } from "@organon/ui/button";
import { cn } from "@organon/ui/utils";
import { ShieldQuestion, SquareTerminal } from "lucide-react";
import { useChatHost } from "../../../ChatHost";
import { useSessionMode } from "../../providers/SessionModeProvider";
import { ToolContentList } from "../ToolContentList";
import { ApprovalReason } from "./components/ApprovalReason";
import { AskerLabel } from "./components/AskerLabel";
import { OptionButtons } from "./components/OptionButtons";
import { QuestionForm } from "./components/QuestionForm";
import type { ApprovalOption } from "./utils/optionRole";

const DECISION_ANSWERED = msg({
	message: "Answered",
});

function decisionLabel(
	decision: Decision | undefined,
	options: readonly ApprovalOption[],
): string {
	if (!decision) return i18n._(DECISION_ANSWERED);
	switch (decision.type) {
		case "accept":
			return i18n._(msg({ message: "Allowed" }));
		case "accept_for_session":
			return i18n._(
				msg({
					message: "Allowed for session",
				}),
			);
		case "decline":
			return i18n._(msg({ message: "Denied" }));
		case "cancel":
			return i18n._(msg({ message: "Canceled" }));
		case "option":
			return (
				options.find((option) => option.optionId === decision.optionId)
					?.label ?? decision.optionId
			);
		default:
			return i18n._(DECISION_ANSWERED);
	}
}

/** What a call such as a plan asks to approve, which only the call itself carries. */
function askedText(target: Item | undefined): string {
	if (target?.kind !== "tool_call") return "";
	const call = target as ToolCall;
	if (call.toolKind !== "other") return "";
	return call.content
		.flatMap((content) => (content.type === "text" ? [content.text] : []))
		.join("\n\n")
		.trim();
}

export function ApprovalRow({
	afterTarget = false,
	asker,
	item,
	onRespond,
	target,
}: {
	afterTarget?: boolean;
	asker?: string | undefined;
	item: ApprovalRequest;
	onRespond: (approvalId: string, decision: Decision) => void;
	target?: Item | undefined;
}) {
	const pending = item.status === "pending";
	const unrestricted = isUnrestrictedMode(useSessionMode());
	const line = useChatHost().useChatLook("tools");
	const options = item.options ?? [];
	const command =
		target?.kind === "tool_call" && (target as ToolCall).toolKind === "execute";
	const asked = pending && !item.detail ? askedText(target) : "";
	const Icon = command ? SquareTerminal : ShieldQuestion;
	const buttons =
		pending &&
		(options.length > 0 ? (
			<OptionButtons item={{ ...item, options }} onRespond={onRespond} />
		) : (
			<div className="flex items-center justify-end gap-2 chat-tools:flex-wrap">
				<Button
					onClick={() => onRespond(item.id, { type: "decline" })}
					size="sm"
					variant="outline"
				>
					<Trans>Deny</Trans>
				</Button>
				<Button
					onClick={() => onRespond(item.id, { type: "accept_for_session" })}
					size="sm"
					variant="outline"
				>
					<Trans>Allow for session</Trans>
				</Button>
				<Button
					onClick={() => onRespond(item.id, { type: "accept" })}
					size="sm"
				>
					<Trans>Allow</Trans>
				</Button>
			</div>
		));
	const outcome =
		item.status === "stale"
			? i18n._(msg({ message: "Expired" }))
			: item.status === "answered"
				? decisionLabel(item.decision, options)
				: null;
	const card = item.form ? (
		<QuestionForm form={item.form} item={item} onRespond={onRespond} />
	) : (
		<div
			className={cn(
				"flex flex-col gap-2.5",
				line
					? pending
						? "gap-2 rounded-md border border-warning/30 bg-warning/[0.04] px-2 py-1.5"
						: "py-1"
					: pending
						? "rounded-xl border border-warning/30 bg-warning/[0.04] p-3"
						: afterTarget
							? "px-1 py-0.5"
							: "rounded-xl border border-border/60 bg-muted/20 px-3 py-2",
			)}
		>
			<div
				className={cn(
					"flex min-w-0 items-center text-sm",
					line ? "gap-1.5" : "gap-2",
					line && !pending && "font-sans text-foreground/50",
				)}
			>
				<Icon
					className={cn(
						"shrink-0",
						line ? "size-3.5" : "size-4",
						pending ? "text-warning" : "text-muted-foreground",
					)}
				/>
				{pending ? (
					<span className="font-medium">
						{command ? (
							<Trans>Run this command?</Trans>
						) : (
							<Trans>Allow this action?</Trans>
						)}
					</span>
				) : (
					!afterTarget && (
						<span className="min-w-0 flex-1 truncate text-muted-foreground">
							{item.title}
						</span>
					)
				)}
				{line && pending && <div className="ml-auto min-w-0">{buttons}</div>}
				{line && outcome && (
					<span
						className={cn(
							"min-w-0 shrink truncate font-mono text-[11px] lowercase",
							!afterTarget && "ml-auto",
						)}
						title={outcome}
					>
						{outcome}
					</span>
				)}
				{!line && item.status === "stale" && (
					<Badge className={cn(!afterTarget && "ml-auto")} variant="outline">
						<Trans>Expired</Trans>
					</Badge>
				)}
				{!line && item.status === "answered" && (
					<Badge
						className={cn(
							"min-w-0 max-w-[50%] shrink",
							!afterTarget && "ml-auto",
						)}
						title={decisionLabel(item.decision, options)}
						variant="secondary"
					>
						<span className="min-w-0 truncate">
							{decisionLabel(item.decision, options)}
						</span>
					</Badge>
				)}
			</div>
			{pending &&
				(command ? (
					<pre className="max-h-48 overflow-auto whitespace-pre-wrap break-words rounded-lg bg-background/70 px-3 py-2 font-mono text-[12.5px] leading-relaxed">
						{item.title}
					</pre>
				) : (
					<p className="text-muted-foreground text-sm">{item.title}</p>
				))}
			{asked && (
				<div className="max-h-96 overflow-auto rounded-lg bg-background/70 px-3 py-2">
					<MarkdownView text={asked} />
				</div>
			)}
			{pending && (item.reason || unrestricted) && (
				<ApprovalReason reason={item.reason} unrestricted={unrestricted} />
			)}
			{pending && item.detail && (
				<ToolContentList itemId={item.id} items={item.detail} />
			)}
			{!line && buttons}
		</div>
	);
	if (!asker) return card;
	return (
		<div className="flex flex-col gap-1">
			<AskerLabel name={asker} />
			{card}
		</div>
	);
}
