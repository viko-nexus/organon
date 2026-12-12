export type RecordMentionItem =
	| { kind: "person"; id: string; name: string; image: string | null }
	| {
			kind: "pull_request";
			id: string;
			number: number;
			title: string;
			url: string;
	  };

export type RecordMentionSearchFn = (
	query: string,
) => Promise<RecordMentionItem[]>;
