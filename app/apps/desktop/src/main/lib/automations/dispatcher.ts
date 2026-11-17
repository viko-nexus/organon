import type {
	AutomationRunErrorCode,
	AutomationSessionKind,
} from "@organon/local-db";
import {
	deduplicateBranchName,
	sanitizeBranchNameWithMaxLength,
	slugifyForBranch,
} from "@organon/shared/workspace-launch";
import type { AutomationRecord, AutomationStore } from "./automation-store";
import { HostCallError, type HostCaller } from "./host-caller";

export interface RunCause {
	triggerId: string | null;
	scheduledFor: Date;
}

export type DispatchOutcome =
	| { status: "dispatched"; runId: string }
	| {
			status: "dispatch_failed" | "skipped_offline";
			runId: string | null;
			error: string;
			errorCode: AutomationRunErrorCode | null;
	  }
	| { status: "conflict" };

interface AgentSession {
	kind: AutomationSessionKind;
	sessionId: string;
	terminalId?: string | null;
}

/** The prompt opens with what fired the run, as the cloud dispatcher wrote it. */
export function promptWithScheduleContext(
	prompt: string,
	cause: RunCause & { automationId: string },
	now: Date,
): string {
	const info = {
		automationId: cause.automationId,
		triggerId: cause.triggerId,
		triggerContext: {
			schedule: { scheduledFor: cause.scheduledFor.toISOString() },
		},
	};
	return [
		"<automation_trigger_info>",
		JSON.stringify(info, null, 2),
		"</automation_trigger_info>",
		`<timestamp>${now.toUTCString()}</timestamp>`,
		"",
		prompt,
	].join("\n");
}

export function automationBranchName(name: string, now: Date): string {
	const timestamp = now.toISOString().slice(0, 19).replace(/[T:]/g, "-");
	const slug = slugifyForBranch(name, 30);
	return deduplicateBranchName(
		sanitizeBranchNameWithMaxLength(
			slug ? `${slug}-${timestamp}` : `automation-${timestamp}`,
			60,
		),
		[],
	);
}

function classify(error: unknown): AutomationRunErrorCode | null {
	if (!(error instanceof HostCallError)) return null;
	if (error.message.includes("No host agent config matching")) {
		return "agent_not_found";
	}
	if (error.status === 404 && error.message.includes("not found")) {
		return "workspace_not_found";
	}
	return null;
}

function isMissingWorkspace(error: unknown, workspaceId: string): boolean {
	return (
		error instanceof HostCallError &&
		error.status === 404 &&
		error.message.includes(workspaceId)
	);
}

/**
 * Starts automation runs on this machine's host service: the local port of
 * the cloud dispatcher (packages/trpc/src/router/automation/dispatch.ts),
 * without the relay. Every run it inserts is settled before it returns.
 */
