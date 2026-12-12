import type {
	ComposerMentionProvider,
	PromptInputCommand,
	PromptInputLocalFiles,
	PromptInputProps,
} from "@organon/chat-ui/PromptInput";
import { PromptInput } from "@organon/chat-ui/PromptInput";
import { useMemo } from "react";
import { electronTrpcClient } from "renderer/lib/trpc-client";
import { useAttachmentPreview } from "./hooks/useAttachmentPreview";
import { useComposerDictation } from "./hooks/useComposerDictation";
import { usePageMentionProvider } from "./hooks/usePageMentionProvider";
import { usePluginMentionProvider } from "./hooks/usePluginMentionProvider";

const NO_COMMANDS: PromptInputCommand[] = [];
const NO_PROVIDERS: ComposerMentionProvider[] = [];
const LOCAL_FILES: PromptInputLocalFiles = {
	pathOf: (file) => {
		try {
			return window.webUtils.getPathForFile(file) || undefined;
		} catch {
			return undefined;
		}
	},
	reveal: (path) => {
		void electronTrpcClient.external.openInFinder.mutate(path);
	},
};

export type AgentComposerProps = Omit<
	PromptInputProps,
	"mentionProviders" | "commands" | "onAttachmentClick" | "localFiles"
> & {
	mentionProviders?: ComposerMentionProvider[];
	commands?: PromptInputCommand[];
};

export function AgentComposer({
	commands = NO_COMMANDS,
	mentionProviders = NO_PROVIDERS,
	dictation,
	onSubmit,
	...props
}: AgentComposerProps) {
	const pluginProvider = usePluginMentionProvider();
	const pageProvider = usePageMentionProvider();
	const composerDictation = useComposerDictation();
	const attachmentPreview = useAttachmentPreview();
	const providers = useMemo(
		() => [pluginProvider, pageProvider, ...mentionProviders],
		[pluginProvider, pageProvider, mentionProviders],
	);
	return (
		<>
			<PromptInput
				{...props}
				onSubmit={onSubmit}
				commands={commands}
				dictation={dictation ?? composerDictation}
				mentionProviders={providers}
				onAttachmentClick={attachmentPreview.onAttachmentClick}
				localFiles={LOCAL_FILES}
			/>
			{attachmentPreview.overlay}
		</>
	);
}
