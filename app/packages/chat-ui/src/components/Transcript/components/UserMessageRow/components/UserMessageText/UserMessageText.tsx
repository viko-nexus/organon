import { useLingui } from "@lingui/react/macro";
import type { AvailableCommand } from "@organon/chat/protocol";
import { ChatLink } from "@organon/chat-ui/ChatLink";
import {
	ChatMarkdown,
	chatMarkdownFirstBlock,
	type RendererProps,
} from "@organon/chat-ui/ChatMarkdown";
import type { ComposerChip } from "@organon/chat-ui/PromptInput";
import { type ComponentProps, type ReactNode, useMemo } from "react";
import { commandChip } from "../../../../../../utils/commandChip";
import { fileMentionChip } from "../../../../../../utils/fileMentionChip";
import { linkChip } from "../../../../../../utils/linkChip";
import { linkedContextData } from "../../../../../../utils/linkedContext";
import type { MessageSegment } from "../../../../../../utils/messageElements";
import { type ChatHost, useChatHost } from "../../../../../ChatHost";
import {
	CHAT_MARKDOWN_COMPONENTS,
	CHAT_REMARK_PLUGINS,
} from "../../../../../MarkdownView";
import { MessageChip } from "./components/MessageChip";
import { remarkLineBreaks } from "./utils/remarkLineBreaks";
import { remarkTypedMarkers } from "./utils/remarkTypedMarkers";

const CHIP_HREF = "#organon-message-chip-";
const REMARK_PLUGINS = [
	...CHAT_REMARK_PLUGINS,
	remarkTypedMarkers,
	remarkLineBreaks,
];

function segmentChip(
	segment: MessageSegment,
	commands: ReadonlyMap<string, AvailableCommand> | undefined,
	isDark: boolean,
	host: ChatHost,
): ComposerChip | null {
	const { element, text } = segment;
	if (!element) return null;
	const linked = linkedContextData(element.data);
	if (linked) return host.linkedContextChip(linked, isDark);
	if (element.elementKind === "slash_command") {
		const name = text.replace(/^\//, "");
		return {
			...commandChip(name, commands?.get(name)?.description),
			serialized: text,
		};
	}
	if (element.elementKind === "file_mention") {
		return fileMentionChip(text, element.label, host);
	}
	return {
		label: element.label ?? text.split("/").pop() ?? text,
		serialized: text,
	};
}

function plainText(children: ReactNode): string | null {
	if (typeof children === "string") return children;
	if (Array.isArray(children) && children.every((c) => typeof c === "string"))
		return children.join("");
	return null;
}

export function UserMessageText({
	commands,
	segments,
}: {
	segments: readonly MessageSegment[];
	commands?: ReadonlyMap<string, AvailableCommand> | undefined;
}) {
	const { t } = useLingui();
	const host = useChatHost();
	const isDark = host.useIsDarkTheme();
	const chatLabel = t({ message: "Chat" });
	const chips = useMemo(
		() =>
			segments.map((segment) => segmentChip(segment, commands, isDark, host)),
		[segments, commands, isDark, host],
	);
	const markdown = segments
		.map((segment, index) => {
			const chip = chips[index];
			if (!chip) return segment.text;
			return `[${chip.label.replace(/[\\[\]]/g, "\\$&")}](${CHIP_HREF}${index})`;
		})
		.join("");
	const components = useMemo(
		() => ({
			...CHAT_MARKDOWN_COMPONENTS,
			a: function UserMessageLink(props: RendererProps & ComponentProps<"a">) {
				const { href, children } = props;
				if (href?.startsWith(CHIP_HREF)) {
					const index = Number(href.slice(CHIP_HREF.length));
					const chip = chips[index];
					const source = segments[index]?.text;
					if (chip) {
						return (
							<span
								data-source-text={chip.label === source ? undefined : source}
							>
								<MessageChip chip={chip} />
							</span>
						);
					}
				}
				if (href && plainText(children) === href) {
					const chip = linkChip(
						href,
						{ webUrl: host.webUrl, isDark, chatLabel },
						host,
					);
					if (chip) {
						return (
							<span data-source-text={chip.label === href ? undefined : href}>
								<MessageChip chip={chip} link={href} />
							</span>
						);
					}
				}
				return <ChatLink {...props} />;
			},
		}),
		[chips, segments, isDark, chatLabel, host],
	);
	return (
		<ChatMarkdown
			className={chatMarkdownFirstBlock}
			complete
			components={components}
			remarkPlugins={REMARK_PLUGINS}
		>
			{markdown}
		</ChatMarkdown>
	);
}
