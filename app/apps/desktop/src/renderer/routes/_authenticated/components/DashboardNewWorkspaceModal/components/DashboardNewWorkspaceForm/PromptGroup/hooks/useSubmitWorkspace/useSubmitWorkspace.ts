import { useLingui } from "@lingui/react/macro";
import { acpHarnessForPreset } from "@organon/chat/core";
import { draftText } from "@organon/chat-ui/PromptInput";
import { toast } from "@organon/ui/sonner";
import { useNavigate } from "@tanstack/react-router";
import { useCallback, useMemo, useRef, useState } from "react";
import { useResolveAcpChatEnabled } from "renderer/hooks/useAcpChatEnabled";
import { useActiveOrganizationId } from "renderer/hooks/useActiveOrganizationId";
import { useMatchRoute } from "renderer/hooks/useMatchRoute";
import { draftLinkedContext } from "renderer/routes/_authenticated/components/AgentComposer/utils/linkedContextChips";
import { useFilesPaneIntent } from "renderer/stores/files-pane-intent";
import type { NewWorkspacePromptContextApi } from "renderer/stores/new-workspace-prompt-context";
import { usePromptHistoryStore } from "renderer/stores/prompt-history";
import { useWorkspaceCreates } from "renderer/stores/workspace-creates";
import { useDashboardNewWorkspaceDraft } from "../../../../../DashboardNewWorkspaceDraftContext";
import type { WorkspaceCreateAgent } from "../../types";
import type { UseUploadAttachmentsApi } from "../useUploadAttachments";
import { resolveNames } from "./resolveNames";

interface Overrides {
	// shortcut: the cloud fields are no longer read (no cloud workspaces, D-80); they go with NewWorkspaceScreen's cloud flows in the next cloud part.
	cloudEnvironmentId?: string;
	cloudPrompt?: (typed: string) => string;
	ignoreDraft?: boolean;
	cloudAgent?: WorkspaceCreateAgent;
}

/**
 * Submits a workspace create against the new `workspaces.create` host
 * procedure. Attachment uploads run optimistically through `useUploadAttachments`
 * — submit only blocks on whatever uploads are still in flight, then dispatches
 * the create with the resulting `attachmentIds` on the agent launch sugar.
 */
