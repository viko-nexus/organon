export function isWorktreeMissing(query: {
	isFetching: boolean;
	isFetchedAfterMount: boolean;
	data?: { worktreeExists: boolean; repositoryMissing?: boolean };
}): boolean {
	return (
		query.isFetchedAfterMount &&
		(query.data?.worktreeExists === false ||
			query.data?.repositoryMissing === true)
	);
}
