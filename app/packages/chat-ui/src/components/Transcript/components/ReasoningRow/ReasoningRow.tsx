import { useLingui } from "@lingui/react/macro";
import type { Reasoning as ReasoningItem } from "@organon/chat/protocol";
import { MarkdownView } from "@organon/chat-ui/MarkdownView";
import { thoughtSummary } from "@organon/chat-ui/Transcript/components/ReasoningRow/utils/thoughtSummary";
import { Shimmer } from "@organon/ui/ai-elements/shimmer";
import {
	Collapsible,
	CollapsibleContent,
	CollapsibleTrigger,
} from "@organon/ui/collapsible";
import { cn } from "@organon/ui/utils";
import { ChevronRight } from "lucide-react";
import { useMemo, useState } from "react";

const THINKING_SWEEP_SECONDS = 1.6;

/**
 * One quiet line: "Thinking..." until the thought has words, then its first
 * paragraph, breathing while it streams. The whole thought opens beneath it
 * on request and stays how the reader left it.
 */
export function ReasoningRow({
	item,
	text,
}: {
	item: ReasoningItem;
	text: string;
}) {
	const { t } = useLingui();
	const [open, setOpen] = useState(false);
	const streaming = item.completedAtMs === undefined;
	const summary = useMemo(() => thoughtSummary(text), [text]);

	if (!summary && streaming) {
		return (
			<div className="py-1 font-sans text-sm">
				<Shimmer duration={THINKING_SWEEP_SECONDS} variant="text">
					{t({ message: "Thinking..." })}
				</Shimmer>
			</div>
		);
	}
	if (!text.trim()) return null;

	return (
		<Collapsible onOpenChange={setOpen} open={open}>
			<CollapsibleTrigger className="group flex w-full min-w-0 items-center py-1 text-left font-sans text-sm chat-messages:gap-1">
				<ChevronRight
					aria-hidden
					className="hidden size-3.5 shrink-0 text-foreground/40 transition-transform group-data-[state=open]:rotate-90 chat-messages:block"
				/>
				<span
					className={cn(
						"min-w-0 flex-1 truncate text-foreground/50 transition-colors duration-200 group-hover:text-foreground/75",
						streaming && "animate-thinking-pulse motion-reduce:animate-none",
					)}
					data-find-item={summary ? item.id : undefined}
				>
					{summary || t({ message: "Thought for a few seconds" })}
				</span>
			</CollapsibleTrigger>
			<CollapsibleContent className="pb-2">
				<MarkdownView
					className="text-foreground/50 [&_em]:text-foreground/60 [&_strong]:text-foreground/60"
					text={text}
				/>
			</CollapsibleContent>
		</Collapsible>
	);
}