export function useSubmitWorkspace(
	projectId: string | null,
	selectedAgent: WorkspaceCreateAgent,
	selectedPresetId: string | null,
	selectedModel: string | null,
	selectedEffort: string | null,
	selectedMode: string | null,
	uploadAttachments: UseUploadAttachmentsApi,
	promptContext: NewWorkspacePromptContextApi,
	// shortcut: unread since cloud workspaces left (D-80); the positional slot goes with NewWorkspaceScreen's cloud flows in the next cloud part.
	_cloudEnvironmentId: string | null = null,
	hostId: string | null = null,
	isSession = false,
) {
	const { t } = useLingui();
	const navigate = useNavigate();
	const matchRoute = useMatchRoute();
	const { closeAndResetDraft, draft } = useDashboardNewWorkspaceDraft();
	const prompt = draftText(draft.promptDraft);
	const { issues: linkedIssues, pr: linkedPR } = useMemo(
		() => draftLinkedContext(draft.promptDraft),
		[draft.promptDraft],
	);
	const { submit } = useWorkspaceCreates();
	const activeOrganizationId = useActiveOrganizationId();
	const resolveAcpChatEnabled = useResolveAcpChatEnabled();

	// Submit is reachable from Cmd+Enter, the editor's Enter handler, and the
	// create button, and it awaits uploads and prompt context before anything
	// observable changes, so without this latch a quick second
	// Cmd+Enter created a second workspace. Released in `finally` so a submit
	// that failed validation or errored can be retried.
	const inFlightRef = useRef(false);
	const [isSubmitting, setIsSubmitting] = useState(false);

	const submitWorkspaceInner = useCallback(
		async (overrides?: Overrides): Promise<boolean> => {
			if (!projectId && !isSession) {
				toast.error(
					t({
						message: "Select a project first",
					}),
				);
				return false;
			}
			if (isSession && linkedPR !== null) {
				toast.error(
					t({
						message: "Checking out a PR requires a project",
					}),
				);
				return false;
			}
			if (!activeOrganizationId) {
				toast.error(
					t({
						message: "No active organization",
					}),
				);
				return false;
			}

			if (!hostId) {
				toast.error(
					t({
						message: "No active host",
					}),
				);
				return false;
			}

			const ignoreDraft = overrides?.ignoreDraft === true;
			const { readyIds: attachmentIds, errors } = ignoreDraft
				? { readyIds: [], errors: [] }
				: await uploadAttachments.awaitUploads();
			if (errors.length > 0) {
				const first = errors[0];
				toast.error(
					first.filename
						? t({
								message: `Attachment upload failed (${first.filename}): ${first.message}`,
							})
						: t({
								message: `Attachment upload failed: ${first.message}`,
							}),
				);
				return false;
			}

			const { branchName, workspaceName } = ignoreDraft
				? { branchName: null, workspaceName: null }
				: resolveNames(draft);

			const isPrCheckout = linkedPR !== null;
			// A PR always needs its own worktree; otherwise the picker decides.
			const isLocalCheckout = !isPrCheckout && draft.checkout === "local";

			const linkedTaskId = linkedIssues.find(
				(issue) => issue.source === "internal" && issue.taskId,
			)?.taskId;

			const hasAnyContext =
				!!prompt.trim() ||
				linkedPR !== null ||
				linkedIssues.length > 0 ||
				attachmentIds.length > 0;
			const wantAgent = selectedAgent !== "none" && hasAnyContext;

			const finalPrompt = wantAgent
				? await promptContext.build({
						userPrompt: prompt,
						linkedPR: linkedPR,
						linkedIssues: linkedIssues,
						timeoutMs: 2000,
					})
				: null;

			const openAsChat =
				wantAgent &&
				Boolean(acpHarnessForPreset(selectedPresetId)) &&
				(await resolveAcpChatEnabled());
			const agents = wantAgent
				? [
						{
							agent: selectedAgent,
							prompt: finalPrompt ?? "",
							attachmentIds:
								attachmentIds.length > 0 ? attachmentIds : undefined,
							model: selectedModel ?? undefined,
							effort: openAsChat ? undefined : (selectedEffort ?? undefined),
							mode: selectedMode ?? undefined,
							...(openAsChat ? { surface: "chat" as const } : {}),
						},
					]
				: undefined;

			// PR path supplies a name (PR title) so the in-flight UI has
			// something to show immediately. Branch path leaves both `name`
			// and `branch` undefined when the user didn't type — a typed name
			// seeds the branch slug; otherwise the server creates with a
			// friendly random and AI-renames once names arrive.
			const prName = isPrCheckout
				? linkedPR?.title || `PR #${linkedPR?.prNumber}`
				: undefined;

			const trimmedPrompt = prompt.trim();
			const namingPrompt = openAsChat
				? (finalPrompt ?? trimmedPrompt).trim().slice(0, 20_000) || undefined
				: !wantAgent && trimmedPrompt
					? trimmedPrompt
					: undefined;
			const namingAgent = openAsChat ? selectedAgent : undefined;
			const workspaceId = crypto.randomUUID();
			const snapshot = isSession
				? {
						id: workspaceId,
						projectId: null,
						name: workspaceName ?? undefined,
						agents,
						namingPrompt,
						namingAgent,
					}
				: isLocalCheckout
					? {
							id: workspaceId,
							projectId: projectId as string,
							checkout: "local" as const,
							name: workspaceName ?? undefined,
							taskId: linkedTaskId,
							agents,
							namingPrompt,
							namingAgent,
						}
					: {
							id: workspaceId,
							projectId: projectId as string,
							name: isPrCheckout ? prName : (workspaceName ?? undefined),
							branch: isPrCheckout ? undefined : (branchName ?? undefined),
							skipBranchPrefix:
								!isPrCheckout &&
								branchName !== null &&
								draft.branchNameFromProvider
									? true
									: undefined,
							pr: isPrCheckout ? linkedPR?.prNumber : undefined,
							baseBranch: draft.baseBranch ?? undefined,
							taskId: linkedTaskId,
							agents,
							namingPrompt: isPrCheckout ? undefined : namingPrompt,
							namingAgent: isPrCheckout ? undefined : namingAgent,
						};

			if (trimmedPrompt) {
				usePromptHistoryStore.getState().recordPrompt(trimmedPrompt);
			}

			closeAndResetDraft();
			const { completed } = submit({ hostId, snapshot });
			// A project workspace opens on its files, with a chat in the agent
			// area beside them (D-66). An agent launched from the prompt brings
			// its own chat, so only a workspace without one gets an empty chat.
			if (!isSession) {
				useFilesPaneIntent
					.getState()
					.request(workspaceId, { openChat: !wantAgent });
			}
			void navigate({
				to: "/v2-workspace/$workspaceId",
				params: { workspaceId },
			}).catch((error) => {
				console.error("[useSubmitWorkspace] failed to open workspace", error);
			});

			const isViewingOptimisticWorkspace = () => {
				const workspaceMatch = matchRoute({
					to: "/v2-workspace/$workspaceId",
				});
				return (
					workspaceMatch !== false && workspaceMatch.workspaceId === workspaceId
				);
			};

			void completed.then((outcome) => {
				if (!outcome.ok) return;

				// The server can resolve the optimistic workspace to a different
				// canonical id; follow it only if we're still on the optimistic route.
				if (outcome.workspaceId === workspaceId) return;
				if (!isViewingOptimisticWorkspace()) return;
				useFilesPaneIntent
					.getState()
					.retarget(workspaceId, outcome.workspaceId);
				void navigate({
					to: "/v2-workspace/$workspaceId",
					params: { workspaceId: outcome.workspaceId },
					replace: true,
				}).catch((error) => {
					console.error(
						"[useSubmitWorkspace] failed to redirect workspace",
						error,
					);
				});
			});
			return true;
		},
		[
			activeOrganizationId,
			resolveAcpChatEnabled,
			selectedPresetId,
			closeAndResetDraft,
			draft,
			prompt,
			linkedIssues,
			linkedPR,
			isSession,
			matchRoute,
			hostId,
			navigate,
			projectId,
			promptContext,
			selectedAgent,
			selectedModel,
			selectedEffort,
			selectedMode,
			submit,
			t,
			uploadAttachments,
		],
	);

	const submitWorkspace = useCallback(
		async (overrides?: Overrides): Promise<boolean> => {
			if (inFlightRef.current) return false;
			inFlightRef.current = true;
			setIsSubmitting(true);
			try {
				return await submitWorkspaceInner(overrides);
			} finally {
				inFlightRef.current = false;
				setIsSubmitting(false);
			}
		},
		[submitWorkspaceInner],
	);

	// Spans the whole submit — pending uploads, the cloud environment lookup,
	// and the create itself — so the submit control reads busy for exactly the
	// window in which a second activation would be dropped.
	return { submitWorkspace, isCreating: isSubmitting };
}
