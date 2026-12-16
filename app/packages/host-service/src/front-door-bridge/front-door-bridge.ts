import { envelopeSchema, isDurableEnvelope } from "@organon/chat/protocol";
import type { ChatCheckpoints } from "@organon/chat-runtime";
import type { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { z } from "zod";
import { type ChatAgentBridge, createResolveCwd } from "../chat-v3";
import type { HostDb } from "../db";
import type { EventBus } from "../events";
import type { MemoryReviewer } from "../memory/runner";
import {
	emitProjectChanged,
	getLocalProject,
} from "../projects/local-project-store";
import type { HostAuthProvider } from "../providers/host-auth";
import { broadcastTagFolderScope } from "../tag-folders";
import { gitStatusStore } from "../trpc/router/git/utils/git-status-store";
import { captureSessionAccount } from "../trpc/router/usage/session-account/session-account";
import {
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

/** What a chat the Rust host runs did, for `createChatAgentBridge` (phase 20). */
const chatEventSchema = z.discriminatedUnion("type", [
	z.object({
		type: z.literal("started"),
		sessionId: id,
		workspaceId: id,
		harness: id,
		terminalId: id.nullable(),
		resumed: id.nullable(),
		/** The account the agent signs in with; null for one without accounts. */
		login: z
			.object({ agent: id, profile: z.string(), apiKey: z.boolean() })
			.nullable(),
		pid: z.number().int().positive().nullable(),
	}),
	z.object({
		type: z.literal("published"),
		workspaceId: id,
		queued: z.number().int().nonnegative(),
		envelope: envelopeSchema,
	}),
	z.object({
		type: z.literal("stopped"),
		sessionId: id,
		workspaceId: id,
	}),
]);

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
		change: z.enum(["created", "updated"]),
	}),
	z.object({ kind: z.literal("gitStatus"), workspaceId: id }),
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
	/** Reviews a chat the Rust host runs for the owner's memory; answered when it ends. */
	z.object({ kind: z.literal("memoryReview"), sessionId: id }),
]);

const bodySchema = z.object({ messages: z.array(messageSchema).max(100) });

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
		chatAgents?: ChatAgentBridge;
		checkpoints?: TurnCheckpoints;
		memoryReviewer?: Pick<MemoryReviewer, "reviewNow">;
	},
	messages: BridgeMessage[],
): Promise<{
	applied: number;
	missing: string[];
	memoryUpdates?: number;
	snapshot?: string;
}> {
	let applied = 0;
	let snapshot: string | null = null;
	let memoryUpdates: number | undefined;
	const missing: string[] = [];
	for (const message of messages) {
		switch (message.kind) {
			case "project": {
				if (message.change === "deleted") {
					emitProjectChanged(ctx.eventBus, "deleted", message.projectId);
					applied++;
					break;
				}
				const row = getLocalProject(ctx.db, message.projectId);
				if (!row) {
					missing.push(message.projectId);
					break;
				}
				emitProjectChanged(ctx.eventBus, message.change, row);
				applied++;
				break;
			}
			case "workspace": {
				const row = getLocalWorkspace(ctx.db, message.workspaceId);
				if (!row) {
					missing.push(message.workspaceId);
					break;
				}
				emitWorkspaceChanged(ctx, message.change, row);
				applied++;
				break;
			}
			case "gitStatus":
				gitStatusStore.recordChange(message.workspaceId, undefined);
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
				broadcastTagFolderScope(
					{
						db: ctx.db,
						eventBus: ctx.eventBus,
						userId: message.userId ?? undefined,
					},
					message.scope,
				);
				applied++;
				break;
			case "chat":
				if (ctx.chatAgents) applyChatEvent(ctx.chatAgents, message.event);
				if (listingChanged(message.event)) {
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
			case "memoryReview":
				memoryUpdates = await ctx.memoryReviewer?.reviewNow(message.sessionId);
				applied++;
				break;
		}
	}
	return {
		applied,
		missing,
		...(memoryUpdates === undefined ? {} : { memoryUpdates }),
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

type ChatEvent = z.infer<typeof chatEventSchema>;

function listingChanged(event: ChatEvent): boolean {
	return (
		event.type !== "published" ||
		(isDurableEnvelope(event.envelope) &&
			event.envelope.event.type === "session")
	);
}

/** The calls a chat this process runs makes through its `LiveSessionObserver`. */
function applyChatEvent(agents: ChatAgentBridge, event: ChatEvent): void {
	switch (event.type) {
		case "started":
			agents.started({
				sessionId: event.sessionId,
				scopeId: event.workspaceId,
				harness: event.harness,
				cwd: "",
				...(event.terminalId ? { terminalId: event.terminalId } : {}),
				...(event.resumed
					? { resume: { harnessSessionId: event.resumed } }
					: {}),
			});
			if (event.pid) agents.spawned(event.sessionId, event.pid);
			if (event.login) {
				const { agent, profile, apiKey } = event.login;
				void captureSessionAccount(agent, profile, apiKey)
					.then((account) => {
						if (account) agents.accountCaptured(event.sessionId, account);
					})
					.catch(() => undefined);
			}
			return;
		case "published":
			agents.published(event.envelope, { queuedCount: event.queued });
			return;
		case "stopped":
			agents.stopped(event.sessionId);
			return;
	}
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
	hostAuth,
	chatAgents,
	checkpoints,
	memoryReviewer,
}: {
	app: Hono;
	db: HostDb;
	eventBus: EventBus;
	hostAuth: HostAuthProvider;
	chatAgents?: ChatAgentBridge;
	checkpoints?: TurnCheckpoints;
	memoryReviewer?: Pick<MemoryReviewer, "reviewNow">;
}): void {
	app.post(
		"/front-door/bridge",
		bodyLimit({ maxSize: 64 * 1024 }),
		async (c) => {
			if (!(await hostAuth.validate(c.req.raw))) {
				return c.json({ error: "Unauthorized" }, 401);
			}
			const parsed = bodySchema.safeParse(await c.req.json().catch(() => null));
			if (!parsed.success) return c.json({ error: "Invalid body" }, 400);
			return c.json(
				await applyBridgeMessages(
					{ db, eventBus, chatAgents, checkpoints, memoryReviewer },
					parsed.data.messages,
				),
			);
		},
	);
}
