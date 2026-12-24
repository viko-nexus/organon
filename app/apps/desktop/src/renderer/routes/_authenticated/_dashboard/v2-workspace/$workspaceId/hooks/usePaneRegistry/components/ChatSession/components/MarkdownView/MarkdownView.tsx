import {
	ChatMarkdown,
	chatMarkdownFirstBlock,
} from "@organon/chat-ui/ChatMarkdown";
import { cn } from "@organon/ui/utils";
import { memo, type ReactNode, useMemo } from "react";
import { CHAT_MARKDOWN_COMPONENTS, CHAT_REMARK_PLUGINS } from "../../constants";
import { CODE_CARD_CLASSNAME } from "../ChatCodeBlock";
import { planMarkdown } from "./utils/planMarkdown";

const MarkdownBlock = memo(function MarkdownBlock({
	block,
	first,
}: {
	block: string;
	first: boolean;
}) {
	return (
		<ChatMarkdown
			className={first ? chatMarkdownFirstBlock : undefined}
			components={CHAT_MARKDOWN_COMPONENTS}
			remarkPlugins={CHAT_REMARK_PLUGINS}
		>
			{block}
		</ChatMarkdown>
	);
});

export function MarkdownView({
	className,
	fading = false,
	findItemId,
	text,
}: {
	text: string;
	className?: string;
	fading?: boolean;
	/** The item whose text this is, for the find bar to highlight within. */
	findItemId?: string;
}) {
	const plan = useMemo(() => planMarkdown(text), [text]);
	const tailKey = `${plan.stable.reduce((sum, entry) => sum + entry.block.length, 0)}`;
	const blocks: ReactNode[] = [];
	plan.stable.forEach((entry, index) => {
		blocks.push(
			<MarkdownBlock block={entry.block} first={index === 0} key={entry.key} />,
		);
	});
	if (plan.tail !== null) {
		blocks.push(
			plan.tailFenceOpen ? (
				<pre
					className={cn(
						"overflow-x-auto whitespace-pre px-3 py-2 font-mono text-xs",
						CODE_CARD_CLASSNAME,
					)}
					key={`fence:${tailKey}`}
				>
					{plan.tail}
				</pre>
			) : (
				// Keyed like the stable block it becomes, so a finished paragraph keeps its words.
				<MarkdownBlock
					block={plan.tail}
					first={plan.stable.length === 0}
					key={tailKey}
				/>
			),
		);
	}
	return (
		<div
			className={cn(
				"flex min-w-0 flex-col gap-4 font-sans text-sm leading-6 [&>:empty]:hidden",
				fading && "[&>*]:animate-block-fade motion-reduce:[&>*]:animate-none",
				className,
			)}
			data-find-item={findItemId}
		>
			{blocks}
		</div>
	);
}
