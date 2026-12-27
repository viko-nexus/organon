import { Trans, useLingui } from "@lingui/react/macro";
import { acpHarnessForPreset, acpStartModes } from "@organon/chat/core";
import { ChatComposer } from "@organon/chat-ui/ChatComposer";
import { ComposerDropZone } from "@organon/chat-ui/ComposerDropZone";
import { type AgentSwitcher, ModelPicker } from "@organon/chat-ui/ModelPicker";
import { ModePicker } from "@organon/chat-ui/ModePicker";
import { draftText } from "@organon/chat-ui/PromptInput";
import { errorMessage } from "@organon/i18n/errors";
import {
	getAgentEffortSupport,
	getAgentEfforts,
	getAgentModelSupport,
	getAgentModeSupport,
	isCuratedAgentModel,
} from "@organon/shared/agent-models";
import { Button } from "@organon/ui/button";
import { isEnterSubmit } from "@organon/ui/lib/keyboard";
import { toast } from "@organon/ui/sonner";
import { Tooltip, TooltipContent, TooltipTrigger } from "@organon/ui/tooltip";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { AnimatePresence, motion } from "framer-motion";
import { HistoryIcon, Settings2Icon } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { LuGitPullRequest } from "react-icons/lu";
import { useIsDarkTheme } from "renderer/assets/app-icons/preset-icons";
import type { AgentSelectAgent } from "renderer/components/AgentSelect";
import { GitHubStarPill } from "renderer/components/GitHubStarPill";
import { useHostProjects } from "renderer/hooks/host-projects/useHostProjects";
import { resolveHostUrl } from "renderer/hooks/host-service/useHostTargetUrl";
import { useHostUsageQuota } from "renderer/hooks/host-service/useHostUsageQuota";
import { useAcpChatEnabled } from "renderer/hooks/useAcpChatEnabled";
import { useActiveOrganizationId } from "renderer/hooks/useActiveOrganizationId";
import { useAgentEffortPreference } from "renderer/hooks/useAgentEffortPreference";
import { useAgentLaunchPreferences } from "renderer/hooks/useAgentLaunchPreferences";
import { useAgentModelPreference } from "renderer/hooks/useAgentModelPreference";
import { useAgentModePreference } from "renderer/hooks/useAgentModePreference";
import { useOrganonShell } from "renderer/hooks/useOrganonShell";
import { useRelayUrl } from "renderer/hooks/useRelayUrl";
import { useSelectedHostProjectIds } from "renderer/hooks/useSelectedHostProjectIds";
import {
	agentChoices,
	useV2AgentChoices,
} from "renderer/hooks/useV2AgentChoices";
import { useV2AgentConfigs } from "renderer/hooks/useV2AgentConfigs";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { showHostServiceUnavailableToast } from "renderer/lib/host-service-unavailable";
import { PageHeader } from "renderer/routes/_authenticated/_dashboard/components/PageHeader";
import { useSetDefaultUsageAccount } from "renderer/routes/_authenticated/_dashboard/usage/hooks/useSetDefaultUsageAccount";
import { useGitHubMentionProviders } from "renderer/routes/_authenticated/components/AgentComposer/hooks/useGitHubMentionProviders";
import { draftLinkedContext } from "renderer/routes/_authenticated/components/AgentComposer/utils/linkedContextChips";
import { useAgentProfiles } from "renderer/routes/_authenticated/hooks/useAgentProfiles";
import { useProviderEntries } from "renderer/routes/_authenticated/hooks/useProviderEntries";
import { useHostWorkspaces } from "renderer/routes/_authenticated/providers/HostWorkspacesProvider";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { chatBackups } from "renderer/routes/_authenticated/utils/agentBackupOrder";
import { chatProviderRows } from "renderer/routes/_authenticated/utils/chatProviderRows";
import { fallbackAccountKey } from "renderer/routes/_authenticated/utils/fallbackOrder";
import {
	AGENT_DEFAULT_OPTION_ID,
	LAUNCH_EFFORT_OPTION_ID,
	LAUNCH_MODEL_OPTION_ID,
	launchConfigOptions,
	launchFastPick,
	launchPick,
	liveLaunchConfigOptions,
} from "renderer/routes/_authenticated/utils/launchConfigOptions";
import { useLiveModelOptionsEnabled } from "renderer/stores/live-model-options";
import { useNewWorkspacePromptContext } from "renderer/stores/new-workspace-prompt-context";
import { useNewWorkspaceProvidersEnabled } from "renderer/stores/new-workspace-providers";
import { useV2WorkspaceCreateDefaultsStore } from "renderer/stores/v2-workspace-create-defaults";
import { useDashboardNewWorkspaceDraft } from "../../DashboardNewWorkspaceDraftContext";
import { resolveRemoteHostPresence } from "../../utils/resolveRemoteHostPresence";
import { DevicePicker } from "../DashboardNewWorkspaceForm/components/DevicePicker";
import { useWorkspaceHostOptions } from "../DashboardNewWorkspaceForm/components/DevicePicker/hooks/useWorkspaceHostOptions";
import { CheckoutPickerPill } from "../DashboardNewWorkspaceForm/PromptGroup/components/CheckoutPickerPill";
import { CompareBaseBranchPicker } from "../DashboardNewWorkspaceForm/PromptGroup/components/CompareBaseBranchPicker";
import { ProjectPickerPill } from "../DashboardNewWorkspaceForm/PromptGroup/components/ProjectPickerPill";
import { PromptHistoryCommand } from "../DashboardNewWorkspaceForm/PromptGroup/components/PromptHistoryCommand";
import { useBranchPickerController } from "../DashboardNewWorkspaceForm/PromptGroup/hooks/useBranchPickerController";
import { useSubmitWorkspace } from "../DashboardNewWorkspaceForm/PromptGroup/hooks/useSubmitWorkspace";
import { useUploadAttachments } from "../DashboardNewWorkspaceForm/PromptGroup/hooks/useUploadAttachments";
import {
	AGENT_STORAGE_KEY,
	EFFORT_STORAGE_KEY,
	MODE_STORAGE_KEY,
	MODEL_STORAGE_KEY,
	PROVIDER_ROW_STORAGE_KEY,
	type WorkspaceCreateAgent,
} from "../DashboardNewWorkspaceForm/PromptGroup/types";
import { OrganonIcon } from "./components/OrganonIcon";
import { SamplePrompts } from "./components/SamplePrompts";
import { PROMPT_PLACEHOLDERS } from "./components/SamplePrompts/constants";
import { useConsumeHostIntent } from "./hooks/useConsumeHostIntent";
import { useLinkedIssueNaming } from "./hooks/useLinkedIssueNaming";
import { useLiveModelOptions } from "./hooks/useLiveModelOptions";
import { useSamplePromptSelection } from "./hooks/useSamplePromptSelection";
import { useWorkspaceSettingMentionProviders } from "./hooks/useWorkspaceSettingMentionProviders";
import {
	fixedModelOptions,
	launchOptionPick,
	providerRowLaunch,
	providerRowsBlocker,
	submitOnEntry,
	switchModelPick,
} from "./utils/providerRowLaunch";
import { resolveLaunchHost } from "./utils/resolveLaunchHost";
import {
	type LaunchProjectPick,
	resolveLaunchProject,
	toLaunchProject,
} from "./utils/resolveLaunchProject";
import { startsInRustChat } from "./utils/startsInRustChat";

