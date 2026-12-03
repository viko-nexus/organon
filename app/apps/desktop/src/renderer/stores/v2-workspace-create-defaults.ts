import { create } from "zustand";
import { devtools, persist } from "zustand/middleware";

type V2WorkspaceCreateBaseBranchSource = "local" | "remote-tracking";

interface V2WorkspaceCreateBaseBranchDefault {
	branchName: string;
	source: V2WorkspaceCreateBaseBranchSource;
}

export type WorkspaceCreateTarget = "device";

export type WorkspaceCreateProjectChoice =
	| { kind: "project"; projectId: string }
	| { kind: "none" };

/** Version 5 drops the cloud's remembered choices (D-80): no cloud target is left to read them. */
export function dropCloudDefaults(
	state: Record<string, unknown>,
): Record<string, unknown> {
	const { cloudChoices: _cloudChoices, ...rest } = state;
	const choice = rest.lastProjectChoice as Record<string, unknown> | undefined;
	return {
		...rest,
		lastProjectChoice: choice?.device ? { device: choice.device } : {},
	};
}

interface V2WorkspaceCreateDefaultsState {
	/** The last device project; quick create opens on it. */
	lastProjectId: string | null;
	lastProjectChoice: Partial<
		Record<WorkspaceCreateTarget, WorkspaceCreateProjectChoice>
	>;
	baseBranchesByProjectId: Record<string, V2WorkspaceCreateBaseBranchDefault>;
	lastHostId: string | null;
	/** User closed the sample-prompt suggestions on the create surface. */
	samplePromptsDismissed: boolean;

	setLastProjectId: (projectId: string | null) => void;
	setLastProjectChoice: (
		target: WorkspaceCreateTarget,
		choice: WorkspaceCreateProjectChoice,
	) => void;
	setBaseBranchDefault: (
		projectId: string,
		branchName: string,
		source: V2WorkspaceCreateBaseBranchSource,
	) => void;
	clearBaseBranchDefault: (projectId: string) => void;
	setLastHostId: (hostId: string | null) => void;
	setSamplePromptsDismissed: (dismissed: boolean) => void;
}

export const useV2WorkspaceCreateDefaultsStore =
	create<V2WorkspaceCreateDefaultsState>()(
		devtools(
			persist(
				(set) => ({
					lastProjectId: null,
					lastProjectChoice: {},
					baseBranchesByProjectId: {},
					lastHostId: null,
					samplePromptsDismissed: false,

					setLastProjectId: (projectId) => set({ lastProjectId: projectId }),

					setLastProjectChoice: (target, choice) =>
						set((state) => ({
							lastProjectChoice: {
								...state.lastProjectChoice,
								[target]: choice,
							},
						})),

					setBaseBranchDefault: (projectId, branchName, source) => {
						const trimmed = branchName.trim();
						if (!trimmed) return;
						set((state) => ({
							baseBranchesByProjectId: {
								...state.baseBranchesByProjectId,
								[projectId]: { branchName: trimmed, source },
							},
						}));
					},

					clearBaseBranchDefault: (projectId) =>
						set((state) => {
							if (!(projectId in state.baseBranchesByProjectId)) return state;
							const next = { ...state.baseBranchesByProjectId };
							delete next[projectId];
							return { baseBranchesByProjectId: next };
						}),

					setLastHostId: (hostId) => set({ lastHostId: hostId }),

					setSamplePromptsDismissed: (dismissed) =>
						set({ samplePromptsDismissed: dismissed }),
				}),
				{
					name: "v2-workspace-create-defaults",
					version: 5,
					migrate: (state, fromVersion) => {
						let next = state as Record<string, unknown>;
						if (fromVersion < 2 && next && typeof next === "object") {
							const oldTarget = next.lastHostTarget as
								| { kind: "local" }
								| { kind: "host"; hostId: string }
								| null
								| undefined;
							const lastHostId =
								oldTarget && oldTarget.kind === "host"
									? oldTarget.hostId
									: null;
							const { lastHostTarget: _omit, ...rest } = next;
							next = { ...rest, lastHostId };
						}
						if (fromVersion < 3 && next && typeof next === "object") {
							const lastProjectId = next.lastProjectId;
							next = {
								...next,
								lastProjectChoice:
									typeof lastProjectId === "string"
										? {
												device: { kind: "project", projectId: lastProjectId },
											}
										: {},
								cloudChoices: {},
							};
						}
						// Sizes moved to the environment; a remembered one is never read again.
						if (fromVersion < 4 && next && typeof next === "object") {
							const choices = (next.cloudChoices ?? {}) as Record<
								string,
								Record<string, unknown>
							>;
							next = {
								...next,
								cloudChoices: Object.fromEntries(
									Object.entries(choices).map(([key, choice]) => {
										const { machineSize: _omit, ...rest } = choice;
										return [key, rest];
									}),
								),
							};
						}
						if (fromVersion < 5 && next && typeof next === "object") {
							next = dropCloudDefaults(next);
						}
						return next as unknown as V2WorkspaceCreateDefaultsState;
					},
				},
			),
			{ name: "V2WorkspaceCreateDefaultsStore" },
		),
	);
