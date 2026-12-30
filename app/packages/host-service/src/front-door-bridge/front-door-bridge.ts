import { backgroundTaskSchema } from "@organon/chat/protocol";
import type { ChatCheckpoints } from "@organon/chat-runtime";
import { AGENT_IDENTITY_IDS } from "@organon/shared/agent-catalog";
import type { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { z } from "zod";
import { createResolveCwd } from "../chat-agents";
import type { ChatAgentBridge } from "../chat-v3";
import type { HostDb } from "../db";
import type { EventBus, GitWatcher, ServerMessage } from "../events";
import { chatPortTerminalIds, portManager } from "../ports/port-manager";
import {
	emitProjectChanged,
	getLocalProject,
} from "../projects/local-project-store";
import type { HostAuthProvider } from "../providers/host-auth";
import { broadcastTagFolderScope } from "../tag-folders";
import {
	type TerminalAgentBinding,
	TerminalAgentStore,
} from "../terminal-agents";
import { gitStatusStore } from "../trpc/router/git/utils/git-status-store";
import { fanOutAgentLifecycle } from "../trpc/router/notifications/fan-out-agent-lifecycle";
import {
	provisionClaudeAccount,
	provisionCodexAccount,
} from "../trpc/router/usage/account-provisioning";
import { captureSessionAccount } from "../trpc/router/usage/session-account/session-account";
import {
	claimWorkspaceDestroy,
	holdsWorkspaceDestroy,
	releaseWorkspaceDestroy,
} from "../trpc/router/workspace-cleanup";
import {
	type AgentLaunchResult,
	agentLaunchSchema,
	dispatchSugarAgents,
} from "../trpc/router/workspace-creation/shared/dispatch-agents";
import { scheduleWorkspaceNaming } from "../trpc/router/workspace-creation/utils/workspace-naming-job";
import type { HostServiceContext } from "../types";
import {
	emitLocalWorkspaceDeleted,
	emitWorkspaceChanged,
	getLocalWorkspace,
} from "../workspaces/local-workspace-store";
import {
	keepWorkspaceBranch,
	setWorkspaceNamingState,
} from "../workspaces/workspace-naming-state";
import {
	cancelAndWaitWorkspaceTitleCommit,
	cancelWorkspaceTitleJob,
} from "../workspaces/workspace-title-jobs";

const id = z.string().min(1).max(200);

const agentIdSchema = z.enum(AGENT_IDENTITY_IDS);

/** A terminal agent's hook the Rust host recorded (`hook.rs` there, 6-4d-4b). */
const agentLifecycleSchema = z.object({
	workspaceId: id,
	eventType: z.enum([
		"Start",
		"Stop",
		"PermissionRequest",
		"Failed",
		"Attached",
		"Detached",
	]),
	terminalId: id,
	agent: z
		.object({
			agentId: z.string(),
			sessionId: z.string().optional(),
			definitionId: z.string().optional(),
		})
		.optional(),
	preview: z.string().optional(),
	occurredAt: z.number(),
});

/** A chat the Rust host runs, as `chat_report.rs` there wants the sidebar to show it. */
const chatEventSchema = z.object({
	workspaceId: id,
	/** The chat started, stopped, or got a new title or state. */
	listingChanged: z.boolean(),
	terminal: z
		.object({
			id,
			/** The chat the terminal shows now; null for none. */
			chat: z
				.object({
					sessionId: id,
					agentId: agentIdSchema,
					agentSessionId: id,
					pid: z.number().int().positive().nullable(),
					eventType: z.enum([
						"Attached",
						"Start",
						"PermissionRequest",
						"Stop",
						"Failed",
					]),
					at: z.number(),
					queuedPrompts: z.number().int().nonnegative(),
					backgroundTasks: z.array(backgroundTaskSchema),
				})
				.nullable(),
			/** It takes the terminal from a chat this process runs there. */
			started: z.boolean().optional(),
			/** The account the agent signs in with; null for one without accounts. */
			login: z
				.object({ agent: id, profile: z.string(), apiKey: z.boolean() })
				.nullish(),
			/**
			 * The login's account, captured by the Rust host (7-11c-3); null when it found none.
			 * Absent when this process captures it.
			 */
			account: z
				.object({
					agent: z.enum(["claude", "codex"]),
					selection: z.string().nullable(),
					credentialKind: z.enum(["subscription", "api_key"]),
					identity: z.string(),
					directory: z.string().optional(),
					email: z.string().optional(),
				})
				.nullish(),
			/** Notifies, and names the workspace. */
			lifecycle: z
				.object({
					eventType: z.enum(["Start", "PermissionRequest", "Stop", "Failed"]),
					preview: z.string().optional(),
				})
				.nullish(),
		})
		.nullable(),
});

/** The worktree snapshots around a turn the Rust host runs, as its own chats take them. */
const checkpointSchema = z.discriminatedUnion("step", [
	z.object({ step: z.literal("capture") }),
	z.object({
		step: z.literal("turnStarted"),
		turnId: id,
		before: id.nullable(),
	}),
	z.object({
		step: z.literal("turnSettled"),
		turnId: id,
		/** The turn's first tool call, which finds the turn after a resume. */
		anchor: z
			.object({
				harnessSessionId: z.string().min(1),
				itemId: z.string().min(1),
			})
			.nullish(),
	}),
]);

const messageSchema = z.discriminatedUnion("kind", [
	z.object({
		kind: z.literal("project"),
		projectId: id,
		change: z.enum(["created", "updated", "deleted"]),
	}),
	z.object({
		kind: z.literal("workspace"),
		workspaceId: id,
		/** `deleted`: what `archiveLocalWorkspace` runs after its write (6-4e-3b). */
		change: z.enum(["created", "updated", "deleted"]),
	}),
	z.object({ kind: z.literal("gitStatus"), workspaceId: id }),
	/** A change the Rust host saw, for all that listen to this process's watcher. */
	z.object({
		kind: z.literal("gitChanged"),
		workspaceId: id,
		/** Left out when any file may have changed. */
		paths: z.array(z.string().min(1)).max(128).optional(),
	}),
	z.object({ kind: z.literal("cancelNaming"), workspaceId: id }),
	z.object({ kind: z.literal("branchChosen"), workspaceId: id }),
	/** What `updateLocalWorkspace` runs for a name the user typed: naming stops for good. */
	z.object({ kind: z.literal("nameChosen"), workspaceId: id }),
	/** A tag folder scope written: the event carries what `userId` sees, as for the original's own write. */
	z.object({
		kind: z.literal("tagFolders"),
		scope: id,
		userId: id.nullable(),
	}),
	z.object({ kind: z.literal("chat"), event: chatEventSchema }),
	z.object({
		kind: z.literal("checkpoint"),
		sessionId: id,
		workspaceId: id,
		checkpoint: checkpointSchema,
	}),
	z.object({ kind: z.literal("agentLifecycle"), event: agentLifecycleSchema }),
	z.object({
		kind: z.literal("agentBindingsChanged"),
		workspaceId: id,
		occurredAt: z.number(),
	}),
	z.object({
		kind: z.literal("agentBindings"),
		workspaceId: id,
		bindings: z
			.array(
				z
					.object({ terminalId: id, workspaceId: id, agentId: z.string() })
					.passthrough(),
			)
			.max(1000),
	}),
	z.object({
		kind: z.literal("terminalLifecycle"),
		event: z.union([
			z.object({
				workspaceId: id,
				terminalId: id,
				eventType: z.literal("exit"),
				exitCode: z.number(),
				signal: z.number(),
				occurredAt: z.number(),
			}),
			// A session the Rust host resumed into another terminal (phase 13, 6-4e-2c).
			z.object({
				workspaceId: id,
				terminalId: id,
				eventType: z.literal("resumed"),
				resumedTerminalId: id,
				label: z.string().max(1000),
				occurredAt: z.number(),
			}),
		]),
	}),
	/** What a create runs for a workspace it names by AI: the first naming attempt (6-4e-4c). */
	z.object({
		kind: z.literal("startNaming"),
		workspaceId: id,
		prompt: z.string().min(1),
		branch: id.nullable(),
		agent: id.nullable(),
	}),
	/** `workspace:create-settled` for an enqueued create the Rust host ran (6-4e-4c). */
	z.object({
		kind: z.literal("createSettled"),
		event: z.object({
			workspaceId: id,
			ok: z.boolean(),
			canonicalWorkspaceId: id.nullable(),
			projectId: id.nullable(),
			terminals: z
				.array(z.object({ terminalId: id, label: z.string().optional() }))
				.max(100),
			agents: z
				.array(
					z.union([
						z
							.object({
								ok: z.literal(true),
								kind: z.literal("terminal"),
								sessionId: id,
								label: z.string(),
								chatSessionId: id.optional(),
							})
							.passthrough(),
						z.object({ ok: z.literal(false), error: z.string() }),
					]),
				)
				.max(100),
			alreadyExists: z.boolean(),
			error: z.string().optional(),
			occurredAt: z.number(),
		}),
	}),
	z.object({
		kind: z.literal("portChanged"),
		eventType: z.enum(["add", "remove"]),
		port: z.object({
			port: z.number().int(),
			pid: z.number().int(),
			processName: z.string(),
			terminalId: id,
			workspaceId: id,
			detectedAt: z.number(),
			address: z.string(),
		}),
	}),
]);

export const bodySchema = z.object({
	messages: z.array(messageSchema).max(100),
	// The Rust host already sent the clients these messages' events (6-4e-5b).
	published: z.boolean().optional(),
});

/**
 * Keys already handled, so a bridge message or call the Rust host sends again
 * after a lost answer runs once. The oldest key goes first.
 */
function doneKeys(max: number) {
	const seen = new Set<string>();
	return {
		has: (key: string) => seen.has(key),
		add: (key: string) => {
			seen.add(key);
			if (seen.size > max) {
				const oldest = seen.values().next().value;
				if (oldest !== undefined) seen.delete(oldest);
			}
		},
	};
}

// A retry after the naming job finished must not name the workspace again.
const namingStarted = doneKeys(1000);
const settled = doneKeys(1000);

export type BridgeMessage = z.infer<typeof messageSchema>;

type TurnCheckpoints = Pick<
	ChatCheckpoints,
	"capture" | "turnStarted" | "turnSettled"
>;

/**
 * Runs, for a write the Rust host made, what the original runs after its own:
 * the same `project:changed` / `workspace:changed` broadcast, and the git
 * status mark (phase 13, wave 3-0). Rows are read here, after the Rust host
 * has committed, so the events carry what the database now holds.
 *
 * The workspace naming job lives in this process too (wave 3d). Before a
 * branch checkout or rename, `cancelNaming` cancels it and waits for a rename
 * it is committing, as `cancelAndWaitWorkspaceTitleCommit` does for the
 * original's own call. After a checkout, `branchChosen` runs what
 * `updateLocalWorkspace` runs for a branch the user chose: the job is
 * cancelled and naming may still retitle the workspace, never rename its
 * branch.
 */
export async function applyBridgeMessages(
	ctx: {
		db: HostDb;
		eventBus: EventBus;
		gitWatcher?: Pick<GitWatcher, "report">;
		chats?: BridgedChats;
		checkpoints?: TurnCheckpoints;
	},
	messages: BridgeMessage[],
	published = false,
): Promise<{
	applied: number;
	missing: string[];
	snapshot?: string;
}> {
	let applied = 0;
	let snapshot: string | null = null;
	const missing: string[] = [];
	// What runs here still runs; only the copy for the clients is the Rust host's.
	const quiet = (type: ServerMessage["type"], apply: () => void) =>
		published ? ctx.eventBus.withoutBroadcast(type, apply) : apply();
	for (const message of messages) {
		switch (message.kind) {
			case "project": {
				if (message.change === "deleted") {
					quiet("project:changed", () =>
						emitProjectChanged(ctx.eventBus, "deleted", message.projectId),
					);
					applied++;
					break;
				}
				const row = getLocalProject(ctx.db, message.projectId);
				if (!row) {
					missing.push(message.projectId);
					break;
				}
				quiet("project:changed", () =>
					emitProjectChanged(ctx.eventBus, message.change, row),
				);
				applied++;
				break;
			}
			case "workspace": {
				const row = getLocalWorkspace(ctx.db, message.workspaceId);
				const { change } = message;
				if (change === "deleted") {
					// A live row was not archived: dropping it from every list would be wrong.
					if (row && row.archivedAt == null) {
						missing.push(message.workspaceId);
						break;
					}
					quiet("workspace:changed", () =>
						emitLocalWorkspaceDeleted(ctx, { id: message.workspaceId }),
					);
					applied++;
					break;
				}
				if (!row) {
					missing.push(message.workspaceId);
					break;
				}
				quiet("workspace:changed", () =>
					emitWorkspaceChanged(ctx, change, row),
				);
				applied++;
				break;
			}
			case "gitStatus":
				gitStatusStore.recordChange(message.workspaceId, undefined);
				applied++;
				break;
			case "gitChanged":
				quiet("git:changed", () =>
					ctx.gitWatcher?.report({
						workspaceId: message.workspaceId,
						...(message.paths ? { paths: message.paths } : {}),
					}),
				);
				applied++;
				break;
			case "cancelNaming":
				await cancelAndWaitWorkspaceTitleCommit(ctx.db, message.workspaceId);
				applied++;
				break;
			case "branchChosen":
				cancelWorkspaceTitleJob(ctx.db, message.workspaceId);
				keepWorkspaceBranch(ctx.db, message.workspaceId);
				applied++;
				break;
			case "nameChosen":
				cancelWorkspaceTitleJob(ctx.db, message.workspaceId);
				setWorkspaceNamingState(ctx.db, message.workspaceId, null);
				applied++;
				break;
			case "tagFolders":
				quiet("tag-folders:changed", () =>
					broadcastTagFolderScope(
						{
							db: ctx.db,
							eventBus: ctx.eventBus,
							userId: message.userId ?? undefined,
						},
						message.scope,
					),
				);
				applied++;
				break;
			case "chat":
				if (ctx.chats && message.event.terminal) {
					showChat(
						ctx.chats,
						message.event.workspaceId,
						message.event.terminal,
					);
				}
				if (message.event.listingChanged && !published) {
					ctx.eventBus.broadcastChatSessionsChanged({
						workspaceId: message.event.workspaceId,
						occurredAt: Date.now(),
					});
				}
				applied++;
				break;
			case "checkpoint": {
				const { workspaceId, sessionId, checkpoint } = message;
				if (!getLocalWorkspace(ctx.db, workspaceId)) {
					missing.push(workspaceId);
					break;
				}
				if (ctx.checkpoints) {
					const cwd = createResolveCwd(ctx.db)(workspaceId);
					snapshot = await applyCheckpoint(
						ctx.checkpoints,
						{ cwd, sessionId },
						checkpoint,
					);
				}
				applied++;
				break;
			}
			// The Rust host's terminals (6-4d-4b): what this process runs after
			// its own terminal agents' hooks, exits and ports.
			case "agentLifecycle":
				if (ctx.chats) {
					const chats = ctx.chats;
					quiet("agent:lifecycle", () =>
						fanOutAgentLifecycle(
							chats.ctx,
							message.event as Parameters<typeof fanOutAgentLifecycle>[1],
							{ touch: !chats.rustActivity },
						),
					);
				}
				applied++;
				break;
			case "agentBindingsChanged":
				if (!published) {
					ctx.eventBus.broadcastAgentBindingsChanged({
						workspaceId: message.workspaceId,
						occurredAt: message.occurredAt,
					});
				}
				applied++;
				break;
			case "agentBindings":
				ctx.chats?.ctx.terminalAgentStore.replaceTerminalBindings(
					message.workspaceId,
					message.bindings as unknown as TerminalAgentBinding[],
				);
				applied++;
				break;
			case "terminalLifecycle":
				quiet("terminal:lifecycle", () =>
					ctx.eventBus.broadcastTerminalLifecycle(message.event),
				);
				applied++;
				break;
			case "startNaming": {
				const { workspaceId, prompt, branch, agent } = message;
				const row = getLocalWorkspace(ctx.db, workspaceId);
				if (!row || row.archivedAt != null) {
					missing.push(workspaceId);
					break;
				}
				if (!namingStarted.has(workspaceId)) {
					setWorkspaceNamingState(ctx.db, workspaceId, {
						prompt,
						attempts: 0,
						branch,
						agent,
					});
					if (ctx.chats) {
						scheduleWorkspaceNaming(ctx.chats.ctx, workspaceId);
						namingStarted.add(workspaceId);
					}
				}
				applied++;
				break;
			}
			case "createSettled": {
				const { event } = message;
				const key = `${event.workspaceId}:${event.occurredAt}`;
				if (!settled.has(key)) {
					if (!published) ctx.eventBus.broadcastWorkspaceCreateSettled(event);
					settled.add(key);
				}
				applied++;
				break;
			}
			case "portChanged":
				if (!published) {
					ctx.eventBus.broadcastPortChanged({
						eventType: message.eventType,
						port: message.port,
					});
				}
				applied++;
				break;
		}
	}
	return {
		applied,
		missing,
		...(snapshot ? { snapshot } : {}),
	};
}

/**
 * The calls `sessionCheckpoints` makes for a chat this process runs. Only a
 * snapshot is waited for: the turns' own git work goes on behind the answer.
 */
async function applyCheckpoint(
	checkpoints: TurnCheckpoints,
	chat: { cwd: string; sessionId: string },
	checkpoint: z.infer<typeof checkpointSchema>,
): Promise<string | null> {
	const failed = (error: unknown) =>
		console.warn("[front-door-bridge] checkpoint failed", error);
	switch (checkpoint.step) {
		case "capture":
			return checkpoints.capture(chat).catch((error: unknown) => {
				failed(error);
				return null;
			});
		case "turnStarted": {
			const { turnId, before } = checkpoint;
			void checkpoints.turnStarted({ ...chat, turnId, before }).catch(failed);
			return null;
		}
		case "turnSettled": {
			const { turnId, anchor } = checkpoint;
			void checkpoints
				.turnSettled({ ...chat, turnId, ...(anchor ? { anchor } : {}) })
				.catch(failed);
			return null;
		}
	}
}

/** Where the Rust host's chats are shown, next to the ones this process runs. */
interface BridgedChats {
	ctx: HostServiceContext;
	nodeChats: Pick<ChatAgentBridge, "rustChat">;
	/** `ORGANON_NEXT_ACTIVITY=1`: the Rust host stamps the activity of its own agents (7-11a). */
	rustActivity?: boolean;
	/**
	 * `ORGANON_NEXT_CHAT_BINDINGS=1`: the Rust host writes its chats' bindings and ports into its
	 * own layer (7-11b); this process keeps only its copy, for its readers.
	 */
	rustChatBindings?: boolean;
}

type ShownTerminal = NonNullable<z.infer<typeof chatEventSchema>["terminal"]>;

/**
 * Puts in the terminal's place what the Rust host says it shows. A `replay`, once a chat of this
 * process gave the terminal back, also writes the Rust host's copy: its own message came while
 * this process held the terminal, and the release ended that copy.
 */
function showChat(
	chats: BridgedChats,
	workspaceId: string,
	terminal: ShownTerminal,
	replay = false,
): void {
	const { ctx, nodeChats } = chats;
	const { id: terminalId, chat, started = false, login, lifecycle } = terminal;
	const again = () =>
		showChat(
			chats,
			workspaceId,
			{
				...terminal,
				started: true,
				lifecycle: null,
			},
			true,
		);
	if (nodeChats.rustChat(terminalId, chat && again, started)) return;
	const store = ctx.terminalAgentStore;
	const shown = store.getChat(terminalId)?.chatSessionId;
	const changed = () =>
		ctx.eventBus.broadcastAgentBindingsChanged({
			workspaceId,
			occurredAt: Date.now(),
		});
	// `handTerminalsToRust` patches the instance to also write to the Rust host; the class's own
	// methods write this process's copy only.
	const rustWritesOwn = chats.rustChatBindings && !replay;
	const copy = rustWritesOwn
		? {
				recordChatEvent:
					TerminalAgentStore.prototype.recordChatEvent.bind(store),
				updateChat: TerminalAgentStore.prototype.updateChat.bind(store),
				endChat: TerminalAgentStore.prototype.endChat.bind(store),
			}
		: store;
	if (!chat) {
		chatPortTerminalIds.delete(terminalId);
		if (!rustWritesOwn) portManager.unregisterSession(terminalId);
		copy.endChat(terminalId);
		changed();
		return;
	}
	const { agentId, agentSessionId, sessionId, at } = chat;
	chatPortTerminalIds.add(terminalId);
	if (!rustWritesOwn)
		portManager.upsertSession(terminalId, workspaceId, chat.pid);
	copy.recordChatEvent({
		terminalId,
		workspaceId,
		eventType: chat.eventType,
		agentId,
		agentSessionId,
		chatSessionId: sessionId,
		occurredAt: at,
	});
	copy.updateChat(terminalId, {
		backgroundTasks: chat.backgroundTasks,
		queuedPrompts: chat.queuedPrompts,
	});
	if (lifecycle) {
		fanOutAgentLifecycle(
			ctx,
			{
				workspaceId,
				terminalId,
				agent: { agentId, sessionId: agentSessionId },
				...lifecycle,
				occurredAt: at,
			},
			{ touch: !chats.rustActivity },
		);
	} else {
		changed();
	}
	if (!login || shown === sessionId) return;
	if (terminal.account !== undefined) {
		if (!terminal.account) return;
		copy.updateChat(terminalId, { account: terminal.account });
		changed();
		return;
	}
	void captureSessionAccount(login.agent, login.profile, login.apiKey)
		.then((account) => {
			if (!account || store.getChat(terminalId)?.chatSessionId !== sessionId)
				return;
			store.updateChat(terminalId, { account });
			changed();
		})
		.catch(() => undefined);
}

/**
 * `POST /front-door/bridge`: the Rust host's way to the event bus, the git
 * status cache and the workspace naming jobs, which this process owns until
 * they move (waves 4 and 6). It goes when host-service retires (phase 13).
 */
export function registerFrontDoorBridge({
	app,
	db,
	eventBus,
	gitWatcher,
	hostAuth,
	chats,
	checkpoints,
	provisionAccount = (agent, dir) =>
		agent === "claude"
			? provisionClaudeAccount(dir)
			: provisionCodexAccount(dir),
}: {
	app: Hono;
	db: HostDb;
	eventBus: EventBus;
	gitWatcher?: Pick<GitWatcher, "report">;
	hostAuth: HostAuthProvider;
	chats?: BridgedChats;
	checkpoints?: TurnCheckpoints;
	provisionAccount?: (agent: "claude" | "codex", dir: string) => Promise<void>;
}): void {
	app.post(
		"/front-door/bridge",
		bodyLimit({ maxSize: 1024 * 1024 }),
		async (c) => {
			if (!(await hostAuth.validate(c.req.raw))) {
				return c.json({ error: "Unauthorized" }, 401);
			}
			const parsed = bodySchema.safeParse(await c.req.json().catch(() => null));
			if (!parsed.success) return c.json({ error: "Invalid body" }, 400);
			return c.json(
				await applyBridgeMessages(
					{ db, eventBus, gitWatcher, chats, checkpoints },
					parsed.data.messages,
					parsed.data.published,
				),
			);
		},
	);

	// `captureSessionAccount` for a terminal agent the Rust host records
	// (6-4d-4b), answered the way a tRPC call is.
	const sessionAccountSchema = z.object({
		agentId: z.string().nullable(),
		profile: z.string(),
		apiKey: z.boolean(),
	});
	app.post(
		"/front-door/session-account",
		bodyLimit({ maxSize: 64 * 1024 }),
		async (c) => {
			if (!(await hostAuth.validate(c.req.raw))) {
				return c.json({ error: "Unauthorized" }, 401);
			}
			const parsed = sessionAccountSchema.safeParse(
				await c.req.json().catch(() => null),
			);
			if (!parsed.success) return c.json({ error: "Invalid body" }, 400);
			const { agentId, profile, apiKey } = parsed.data;
			const account = await captureSessionAccount(
				agentId ?? undefined,
				profile,
				apiKey,
			).catch(() => undefined);
			return c.json({ result: { data: account ?? null } });
		},
	);

	// One selected account's provisioning at host start, which the Rust host
	// hands here when it does not provision that profile alike (6-3e-b): as
	// `provisionSelectedAccounts` does, with no discovery check.
	const provisionAccountSchema = z.object({
		agent: z.enum(["claude", "codex"]),
		dir: z.string().min(1),
	});
	app.post(
		"/front-door/provision-account",
		bodyLimit({ maxSize: 64 * 1024 }),
		async (c) => {
			if (!(await hostAuth.validate(c.req.raw))) {
				return c.json({ error: "Unauthorized" }, 401);
			}
			const parsed = provisionAccountSchema.safeParse(
				await c.req.json().catch(() => null),
			);
			if (!parsed.success) return c.json({ error: "Invalid body" }, 400);
			try {
				await provisionAccount(parsed.data.agent, parsed.data.dir);
				return c.json({ result: { data: { error: null } } });
			} catch (error) {
				const message = error instanceof Error ? error.message : String(error);
				return c.json({ error: { message } }, 500);
			}
		},
	);

	// What a workspace delete the Rust host runs needs from this process
	// (6-4e-3b), answered the way a tRPC call is.
	const workspaceDeleteSchema = z.discriminatedUnion("action", [
		z.object({
			action: z.literal("claim"),
			workspaceId: id,
			claim: id,
			kind: z.enum(["delete", "restore"]).default("delete"),
		}),
		z.object({ action: z.literal("check"), workspaceId: id, claim: id }),
		z.object({ action: z.literal("release"), workspaceId: id, claim: id }),
		z.object({ action: z.literal("closeChats"), workspaceId: id }),
	]);
	app.post(
		"/front-door/workspace-delete",
		bodyLimit({ maxSize: 64 * 1024 }),
		async (c) => {
			if (!(await hostAuth.validate(c.req.raw))) {
				return c.json({ error: "Unauthorized" }, 401);
			}
			const parsed = workspaceDeleteSchema.safeParse(
				await c.req.json().catch(() => null),
			);
			if (!parsed.success) return c.json({ error: "Invalid body" }, 400);
			const input = parsed.data;
			switch (input.action) {
				case "claim":
					return c.json({
						result: {
							data: claimWorkspaceDestroy(
								input.workspaceId,
								input.claim,
								undefined,
								input.kind,
							),
						},
					});
				case "check":
					return c.json({
						result: {
							data: {
								held: holdsWorkspaceDestroy(input.workspaceId, input.claim),
							},
						},
					});
				case "release":
					return c.json({
						result: {
							data: {
								released: releaseWorkspaceDestroy(
									input.workspaceId,
									input.claim,
								),
							},
						},
					});
				case "closeChats":
					try {
						await chats?.ctx.runtime.closeChats?.(input.workspaceId);
						return c.json({ result: { data: { error: null } } });
					} catch (error) {
						const message =
							error instanceof Error ? error.message : String(error);
						return c.json({ result: { data: { error: message } } });
					}
			}
		},
	);

	// The first agents a create the Rust host runs asks for (6-4e-4c): chats
	// run in this process's chat runtime. A call sent again with the same
	// `launchId` answers what the first one launched, and launches nothing.
	const workspaceCreateSchema = z.object({
		action: z.literal("launchAgents"),
		workspaceId: id,
		launchId: id,
		launches: z.array(agentLaunchSchema).max(20),
	});
	// shortcut: only the last 100 launches are kept; a retry comes within seconds.
	const launched = new Map<string, Promise<AgentLaunchResult[]>>();
	app.post(
		"/front-door/workspace-create",
		bodyLimit({ maxSize: 1024 * 1024 }),
		async (c) => {
			if (!(await hostAuth.validate(c.req.raw))) {
				return c.json({ error: "Unauthorized" }, 401);
			}
			const parsed = workspaceCreateSchema.safeParse(
				await c.req.json().catch(() => null),
			);
			if (!parsed.success) return c.json({ error: "Invalid body" }, 400);
			if (!chats) {
				return c.json({ error: { message: "No agent runtime here" } }, 503);
			}
			const { workspaceId, launchId, launches } = parsed.data;
			const key = `${workspaceId}:${launchId}`;
			let agents = launched.get(key);
			if (!agents) {
				agents = dispatchSugarAgents(chats.ctx, workspaceId, launches);
				launched.set(key, agents);
				const oldest = launched.keys().next().value;
				if (launched.size > 100 && oldest !== undefined)
					launched.delete(oldest);
			}
			return c.json({ result: { data: { agents: await agents } } });
		},
	);
}
