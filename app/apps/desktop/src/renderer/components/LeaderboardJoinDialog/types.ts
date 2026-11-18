import type { RouterOutputs } from "@organon/trpc";

export type LeaderboardPreview = Pick<
	RouterOutputs["leaderboard"]["previewRank"],
	"rank" | "total"
> & {
	tokens: number;
	providers: string[];
};
