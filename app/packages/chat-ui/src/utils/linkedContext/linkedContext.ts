export type LinkedIssue = {
	slug: string;
	title: string;
	source?: "github" | "internal" | "linear";
	url?: string;
	taskId?: string;
	/** Provider branch name (e.g. Linear's), synced into `tasks.branch`. */
	branch?: string;
	number?: number;
	state?: "open" | "closed";
};

export type LinkedPR = {
	prNumber: number;
	title: string;
	url: string;
	state: string;
};

export type LinkedContextChipData =
	| { kind: "linked_issue"; issue: LinkedIssue }
	| { kind: "linked_pr"; pr: LinkedPR };

export function linkedContextData(data: unknown): LinkedContextChipData | null {
	const linked = data as
		| { kind?: unknown; issue?: LinkedIssue; pr?: LinkedPR }
		| undefined;
	if (linked?.kind === "linked_issue" && linked.issue)
		return { kind: "linked_issue", issue: linked.issue };
	if (linked?.kind === "linked_pr" && linked.pr)
		return { kind: "linked_pr", pr: linked.pr };
	return null;
}
