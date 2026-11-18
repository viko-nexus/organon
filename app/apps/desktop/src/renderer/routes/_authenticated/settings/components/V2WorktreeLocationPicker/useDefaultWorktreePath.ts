import { electronTrpc } from "renderer/lib/electron-trpc";

export function useDefaultWorktreePath() {
	const { data: homeDir } = electronTrpc.window.getHomeDir.useQuery();
	return homeDir ? `${homeDir}/.organon/worktrees` : "~/.organon/worktrees";
}