const NO_HIDDEN_MODES: ReadonlySet<string> = new Set();

const SAMPLE_PROMPT_COUNT = 3;

interface NewWorkspaceScreenProps {
	isOpen: boolean;
	preSelectedProjectId: string | null;
	/** Open with "No project" (session) preselected. */
	preSelectedSession?: boolean;
	/** Open targeting this host instead of the remembered one. */
	preSelectedHostId?: string | null;
}

/**
 * The workspace-creation surface: heading, sample prompts, and a minimal
 * composer, filling the window rather than a dialog.
 */
function launchPresetIdOf(agent: AgentSelectAgent): string {
	return agent.launchPresetId ?? agent.presetId ?? agent.iconId ?? agent.id;
}

export function NewWorkspaceScreen({
	isOpen,
	preSelectedProjectId,
	preSelectedSession = false,
	preSelectedHostId = null,
}: NewWorkspaceScreenProps) {
	const { t } = useLingui();
	const isOrganonShell = useOrganonShell();
	const navigate = useNavigate();
	const [promptSeed, setPromptSeed] = useState(0);
	const {
		closeModal,
		draft,
		updateDraft,
		selectProject,
		selectSession,
		resetKey,
	} = useDashboardNewWorkspaceDraft();
	const hostService = useLocalHostService();
	const { activeHostUrl, machineId } = hostService;
	const relayUrl = useRelayUrl();
	const activeOrganizationId = useActiveOrganizationId();

	const setLastProjectId = useV2WorkspaceCreateDefaultsStore(
		(state) => state.setLastProjectId,
	);
	const lastHostId = useV2WorkspaceCreateDefaultsStore(
		(state) => state.lastHostId,
	);
	const setLastHostId = useV2WorkspaceCreateDefaultsStore(
		(state) => state.setLastHostId,
	);
	const hostId = resolveLaunchHost({
		intentHostId: preSelectedHostId,
		savedHostId: lastHostId,
		machineId,
	});
	const clearHostIntent = useCallback(() => {
		void navigate({
			to: "/new-workspace",
			search: (prev) => ({ ...prev, host: undefined }),
			replace: true,
		});
	}, [navigate]);
	useConsumeHostIntent({
		isOpen,
		intentHostId: preSelectedHostId,
		saveHost: setLastHostId,
		clearIntent: clearHostIntent,
	});
	const setLastProjectChoice = useV2WorkspaceCreateDefaultsStore(
		(state) => state.setLastProjectChoice,
	);
	const samplePromptsDismissed = useV2WorkspaceCreateDefaultsStore(
		(state) => state.samplePromptsDismissed,
	);
	const setSamplePromptsDismissed = useV2WorkspaceCreateDefaultsStore(
		(state) => state.setSamplePromptsDismissed,
	);

	// Main-area drop zone. dragover fires continuously while a
	// drag is over it, so a short timeout self-heals every missed-event
	// case (Esc-cancelled drags, drops outside the window) that an enter/leave
	// counter gets permanently stuck on.
	// ── Projects ─────────────────────────────────────────────────────
	const { projects: hostProjects, isReady: areProjectsReady } =
		useHostProjects();
	const setUpProjectIds = useSelectedHostProjectIds(hostId);
	const projects = useMemo(
		() =>
			hostProjects
				.filter((project) => Boolean(project.projectKey))
				.map((project) => ({
					id: project.projectKey,
					name: project.name,
					githubOwner: project.repoOwner,
					githubRepoName: project.repoName,
					iconUrl: project.repoOwner
						? `https://github.com/${project.repoOwner}.png?size=64`
						: null,
					needsSetup:
						setUpProjectIds === null
							? null
							: !setUpProjectIds.has(project.projectKey),
					repoPath: project.repoPath ?? null,
				})),
		[hostProjects, setUpProjectIds],
	);

	const lastProjectChoice = useV2WorkspaceCreateDefaultsStore(
		(state) => state.lastProjectChoice.device ?? null,
	);

	const appliedIntentRef = useRef<string | null>(null);
	useEffect(() => {
		if (!isOpen) return;
		const intent = preSelectedSession
			? "session"
			: preSelectedProjectId
				? `project:${preSelectedProjectId}`
				: null;
		if (!intent) {
			appliedIntentRef.current = null;
			return;
		}
		if (intent === appliedIntentRef.current) return;
		appliedIntentRef.current = intent;
		if (preSelectedSession) selectSession();
		else if (
			preSelectedProjectId &&
			draft.selectedProjectId !== preSelectedProjectId
		)
			selectProject(preSelectedProjectId);
	}, [
		isOpen,
		preSelectedProjectId,
		preSelectedSession,
		draft.selectedProjectId,
		selectProject,
		selectSession,
	]);

	const resolvedProject = useMemo(() => {
		const pick: LaunchProjectPick = draft.isSession
			? { kind: "session" }
			: draft.selectedProjectId
				? {
						kind: "project",
						projectId: draft.selectedProjectId,
						repository: draft.selectedProjectRepository,
					}
				: { kind: "none" };
		const launchProjects = projects.map(toLaunchProject);
		return resolveLaunchProject({
			pick,
			projects: launchProjects,
			knownProjects: launchProjects,
			isReady: areProjectsReady,
			lastChoice: lastProjectChoice,
		});
	}, [
		draft.isSession,
		draft.selectedProjectId,
		draft.selectedProjectRepository,
		projects,
		areProjectsReady,
		lastProjectChoice,
	]);
	const isSession = resolvedProject.isSession;
	const isProjectPending = resolvedProject.isPending;

	// One suggestion per open. resetKey only bumps on resetDraft, so ordinary
	// modal reopens roll their own counter; the tiptap Placeholder extension
	// freezes its text at editor mount, so the roll also rides the editor key.
	const [placeholderRoll, setPlaceholderRoll] = useState(0);
	const wasOpenRef = useRef(isOpen);
	useEffect(() => {
		if (isOpen && !wasOpenRef.current) {
			setPlaceholderRoll((roll) => roll + 1);
		}
		wasOpenRef.current = isOpen;
	}, [isOpen]);
	// biome-ignore lint/correctness/useExhaustiveDependencies: re-roll per draft reset and per open
	const promptPlaceholder = useMemo(() => {
		const descriptor =
			PROMPT_PLACEHOLDERS[
				Math.floor(Math.random() * PROMPT_PLACEHOLDERS.length)
			];
		return descriptor
			? t(descriptor)
			: t({
					message: "What do you want to do?",
				});
	}, [resetKey, placeholderRoll, t]);

	const projectId = resolvedProject.projectId;
	const selectedProject = projects.find((project) => project.id === projectId);
	const needsSetup = selectedProject?.needsSetup === true;

	const isPromptEmpty = !draftText(draft.promptDraft).trim();
	// The markdown editor is uncontrolled after mount, so programmatic prompt
	// insertion bumps promptSeed to remount it with the new content.
	const applyPrompt = useCallback(
		(prompt: string) => {
			updateDraft({ promptDraft: [{ type: "text", text: prompt }] });
			setPromptSeed((seed) => seed + 1);
		},
		[updateDraft],
	);
	const { issues: linkedIssues, pr: linkedPR } = useMemo(
		() => draftLinkedContext(draft.promptDraft),
		[draft.promptDraft],
	);
	useLinkedIssueNaming(linkedIssues);

	// Reset baseBranch when what it branches from changes, defaulting to the
	// user's last branch there — the draft store is global, so a stale branch
	// from another repository would otherwise ride into the create.
	const branchDefaultKey = projectId;
	const persistedBaseBranchDefault = useV2WorkspaceCreateDefaultsStore(
		(state) =>
			branchDefaultKey
				? (state.baseBranchesByProjectId[branchDefaultKey] ?? null)
				: null,
	);
	const setBaseBranchDefault = useV2WorkspaceCreateDefaultsStore(
		(state) => state.setBaseBranchDefault,
	);
	const clearBaseBranchDefault = useV2WorkspaceCreateDefaultsStore(
		(state) => state.clearBaseBranchDefault,
	);
	const previousBranchDefaultKeyRef = useRef(branchDefaultKey);
	const previousHostIdRef = useRef(hostId);
	useEffect(() => {
		if (
			previousBranchDefaultKeyRef.current !== branchDefaultKey ||
			previousHostIdRef.current !== hostId
		) {
			previousBranchDefaultKeyRef.current = branchDefaultKey;
			previousHostIdRef.current = hostId;
			updateDraft({
				baseBranch: persistedBaseBranchDefault?.branchName ?? null,
				baseBranchSource: persistedBaseBranchDefault?.source ?? null,
			});
		}
	}, [branchDefaultKey, hostId, persistedBaseBranchDefault, updateDraft]);

	// ── Agent / model / effort ───────────────────────────────────────
	const launchHostUrl = useMemo(() => {
		if (!hostId || !activeOrganizationId) return null;
		return (
			resolveHostUrl({
				hostId,
				machineId,
				activeHostUrl,
				organizationId: activeOrganizationId,
				relayUrl,
			}) ?? null
		);
	}, [hostId, machineId, activeHostUrl, activeOrganizationId, relayUrl]);
	const githubProviders = useGitHubMentionProviders(
		useMemo(
			() =>
				projectId && launchHostUrl
					? { projectId, hostUrl: launchHostUrl }
					: null,
			[projectId, launchHostUrl],
		),
	);

	const handleSelectHostId = useCallback(
		(next: string | null) => setLastHostId(next),
		[setLastHostId],
	);
	const handleSelectProject = useCallback(
		(selectedProjectId: string | null) => {
			if (selectedProjectId === null) {
				setLastProjectChoice("device", { kind: "none" });
				selectSession();
				return;
			}
			setLastProjectChoice("device", {
				kind: "project",
				projectId: selectedProjectId,
			});
			setLastProjectId(selectedProjectId);
			const picked = projects.find(
				(project) => project.id === selectedProjectId,
			);
			selectProject(
				selectedProjectId,
				picked && toLaunchProject(picked).repository,
			);
		},
		[
			setLastProjectChoice,
			selectSession,
			projects,
			setLastProjectId,
			selectProject,
		],
	);
	const settingProviders = useWorkspaceSettingMentionProviders({
		projects,
		onSelectProject: handleSelectProject,
		onSelectHostId: handleSelectHostId,
	});
	const mentionProviders = useMemo(
		() => [...githubProviders, ...settingProviders],
		[githubProviders, settingProviders],
	);

	// One signal drives both the prompt tier and the dismiss affordance: has
	// this person shipped anything yet. Every workspace is something they
	// created — nothing seeds one for them.
	const { workspaces: hostWorkspaces } = useHostWorkspaces();
	const hasRealWorkspace = hostWorkspaces.length > 0;

	const samplePromptTier = hasRealWorkspace ? "returning" : "first-run";
	const { prompts: samplePrompts, isPending: samplePromptsPending } =
		useSamplePromptSelection(
			samplePromptTier,
			launchHostUrl,
			projectId,
			SAMPLE_PROMPT_COUNT,
		);

	const handleDismissSamplePrompts = useCallback(() => {
		setSamplePromptsDismissed(true);
	}, [setSamplePromptsDismissed]);

	const { agents: v2Agents, isFetched: v2AgentsFetched } =
		useV2AgentChoices(launchHostUrl);
	const selectableAgentIds = useMemo(
		() => v2Agents.map((agent) => agent.id),
		[v2Agents],
	);
	const { selectedAgent: pickedAgent, setSelectedAgent } =
		useAgentLaunchPreferences<WorkspaceCreateAgent>({
			agentStorageKey: AGENT_STORAGE_KEY,
			defaultAgent: selectableAgentIds[0] ?? "none",
			fallbackAgent: selectableAgentIds[0] ?? "none",
			validAgents: selectableAgentIds,
			agentsReady: v2AgentsFetched,
		});

	// With the live picker on, an agent with more than one login shows a tab per login.
	const liveModelOptions = useLiveModelOptionsEnabled();
	// Phase 25: the picker lists the chat panel's provider rows, and no terminal-only agent.
	const providerRowsOn = useNewWorkspaceProvidersEnabled();
	const loginHostUrl =
		liveModelOptions || providerRowsOn ? launchHostUrl : null;
	const rowsHostUrl = providerRowsOn ? launchHostUrl : null;
	const { data: chatProfiles, isFetched: chatProfilesFetched } =
		useAgentProfiles(rowsHostUrl).list;
	const chatAgents = chatProfiles?.agents;
	const chatOrder = useMemo(
		() => (rowsHostUrl ? chatBackups(chatAgents, undefined).base : undefined),
		[rowsHostUrl, chatAgents],
	);
	const { entries: providerList, isReady: providerListReady } =
		useProviderEntries(loginHostUrl, null, chatOrder);
	const { data: usageAccounts } = useHostUsageQuota(loginHostUrl);
	const { data: agentConfigs } = useV2AgentConfigs(launchHostUrl);
	const { data: installedPresetIds, isFetched: installedFetched } = useQuery({
		queryKey: ["chat-installed-agents", rowsHostUrl],
		queryFn: async () =>
			(
				await getHostServiceClientByUrl(
					rowsHostUrl as string,
				).sessions.installedAgents.query()
			).presetIds,
		enabled: !!rowsHostUrl,
		staleTime: 60_000,
		retry: false,
	});
	const providerRows = useMemo(
		() =>
			rowsHostUrl
				? chatProviderRows({
						configs: agentConfigs ?? [],
						installedPresetIds,
						providerList,
						usageQuota: usageAccounts ?? [],
					})
				: null,
		[
			rowsHostUrl,
			agentConfigs,
			installedPresetIds,
			providerList,
			usageAccounts,
		],
	);
	// A saved login or 9Router row is found only once every input has answered.
	const rowsReady =
		v2AgentsFetched &&
		installedFetched &&
		providerListReady &&
		chatProfilesFetched;
	const rowKeys = useMemo(
		() => providerRows?.rows.map((row) => row.key) ?? [],
		[providerRows],
	);
	const { selectedAgent: selectedRowKey, setSelectedAgent: setSelectedRowKey } =
		useAgentLaunchPreferences<string>({
			agentStorageKey: PROVIDER_ROW_STORAGE_KEY,
			defaultAgent: rowKeys[0] ?? "none",
			fallbackAgent: rowKeys[0] ?? "none",
			validAgents: rowKeys,
			agentsReady: rowsReady,
		});
	const pickedRow = providerRows?.rows.find(
		(row) => row.key === selectedRowKey,
	);
	const rowLaunch = useMemo(
		() =>
			pickedRow && providerRows
				? providerRowLaunch(pickedRow, providerRows.entries, agentConfigs ?? [])
				: null,
		[pickedRow, providerRows, agentConfigs],
	);
	const selectedAgent: WorkspaceCreateAgent = providerRowsOn
		? (rowLaunch?.configId ?? "none")
		: pickedAgent;
	const fixedModels = rowLaunch?.fixedModels ?? null;
	const setDefaultAccount =
		useSetDefaultUsageAccount(launchHostUrl).mutateAsync;
	const loginLines = useMemo(
		() =>
			liveModelOptions && !providerRowsOn
				? agentChoices(agentConfigs ?? [], providerList).filter(
						(line) => line.account !== undefined,
					)
				: [],
		[liveModelOptions, providerRowsOn, agentConfigs, providerList],
	);
	const [pickedLoginKey, setPickedLoginKey] = useState<string | null>(null);
	const pickedLogin = loginLines.find(
		(line) => line.key === pickedLoginKey && line.id === selectedAgent,
	);
	const defaultLogin = usageAccounts?.find((account) => account.isDefault);
	const shownLogin =
		pickedLogin ??
		loginLines.find(
			(line) =>
				line.id === selectedAgent &&
				defaultLogin !== undefined &&
				line.account === fallbackAccountKey(defaultLogin),
		);

	const selectedPresetId = useMemo(() => {
		const agent = v2Agents.find((candidate) => candidate.id === selectedAgent);
		return agent ? launchPresetIdOf(agent) : null;
	}, [v2Agents, selectedAgent]);
	const modelSupport = selectedPresetId
		? getAgentModelSupport(selectedPresetId)
		: undefined;
	const { selectedModel, setSelectedModel } = useAgentModelPreference(
		MODEL_STORAGE_KEY,
		modelSupport ? selectedPresetId : null,
	);
	const effortSupport = selectedPresetId
		? getAgentEffortSupport(selectedPresetId)
		: undefined;
	const { selectedEffort, setSelectedEffort } = useAgentEffortPreference(
		EFFORT_STORAGE_KEY,
		effortSupport ? selectedPresetId : null,
	);
	// Codex's top effort is missing on its Luna models and cursor-agent
	// has a ladder for only some models, so the offered list follows the model
	// picker and the control disappears when there is nothing to offer. A
	// remembered effort the current model rejects stays stored but shows (and
	// launches) as the agent default.
	const effortOptions = useMemo(
		() =>
			selectedPresetId
				? getAgentEfforts(selectedPresetId, selectedModel ?? undefined)
				: [],
		[selectedPresetId, selectedModel],
	);
	const effortForLaunch = effortOptions.some(
		(option) => option.id === selectedEffort,
	)
		? selectedEffort
		: null;
	const modeSupport = selectedPresetId
		? getAgentModeSupport(selectedPresetId)
		: undefined;
	const acpChatEnabled = useAcpChatEnabled();
	const isDark = useIsDarkTheme();
	// A chat launch shows what the agent last reported live; a terminal launch keeps the catalog.
	const opensAsChat =
		acpChatEnabled &&
		selectedPresetId !== null &&
		Boolean(acpHarnessForPreset(selectedPresetId));
	const liveAccount = providerRowsOn
		? rowLaunch?.entry?.launch?.account
		: shownLogin?.account;
	const liveOptions = useLiveModelOptions(
		launchHostUrl,
		opensAsChat && selectedAgent !== "none" && !fixedModels
			? selectedAgent
			: null,
		liveAccount?.slice(liveAccount.indexOf(":") + 1),
	);
	const startModes = acpChatEnabled
		? acpStartModes(selectedPresetId)
		: undefined;
	const pickerModes = useMemo(
		() =>
			startModes?.modes ??
			(modeSupport
				? [
						{
							id: AGENT_DEFAULT_OPTION_ID,
							label: t({ message: "Direct mode" }),
						},
						...modeSupport.modes.map(({ id, label }) => ({ id, label })),
					]
				: undefined),
		[startModes, modeSupport, t],
	);
	const validModeIds = useMemo(
		() => (startModes ?? modeSupport)?.modes.map((mode) => mode.id),
		[startModes, modeSupport],
	);
	const { selectedMode, setSelectedMode } = useAgentModePreference(
		MODE_STORAGE_KEY,
		pickerModes ? selectedPresetId : null,
		validModeIds,
	);
	const modeForLaunch = pickerModes ? selectedMode : null;
	// Fast is picked per agent for this form only; untouched, a launch leaves it to the agent.
	const [fastPick, setFastPick] = useState<{
		agent: string;
		value: string;
	} | null>(null);
	const selectedFast =
		fastPick?.agent === selectedAgent ? fastPick.value : null;
	const rustChat = startsInRustChat({
		opensAsChat,
		presetId: selectedPresetId,
		attachments: draft.promptAttachments.length,
		mode: modeForLaunch,
	});
	const { launchOptions, livePicks } = useMemo(() => {
		const labels = {
			model: t({ message: "Model" }),
			defaultModel: t({ message: "Default model" }),
			effort: t({ message: "Effort" }),
			defaultEffort: t({ message: "Default" }),
		};
		const live =
			liveOptions && selectedPresetId
				? liveLaunchConfigOptions({
						live: liveOptions,
						presetId: selectedPresetId,
						selectedModel,
						selectedEffort,
						selectedFast,
						rustChat,
						labels,
					})
				: null;
		return {
			launchOptions:
				live ??
				launchConfigOptions({
					modelSupport,
					selectedModel,
					efforts: effortOptions,
					selectedEffort,
					labels,
				}),
			// With the live picker, a launch sends only what it shows: a stored pick the live list
			// lacks, or a live-only one once an attachment or a mode sends the launch to Node, shows
			// as the default and launches as no pick.
			livePicks: live
				? {
						model: launchPick(live, LAUNCH_MODEL_OPTION_ID),
						effort: launchPick(live, LAUNCH_EFFORT_OPTION_ID),
						fast: launchFastPick(live, selectedFast),
					}
				: null,
		};
	}, [
		effortOptions,
		liveOptions,
		modelSupport,
		rustChat,
		selectedEffort,
		selectedFast,
		selectedModel,
		selectedPresetId,
		t,
	]);
	// A 9Router upstream or a custom provider launches on its own model, as the chat panel offers.
	const pickerOptions = useMemo(
		() =>
			fixedModels
				? fixedModelOptions(fixedModels, t({ message: "Model" }))
				: launchOptions,
		[fixedModels, launchOptions, t],
	);
	const picks = fixedModels
		? {
				model: rowLaunch?.entry?.launch?.model ?? null,
				effort: null,
				fast: null,
			}
		: livePicks;
	const [modelPickerOpen, setModelPickerOpen] = useState(false);
	const selectLaunchOption = useCallback(
		(configId: string, value: string) => {
			const pick = launchOptionPick(configId, value, fixedModels !== null);
			if (pick?.kind === "model") setSelectedModel(pick.value);
			else if (pick?.kind === "effort") setSelectedEffort(pick.value);
			else if (pick?.kind === "fast")
				setFastPick({ agent: selectedAgent, value: pick.value });
		},
		[fixedModels, selectedAgent, setSelectedEffort, setSelectedModel],
	);
	const pendingSwitchModel = useRef<{
		agent: WorkspaceCreateAgent;
		model: string;
	} | null>(null);
	const switchKey = providerRowsOn ? selectedRowKey : selectedAgent;
	useEffect(() => {
		const pending = pendingSwitchModel.current;
		if (!pending || pending.agent !== switchKey) return;
		pendingSwitchModel.current = null;
		setSelectedModel(pending.model);
	}, [switchKey, setSelectedModel]);
	const agentSwitcher = useMemo<AgentSwitcher | undefined>(() => {
		if (providerRowsOn) {
			if (!pickedRow || !providerRows || selectedAgent === "none")
				return undefined;
			return {
				currentPresetId: pickedRow.presetId,
				...(pickedRow.configId ? { currentConfigId: pickedRow.configId } : {}),
				currentKey: pickedRow.key,
				agents: providerRows.rows,
				onSwitch: (_presetId, model, _configId, key) => {
					const row = providerRows.rows.find((entry) => entry.key === key);
					if (!row) return;
					pendingSwitchModel.current = switchModelPick(
						row,
						providerRows.entries,
						agentConfigs ?? [],
						model,
					);
					setSelectedRowKey(row.key);
				},
			};
		}
		if (selectedAgent === "none") return undefined;
		return {
			currentPresetId: selectedAgent,
			...(shownLogin ? { currentKey: shownLogin.key } : {}),
			agents: v2Agents.flatMap((agent) => {
				const choice = {
					presetId: agent.id,
					iconId: agent.iconId ?? agent.presetId,
					label: agent.label,
					models: (
						getAgentModelSupport(launchPresetIdOf(agent))?.models ?? []
					).map(({ id, label }) => ({ id, label })),
				};
				const logins = loginLines.filter((line) => line.id === agent.id);
				if (logins.length === 0) return [choice];
				return logins.map((line) => ({
					...choice,
					key: line.key,
					...(line.tabLabel ? { tabLabel: line.tabLabel } : {}),
				}));
			}),
			onSwitch: (agentId, model, _configId, key) => {
				pendingSwitchModel.current = model
					? { agent: agentId, model: model.id }
					: null;
				setPickedLoginKey(key ?? null);
				setSelectedAgent(agentId);
			},
		};
	}, [
		providerRowsOn,
		pickedRow,
		providerRows,
		agentConfigs,
		setSelectedRowKey,
		selectedAgent,
		setSelectedAgent,
		v2Agents,
		loginLines,
		shownLogin,
	]);

	const { otherHosts, hostsSettled } = useWorkspaceHostOptions();
	const selectedRemoteHostPresence = useMemo(
		() =>
			resolveRemoteHostPresence({
				selectedHostId: hostId,
				localHostId: machineId,
				hosts: otherHosts,
				hostsSettled,
			}),
		[hostId, machineId, otherHosts, hostsSettled],
	);

	// ── Base branch ──────────────────────────────────────────────────
	const { pickerProps } = useBranchPickerController({
		projectId,
		hostId,
		remoteHostPresence: selectedRemoteHostPresence,
		baseBranch: draft.baseBranch,
		typedWorkspaceName: draft.workspaceName,
		onBaseBranchChange: (branch, source) => {
			if (branchDefaultKey) {
				if (branch && source) {
					setBaseBranchDefault(branchDefaultKey, branch, source);
				} else {
					clearBaseBranchDefault(branchDefaultKey);
				}
			}
			updateDraft({ baseBranch: branch, baseBranchSource: source });
		},
		closeModal,
	});

	// ── Submit ───────────────────────────────────────────────────────
	const uploadAttachments = useUploadAttachments({
		files: draft.promptAttachments,
		hostUrl: launchHostUrl,
	});
	const promptContext = useNewWorkspacePromptContext({
		projectId,
		hostId,
		linkedPR,
		linkedIssues,
	});
	const { submitWorkspace: createWorkspace, isCreating } = useSubmitWorkspace(
		projectId,
		selectedAgent,
		selectedPresetId,
		picks
			? picks.model
			: selectedPresetId &&
					selectedModel &&
					isCuratedAgentModel(selectedPresetId, selectedModel)
				? selectedModel
				: null,
		picks ? picks.effort : effortForLaunch,
		// A chat takes an effort only from the live picker.
		picks ? picks.effort : null,
		picks?.fast ?? null,
		modeForLaunch,
		uploadAttachments,
		promptContext,
		hostId,
		isSession,
	);

	const submitBlocker = useMemo<string | null>(() => {
		if (isProjectPending || (!selectedProject && !isSession))
			return t({
				message: "Select a project",
			});
		if (!hostId)
			return t({
				message: "No active host",
			});
		if (selectedRemoteHostPresence !== null) {
			if (selectedRemoteHostPresence !== "online")
				return t({
					message: "Host is offline",
				});
		} else if (!activeHostUrl) {
			return t({
				message: "Host service is not running",
			});
		}
		// With the provider rows, a launch never falls back to no agent.
		const rows = providerRowsOn
			? providerRowsBlocker({ ready: rowsReady, rowCount: rowKeys.length })
			: null;
		if (rows === "loading") return t({ message: "Loading" });
		if (rows === "empty")
			return t({ message: "No installed agent can be opened as a chat" });
		return null;
	}, [
		providerRowsOn,
		rowsReady,
		rowKeys.length,
		isProjectPending,
		selectedProject,
		isSession,
		hostId,
		activeHostUrl,
		selectedRemoteHostPresence,
		t,
	]);

	const handleGoToSetup = useCallback(() => {
		if (!selectedProject?.id) return;
		const targetProjectId = selectedProject.id;
		closeModal();
		void navigate({
			to: "/settings/projects/$projectId",
			params: { projectId: targetProjectId },
			search: { hostId: hostId ?? undefined },
		});
	}, [closeModal, hostId, navigate, selectedProject?.id]);

	// AI naming (title + branch) follows the project's naming instructions;
	// this is the jump from "where do these names come from?" to the setting.
	const handleGoToNamingInstructions = useCallback(() => {
		if (!selectedProject?.id) return;
		const targetProjectId = selectedProject.id;
		closeModal();
		void navigate({
			to: "/settings/projects/$projectId",
			params: { projectId: targetProjectId },
			search: {
				hostId: hostId ?? undefined,
				focus: "naming-instructions",
			},
		});
	}, [closeModal, hostId, navigate, selectedProject?.id]);

	const isStarting = isCreating;
	const submitInFlight = useRef(false);
	const handleSubmit = useCallback(() => {
		if (isStarting) return;
		if (needsSetup) {
			handleGoToSetup();
			return;
		}
		if (submitBlocker) {
			if (hostId === machineId && !activeHostUrl) {
				showHostServiceUnavailableToast(hostService, {
					action: "createWorkspace",
				});
			} else {
				toast.error(submitBlocker);
			}
			return;
		}
		// Until the Rust launch takes a login (step 7-13b), the picked one is made the default first.
		const entry = providerRowsOn
			? rowLaunch?.entry
			: providerList.find((item) => item.key === pickedLogin?.key);
		void submitOnEntry({
			latch: submitInFlight,
			entry,
			accounts: usageAccounts ?? [],
			setDefaultAccount,
			create: createWorkspace,
			onError: (error) => toast.error(errorMessage(error)),
		});
	}, [
		activeHostUrl,
		createWorkspace,
		providerList,
		providerRowsOn,
		rowLaunch,
		pickedLogin,
		usageAccounts,
		setDefaultAccount,
		isStarting,
		hostId,
		handleGoToSetup,
		hostService,
		machineId,
		needsSetup,
		submitBlocker,
	]);

	useEffect(() => {
		if (!isOpen) return;
		const handler = (e: KeyboardEvent) => {
			if (e.repeat || e.defaultPrevented) return;
			if (!isEnterSubmit(e, { requireMod: true })) return;
			e.preventDefault();
			handleSubmit();
		};
		window.addEventListener("keydown", handler);
		return () => window.removeEventListener("keydown", handler);
	}, [isOpen, handleSubmit]);

	const headerActions = (
		<>
			{selectedProject && !needsSetup && (
				<Tooltip>
					<TooltipTrigger asChild>
						<Button
							type="button"
							variant="ghost"
							size="icon"
							aria-label={t({
								message: "Update naming instructions",
							})}
							className="size-7 text-muted-foreground"
							onClick={handleGoToNamingInstructions}
						>
							<Settings2Icon className="size-4" />
						</Button>
					</TooltipTrigger>
					<TooltipContent>
						<Trans>Update naming instructions for {selectedProject.name}</Trans>
					</TooltipContent>
				</Tooltip>
			)}
			<PromptHistoryCommand
				onSelect={applyPrompt}
				tooltipLabel={t({
					message: "Previous prompts",
				})}
			>
				<Button
					type="button"
					variant="ghost"
					size="icon"
					aria-label={t({
						message: "Previous prompts",
					})}
					className="size-7 text-muted-foreground"
				>
					<HistoryIcon className="size-4" />
				</Button>
			</PromptHistoryCommand>
		</>
	);
	const samplePromptsList = (
		<SamplePrompts
			prompts={samplePrompts}
			onSelect={applyPrompt}
			onDismiss={handleDismissSamplePrompts}
			canDismiss={hasRealWorkspace}
		/>
	);
	const devicePicker = (
		<DevicePicker hostId={hostId} onSelectHostId={handleSelectHostId} />
	);
	const contextPickers = (
		<>
			<ProjectPickerPill
				selectedProject={selectedProject}
				projects={projects}
				isSessionSelected={isSession}
				isLoading={!areProjectsReady}
				onSelectProject={handleSelectProject}
			/>
			{linkedPR ? (
				<>
					<CheckoutPickerPill
						checkout="worktree"
						onSelectCheckout={() => {}}
						disabled
					/>
					<span className="flex items-center gap-1 text-xs text-muted-foreground">
						<LuGitPullRequest className="size-3 shrink-0" />
						<Trans>based off PR #{linkedPR.prNumber}</Trans>
					</span>
				</>
			) : isSession ? null : (
				<>
					<CheckoutPickerPill
						checkout={draft.checkout}
						onSelectCheckout={(checkout) => updateDraft({ checkout })}
					/>
					{draft.checkout === "worktree" && (
						<CompareBaseBranchPicker
							{...pickerProps}
							onChangeProjectLocation={handleGoToSetup}
						/>
					)}
				</>
			)}
		</>
	);
	const modePicker = pickerModes && (
		<ModePicker
			currentModeId={
				selectedMode ?? startModes?.defaultModeId ?? AGENT_DEFAULT_OPTION_ID
			}
			hiddenModeIds={startModes ? undefined : NO_HIDDEN_MODES}
			modes={pickerModes}
			onSelect={(modeId) =>
				setSelectedMode(
					modeId === AGENT_DEFAULT_OPTION_ID ||
						modeId === startModes?.defaultModeId
						? null
						: modeId,
				)
			}
		/>
	);
	const setupButton = needsSetup && (
		<Button
			type="button"
			variant="outline"
			size="sm"
			className="h-6 px-2 text-[11px] text-amber-500 hover:text-amber-500"
			onClick={handleGoToSetup}
		>
			<Trans>Set up project…</Trans>
		</Button>
	);

	if (isOrganonShell) {
		return (
			<ComposerDropZone className="absolute inset-0 z-40 flex flex-col overflow-y-auto bg-background">
				<div className="absolute top-2 right-2 z-10 flex items-center gap-0.5">
					{headerActions}
				</div>
				<div className="flex flex-1 flex-col items-center justify-center px-6 py-10">
					<h1 className="sr-only">
						<Trans>What should we build next?</Trans>
					</h1>
					<GitHubStarPill className="mb-6" reserveSpace />
					<div className="relative flex w-full max-w-[592px] flex-col gap-2.5">
						{/* Out of flow, below the block: the composer is centred on
						the screen and must not move when the suggestions go. */}
						<div className="absolute inset-x-0 top-full mt-3 flex flex-col items-start gap-2">
							<AnimatePresence initial={false}>
								{isPromptEmpty &&
									!samplePromptsPending &&
									!samplePromptsDismissed && (
										<motion.div
											key="sample-prompts"
											initial={{ opacity: 0, y: 12 }}
											animate={{ opacity: 1, y: 0 }}
											exit={{ opacity: 0, transition: { duration: 0 } }}
											transition={{
												type: "tween",
												duration: 0.15,
												ease: "easeOut",
											}}
											className="w-full"
										>
											{samplePromptsList}
										</motion.div>
									)}
							</AnimatePresence>
						</div>
						<div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 px-1">
							<div className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
								{contextPickers}
							</div>
							{devicePicker}
						</div>
						<ChatComposer
							layout="inline"
							allowEmptySubmit
							autoFocus
							draft={{
								segments: draft.promptDraft,
								attachments: draft.promptAttachments,
							}}
							disabled={needsSetup}
							key={`${resetKey}-${promptSeed}`}
							onDraftChange={({ segments, attachments }) =>
								updateDraft({
									promptDraft: segments,
									promptAttachments: attachments,
								})
							}
							onSubmit={() => {
								handleSubmit();
								return false;
							}}
							mentionProviders={mentionProviders}
							pending={isStarting}
							placeholder={t({ message: "Do anything in Organon" })}
						/>
						<div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 px-1">
							<div className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
								{modePicker}
							</div>
							<div className="flex shrink-0 items-center gap-1.5">
								{setupButton}
								{agentSwitcher && (
									<ModelPicker
										isDark={isDark}
										agentSwitcher={agentSwitcher}
										configOptions={pickerOptions}
										onOpenChange={setModelPickerOpen}
										onSelect={selectLaunchOption}
										open={modelPickerOpen}
									/>
								)}
							</div>
						</div>
					</div>
				</div>
			</ComposerDropZone>
		);
	}

	// ── Render ───────────────────────────────────────────────────────
	return (
		<ComposerDropZone className="absolute inset-0 z-40 flex flex-col items-center overflow-y-auto bg-background">
			<PageHeader
				className="sticky top-0 z-10 w-full bg-background"
				end={<div className="flex items-center gap-0.5">{headerActions}</div>}
			/>
			<div className="pointer-events-none absolute inset-x-0 top-1/2 flex -translate-y-1/2 flex-col items-center gap-8 [@media(max-height:640px)]:hidden">
				<OrganonIcon className="h-10 w-auto text-muted-foreground/70" />
				<h1 className="text-center text-3xl font-medium text-foreground/90">
					<Trans>What should we build next?</Trans>
				</h1>
				<GitHubStarPill className="pointer-events-auto" reserveSpace />
			</div>
			<div className="flex w-full flex-1 flex-col items-center justify-end px-6 pb-8">
				{/* On short windows the editor stops before the centred heading. */}
				<div className="relative flex w-full max-w-[592px] flex-col [--prompt-input-max-height:max(4.5rem,calc(50vh-16rem))]">
					<AnimatePresence initial={false}>
						{isPromptEmpty &&
							!samplePromptsPending &&
							!samplePromptsDismissed && (
								<motion.div
									key="sample-prompts"
									initial={{ opacity: 0, y: 12 }}
									animate={{ opacity: 1, y: 0 }}
									exit={{ opacity: 0, transition: { duration: 0 } }}
									transition={{
										type: "tween",
										duration: 0.15,
										ease: "easeOut",
									}}
									// In flow, not absolute: the heading above is the flex-1
									// spacer, so it absorbs this block's height and the composer
									// stays put. Positioning it out of flow let tall suggestion
									// sets overlap the heading instead.
									className="mb-1"
								>
									{samplePromptsList}
								</motion.div>
							)}
					</AnimatePresence>
					<ChatComposer
						allowEmptySubmit
						autoFocus
						draft={{
							segments: draft.promptDraft,
							attachments: draft.promptAttachments,
						}}
						disabled={needsSetup}
						key={`${resetKey}-${promptSeed}-${placeholderRoll}`}
						onDraftChange={({ segments, attachments }) =>
							updateDraft({
								promptDraft: segments,
								promptAttachments: attachments,
							})
						}
						onSubmit={() => {
							handleSubmit();
							return false;
						}}
						mentionProviders={mentionProviders}
						pending={isStarting}
						placeholder={promptPlaceholder}
						toolbar={modePicker}
						toolbarEnd={
							agentSwitcher && (
								<ModelPicker
									isDark={isDark}
									agentSwitcher={agentSwitcher}
									configOptions={pickerOptions}
									onOpenChange={setModelPickerOpen}
									onSelect={selectLaunchOption}
									open={modelPickerOpen}
								/>
							)
						}
					/>
					<div className="mt-2 flex items-center justify-between gap-2">
						<div className="flex min-w-0 flex-1 items-center gap-2">
							{devicePicker}
							{contextPickers}
						</div>
						{setupButton}
					</div>
				</div>
			</div>
		</ComposerDropZone>
	);
}
