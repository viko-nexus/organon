import { create } from "zustand";
import { devtools } from "zustand/middleware";

export type GitInitDecision =
	| { kind: "cancel" }
	| { kind: "openFolder" }
	| { kind: "importRepos"; repoPaths: string[] };

const CANCEL: GitInitDecision = { kind: "cancel" };

interface GitInitConfirmState {
	isOpen: boolean;
	repoPath: string | null;
	/** Repositories found inside `repoPath`, offered as an import-all choice. */
	childRepoPaths: string[];
	/**
	 * Opens the confirm dialog for a folder that is not a git repo and resolves
	 * with the user's choice. Only one request can be in flight at a time — a
	 * second call cancels the prior request before opening fresh. Safe today
	 * because there is a single global dialog instance (rendered by the
	 * authenticated layout).
	 */
	request: (
		repoPath: string,
		childRepoPaths?: string[],
	) => Promise<GitInitDecision>;
	resolve: (decision: GitInitDecision) => void;
	/**
	 * GitInitConfirmDialog registers itself while mounted. request() refuses to
	 * pend with no dialog to settle it — that hang froze onboarding (#6666).
	 */
	registerConsumer: () => () => void;
}

// Module-level resolver so the pending promise isn't stored in zustand state.
// The store drives the dialog's open/close UI; the resolver bridges the
// imperative request() call back to its caller.
let pendingResolve: ((decision: GitInitDecision) => void) | null = null;
let consumerCount = 0;

const CLOSED = { isOpen: false, repoPath: null, childRepoPaths: [] };

export const useGitInitConfirmStore = create<GitInitConfirmState>()(
	devtools(
		(set) => ({
			...CLOSED,

			request: (repoPath, childRepoPaths = []) => {
				pendingResolve?.(CANCEL);
				pendingResolve = null;
				if (consumerCount === 0) {
					console.error(
						"[git-init-confirm] request() with no GitInitConfirmDialog mounted — cancelling instead of pending forever",
					);
					return Promise.resolve(CANCEL);
				}
				return new Promise<GitInitDecision>((resolve) => {
					pendingResolve = resolve;
					set({ isOpen: true, repoPath, childRepoPaths });
				});
			},

			resolve: (decision) => {
				const resolve = pendingResolve;
				pendingResolve = null;
				set(CLOSED);
				resolve?.(decision);
			},

			registerConsumer: () => {
				consumerCount += 1;
				return () => {
					consumerCount -= 1;
					// Last dialog gone: settle a pending request so the caller's
					// busy state can't outlive its only resolver.
					if (consumerCount === 0) {
						const resolve = pendingResolve;
						pendingResolve = null;
						set(CLOSED);
						resolve?.(CANCEL);
					}
				};
			},
		}),
		{ name: "git-init-confirm" },
	),
);

export const useRequestGitInitConfirm = () =>
	useGitInitConfirmStore((state) => state.request);
