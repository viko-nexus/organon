import { useMemo } from "react";
import { useChatHost } from "../ChatHost";
import type {
	ComposerMentionProvider,
	PromptInputCommand,
	PromptInputProps,
} from "../PromptInput";
import { PromptInput } from "../PromptInput";

const NO_COMMANDS: PromptInputCommand[] = [];
const NO_PROVIDERS: ComposerMentionProvider[] = [];

export type ChatComposerProps = Omit<
	PromptInputProps,
	| "mentionProviders"
	| "commands"
	| "onAttachmentClick"
	| "localFiles"
	| "dictation"
> & {
	mentionProviders?: ComposerMentionProvider[];
	commands?: PromptInputCommand[];
	/** The host's dictation when left out; null for no mic. */
	dictation?: PromptInputProps["dictation"] | null;
};

export function ChatComposer({
	commands = NO_COMMANDS,
	mentionProviders = NO_PROVIDERS,
	dictation,
	onSubmit,
	...props
}: ChatComposerProps) {
	const host = useChatHost();
	const pluginProvider = host.usePluginMentionProvider();
	const composerDictation = host.useDictation();
	const attachmentPreview = host.useAttachmentPreview();
	const providers = useMemo(
		() => [pluginProvider, ...mentionProviders],
		[pluginProvider, mentionProviders],
	);
	return (
		<>
			<PromptInput
				{...props}
				onSubmit={onSubmit}
				commands={commands}
				dictation={
					dictation === null ? undefined : (dictation ?? composerDictation)
				}
				mentionProviders={providers}
				onAttachmentClick={attachmentPreview.onAttachmentClick}
				localFiles={host.localFiles}
			/>
			{attachmentPreview.overlay}
		</>
	);
}
