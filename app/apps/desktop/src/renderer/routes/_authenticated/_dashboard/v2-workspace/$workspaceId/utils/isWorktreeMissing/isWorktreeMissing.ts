export function isWorktreeMissing(
	query: {
		isFetching: boolean;
		isFetchedAfterMount: boolean;
		data?: { worktreeExists: boolean; repositoryMissing?: boolean };
	},
	isWaitingForCloudChat: boolean,
): boolean {
	return (
		!isWaitingForCloudChat &&
		query.isFetchedAfterMount &&
		(query.data?.worktreeExists === false ||
			query.data?.repositoryMissing === true)
	);
}
