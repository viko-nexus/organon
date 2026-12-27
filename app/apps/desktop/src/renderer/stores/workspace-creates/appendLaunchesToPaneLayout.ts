import {
	type CreatePaneInput,
	createWorkspaceStore,
	type WorkspaceState,
} from "@organon/panes";
import type {
	ChatPaneData,
	PaneViewerData,
	TerminalPaneData,
} from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";

const EMPTY_STATE: WorkspaceState<PaneViewerData> = {
	version: 1,
	tabs: [],
	activeTabId: null,
};

type AgentLaunchResult =
	| {
			ok: true;
			kind: "terminal";
			sessionId: string;
			label: string;
			chatSessionId?: string;
			chatAgentId?: string;
			/** The agent config, model and effort the chat was launched with, such as 9Router's. */
			chatConfigId?: string;
			chatModelId?: string;
			chatEffortId?: string;
			/** The prompt the launch gave the chat, for a fresh start of a chat whose agent never ran. */
			chatPrompt?: string;
	  }
	| { ok: false; error: string; notStarted?: true };

interface AppendArgs {
	existing: WorkspaceState<PaneViewerData> | undefined;
	terminals: Array<{ terminalId: string; label?: string }>;
	agents: AgentLaunchResult[];
	/** Chats to open with no session yet, which start themselves. */
	chats?: ChatPaneData[];
}

interface PaneLaunch {
	sessionId: string;
	label?: string;
	pane: CreatePaneInput<PaneViewerData>;
}

function terminalLaunch(terminalId: string, label?: string): PaneLaunch {
	return {
		sessionId: terminalId,
		label,
		pane: {
			kind: "terminal",
			data: { terminalId } satisfies TerminalPaneData,
		},
	};
}

/**
 * Each chat result with the agent config, model, effort and prompt its launch named (results come
 * in the launches' order), so its pane shows that provider and starts again on it, as after a
 * chat panel switch.
 */
export function withLaunchConfigs<T extends AgentLaunchResult>(
	results: readonly T[],
	launches: ReadonlyArray<
		| {
				agent: string;
				model?: string;
				effort?: string;
				prompt?: string;
				attachmentIds?: string[];
		  }
		| undefined
	>,
): T[] {
	return results.map((entry, index) => {
		const launch = launches[index];
		if (!entry.ok || !entry.chatSessionId || !launch) return entry;
		return {
			...entry,
			...(launch.agent !== entry.chatAgentId
				? { chatConfigId: launch.agent }
				: {}),
			...(launch.model ? { chatModelId: launch.model } : {}),
			...(launch.effort ? { chatEffortId: launch.effort } : {}),
			// A pane keeps only the prompt, not the attachments, so it never sends half a launch.
			...(launch.prompt?.trim() && !launch.attachmentIds?.length
				? { chatPrompt: launch.prompt }
				: {}),
		};
	});
}

export function appendLaunchesToPaneLayout({
	existing,
	terminals,
	agents,
	chats = [],
}: AppendArgs): WorkspaceState<PaneViewerData> {
	const terminalLabels = new Map(
		terminals.map((entry) => [entry.terminalId, entry.label]),
	);
	// A wait-for-setup chained agent reuses the setup terminal, so its result
	// carries the same session id — it gets one tab with the setup label.
	const agentLaunches = agents.flatMap((entry): PaneLaunch[] => {
		if (!entry.ok) return [];
		if (!entry.chatSessionId) {
			return [
				terminalLaunch(
					entry.sessionId,
					terminalLabels.has(entry.sessionId)
						? terminalLabels.get(entry.sessionId)
						: entry.label,
				),
			];
		}
		if (!entry.chatAgentId) return [];
		return [
			{
				sessionId: entry.sessionId,
				pane: {
					kind: "chat-v3",
					data: {
						terminalId: entry.sessionId,
						sessionId: entry.chatSessionId,
						agent: {
							id: entry.chatAgentId,
							...(entry.chatConfigId ? { configId: entry.chatConfigId } : {}),
						},
						...(entry.chatModelId ? { chatModelId: entry.chatModelId } : {}),
						...(entry.chatEffortId ? { chatEffortId: entry.chatEffortId } : {}),
						...(entry.chatPrompt ? { launchPrompt: entry.chatPrompt } : {}),
					} satisfies ChatPaneData,
				},
			},
		];
	});
	const seen = new Set(
		(existing?.tabs ?? []).flatMap((tab) =>
			Object.values(tab.panes).flatMap((pane) => {
				const data = pane.data as Partial<ChatPaneData>;
				return [data.terminalId, data.sessionId].filter(
					(id): id is string => typeof id === "string",
				);
			}),
		),
	);
	const launches = [
		...agentLaunches,
		...chats.map(
			(data): PaneLaunch => ({
				sessionId: data.terminalId,
				pane: { kind: "chat-v3", data },
			}),
		),
		...terminals.map((entry) => terminalLaunch(entry.terminalId, entry.label)),
	].filter((launch) => {
		if (seen.has(launch.sessionId)) return false;
		seen.add(launch.sessionId);
		return true;
	});

	if (launches.length === 0) {
		return existing ?? EMPTY_STATE;
	}

	const store = createWorkspaceStore<PaneViewerData>({
		initialState: existing ?? EMPTY_STATE,
	});

	let firstTabId: string | null = null;
	for (const [index, launch] of launches.entries()) {
		store.getState().addTab({
			...(launch.label ? { titleOverride: launch.label } : {}),
			focus: index === 0,
			panes: [launch.pane],
		});
		if (index === 0) firstTabId = store.getState().activeTabId;
	}
	if (firstTabId) store.getState().setActiveTab(firstTabId);

	const next = store.getState();
	return {
		version: next.version,
		tabs: next.tabs,
		activeTabId: next.activeTabId,
	};
}
