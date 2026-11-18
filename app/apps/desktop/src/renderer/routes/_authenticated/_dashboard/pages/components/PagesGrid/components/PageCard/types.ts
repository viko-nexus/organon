import type { RouterOutputs } from "@organon/trpc";

export type PageCardCommentPreview = NonNullable<
	RouterOutputs["page"]["listPaginated"]["items"][number]["commentPreview"]
>;
