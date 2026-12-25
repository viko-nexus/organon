import type { ComposerChip } from "@organon/chat-ui/PromptInput";
import { fileMentionChip } from "@organon/chat-ui/utils/fileMentionChip";

/**
 * A picked file as the terminal's agent reads it: `@path`, or `@"path"` when the path has a
 * space or spells a plugin name, so it reads back as one file and not as a plugin.
 */
export function terminalFileMention(
	relativePath: string,
	icons: { fileIconUrl: (fileName: string) => string },
	pluginNames: readonly string[],
): ComposerChip {
	const quote =
		relativePath.includes(" ") || pluginNames.includes(relativePath);
	return {
		...fileMentionChip(relativePath, undefined, icons),
		serialized: quote ? `@"${relativePath}"` : `@${relativePath}`,
	};
}
