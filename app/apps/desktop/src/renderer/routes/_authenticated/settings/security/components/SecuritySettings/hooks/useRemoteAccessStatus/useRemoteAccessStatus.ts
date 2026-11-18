import { electronTrpc } from "renderer/lib/electron-trpc";

const REFRESH_MS = 5_000;

/** The private network, Screen Sharing and keep-awake state, refreshed while visible. */
export function useRemoteAccessStatus() {
	return electronTrpc.remoteAccess.getStatus.useQuery(undefined, {
		refetchInterval: REFRESH_MS,
		refetchIntervalInBackground: false,
	});
}
