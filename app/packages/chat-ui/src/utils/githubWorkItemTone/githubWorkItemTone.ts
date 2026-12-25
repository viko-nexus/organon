import type { GithubWorkItemLink } from "../githubWorkItem";

export type GithubWorkItemTone = "neutral" | "open" | "done" | "closed";

export type GithubWorkItemState = {
	state: "open" | "closed" | "merged";
	draft: boolean;
	stateReason: string | null;
};

export function githubWorkItemTone(
	kind: GithubWorkItemLink["kind"],
	item: GithubWorkItemState | null,
): GithubWorkItemTone {
	if (!item) return "neutral";
	if (item.state === "merged") return "done";
	if (item.state === "closed") {
		if (kind === "pr") return "closed";
		return item.stateReason === "not_planned" ||
			item.stateReason === "duplicate"
			? "neutral"
			: "done";
	}
	return item.draft ? "neutral" : "open";
}
