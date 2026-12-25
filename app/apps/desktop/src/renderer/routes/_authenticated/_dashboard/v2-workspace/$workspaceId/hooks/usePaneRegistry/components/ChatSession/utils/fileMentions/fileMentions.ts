import { fileNameOf } from "@organon/chat-ui/utils/fileMentionChip";
import {
	matchRecentFiles,
	type RecentFile,
} from "../../../../../useRecentlyViewedFiles";

export type FileMentionMatch = {
	absolutePath: string;
	relativePath: string;
	name: string;
};

export function fileMentionMatches(
	query: string,
	recentFiles: readonly RecentFile[],
	openFilePaths: ReadonlySet<string>,
	searchMatches: readonly FileMentionMatch[],
): FileMentionMatch[] {
	const recent = matchRecentFiles(recentFiles, query, openFilePaths).map(
		(file) => ({
			absolutePath: file.absolutePath,
			relativePath: file.relativePath,
			name: fileNameOf(file.relativePath),
		}),
	);
	const recentPaths = new Set(recent.map((file) => file.absolutePath));
	return [
		...recent,
		...searchMatches.filter((match) => !recentPaths.has(match.absolutePath)),
	];
}
