import type { ComposerChip } from "../../components/PromptInput";
import type { ChipIcons } from "../linkChip";

export function fileNameOf(path: string): string {
	return path.split("/").filter(Boolean).at(-1) ?? path;
}

/** The agent reads the path itself, so a file mention is sent as the path. */
export function fileMentionChip(
	relativePath: string,
	label: string | undefined,
	icons: Pick<ChipIcons, "fileIconUrl">,
) {
	const name = fileNameOf(relativePath);
	return {
		label: label ?? name,
		serialized: relativePath,
		iconUrl: icons.fileIconUrl(name),
		data: { elementKind: "file_mention" },
	} satisfies ComposerChip;
}