export function createAutomationDispatcher({
	store,
	host,
	machineId,
	chatEnabled,
	now = () => new Date(),
}: {
	store: AutomationStore;
	/** Null when the host service is not running; may wait for it to start. */
	host: () => Promise<HostCaller | null>;
	machineId: () => string | null;
	chatEnabled: () => boolean;
	now?: () => Date;
}) {
	const createWorkspace = async (
		caller: HostCaller,
		automation: AutomationRecord,
	): Promise<string> => {
		const name = automation.name.slice(0, 100);
		const tags = automation.tags.length > 0 ? { tags: automation.tags } : {};
		if (automation.v2ProjectId === null) {
			const created = await caller.mutation<{ workspace: { id: string } }>(
				"workspaces.createSession",
				{ name, ...tags },
			);
			return created.workspace.id;
		}
		const created = await caller.mutation<{ workspace: { id: string } }>(
			"workspaces.create",
			{
				projectId: automation.v2ProjectId,
				name,
				branch: automationBranchName(automation.name, now()),
				...tags,
			},
		);
		return created.workspace.id;
	};

	const startAgent = async (
		caller: HostCaller,
		args: {
			workspaceId: string;
			agent: string;
			prompt: string;
			previous?: {
				chatSessionId: string | null;
				terminalSessionId: string | null;
			};
		},
	): Promise<AgentSession> => {
		const continueTerminalId = args.previous?.terminalSessionId ?? undefined;
		const agentsRun = async (surface?: "chat"): Promise<AgentSession> => {
			const output = await caller.mutation<{
				sessionId: string;
				chatSessionId?: string | null;
			}>("agents.run", {
				workspaceId: args.workspaceId,
				agent: args.agent,
				prompt: args.prompt,
				...(continueTerminalId ? { continueTerminalId } : {}),
				...(surface ? { surface } : {}),
			});
			return output.chatSessionId
				? {
						kind: "chat",
						sessionId: output.chatSessionId,
						terminalId: output.sessionId,
					}
				: { kind: "terminal", sessionId: output.sessionId };
		};
		if (!chatEnabled()) return agentsRun();

		const { supported } = await caller.query<{ supported: boolean }>(
			"sessions.capabilities",
			{ agent: args.agent },
		);
		if (!supported) return agentsRun();
		const continueSessionId = args.previous?.chatSessionId ?? undefined;
		if (!continueSessionId && continueTerminalId) return agentsRun("chat");
		const created = await caller.mutation<{
			sessionId: string;
			terminalId?: string | null;
		}>("sessions.create", {
			workspaceId: args.workspaceId,
			agent: args.agent,
			prompt: args.prompt,
			...(continueSessionId ? { continueSessionId } : {}),
		});
		await caller
			.mutation("panes.newTab", {
				workspaceId: args.workspaceId,
				sessionId: created.sessionId,
			})
			.catch((error: unknown) => {
				console.warn("[automations] could not open the chat tab:", error);
			});
		return {
			kind: "chat",
			sessionId: created.sessionId,
			terminalId: created.terminalId ?? null,
		};
	};

	const fail = (
		automation: AutomationRecord,
		cause: RunCause,
		status: "dispatch_failed" | "skipped_offline",
		error: string,
		errorCode: AutomationRunErrorCode,
	): DispatchOutcome => {
		const run = store.startRun({
			automationId: automation.id,
			title: automation.name,
			triggerId: cause.triggerId,
			scheduledFor: cause.scheduledFor.getTime(),
			hostId: machineId(),
			status,
			error,
			errorCode,
		});
		return { status, runId: run?.id ?? null, error, errorCode };
	};

	return {
		/** Records a run that was due while Organon was not running. */
		recordMissed(automation: AutomationRecord, cause: RunCause): void {
			fail(
				automation,
				cause,
				"skipped_offline",
				"Organon was not running when this run was due",
				"host_offline",
			);
		},

		async dispatch(
			automation: AutomationRecord,
			cause: RunCause,
		): Promise<DispatchOutcome> {
			if (automation.prompt.trim().length === 0) {
				return fail(
					automation,
					cause,
					"dispatch_failed",
					"automation has no instructions",
					"no_instructions",
				);
			}
			const caller = await host();
			if (!caller) {
				return fail(
					automation,
					cause,
					"skipped_offline",
					"the host service is not running",
					"host_offline",
				);
			}
			const run = store.startRun({
				automationId: automation.id,
				title: automation.name,
				triggerId: cause.triggerId,
				scheduledFor: cause.scheduledFor.getTime(),
				hostId: machineId(),
				status: "dispatching",
			});
			if (!run) return { status: "conflict" };

			let workspaceId: string | null = null;
			try {
				const prompt = promptWithScheduleContext(
					automation.prompt,
					{ ...cause, automationId: automation.id },
					now(),
				);
				const pinned = automation.v2WorkspaceId;
				const freshWorkspace = async () => {
					const created = await createWorkspace(caller, automation);
					workspaceId = created;
					if (automation.reuseWorkspace) {
						store.setPinnedWorkspace(automation.id, created);
					}
					return created;
				};
				const previous =
					automation.continueAgentSession && pinned
						? store.previousSession(automation.id, pinned)
						: undefined;
				workspaceId = pinned ?? (await freshWorkspace());

				let session: AgentSession;
				try {
					session = await startAgent(caller, {
						workspaceId,
						agent: automation.agent,
						prompt,
						previous: workspaceId === pinned ? previous : undefined,
					});
				} catch (error) {
					if (!pinned || !isMissingWorkspace(error, pinned)) throw error;
					store.setPinnedWorkspace(automation.id, null);
					session = await startAgent(caller, {
						workspaceId: await freshWorkspace(),
						agent: automation.agent,
						prompt,
					});
				}

				store.finishRun(run.id, {
					status: "dispatched",
					v2WorkspaceId: workspaceId,
					sessionKind: session.kind,
					chatSessionId: session.kind === "chat" ? session.sessionId : null,
					terminalSessionId:
						session.kind === "chat"
							? (session.terminalId ?? null)
							: session.sessionId,
					dispatchedAt: now().getTime(),
				});
				return { status: "dispatched", runId: run.id };
			} catch (error) {
				const message = `dispatch: ${error instanceof Error ? error.message : "unknown error"}`;
				const errorCode = classify(error);
				store.finishRun(run.id, {
					status: "dispatch_failed",
					v2WorkspaceId: workspaceId,
					error: message,
					errorCode,
				});
				return {
					status: "dispatch_failed",
					runId: run.id,
					error: message,
					errorCode,
				};
			}
		},
	};
}

export type AutomationDispatcher = ReturnType<
	typeof createAutomationDispatcher
>;
