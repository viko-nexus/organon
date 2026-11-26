import type { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { z } from "zod";
import type { HostDb } from "../db";
import type { EventBus } from "../events";
import {
	emitProjectChanged,
	getLocalProject,
} from "../projects/local-project-store";
import type { HostAuthProvider } from "../providers/host-auth";
import { gitStatusStore } from "../trpc/router/git/utils/git-status-store";
import {
	emitWorkspaceChanged,
	getLocalWorkspace,
} from "../workspaces/local-workspace-store";

const id = z.string().min(1).max(200);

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
]);

const bodySchema = z.object({ messages: z.array(messageSchema).max(100) });

export type BridgeMessage = z.infer<typeof messageSchema>;

/**
 * Runs, for a write the Rust host made, what the original runs after its own:
 * the same `project:changed` / `workspace:changed` broadcast, and the git
 * status mark (phase 13, wave 3-0). Rows are read here, after the Rust host
 * has committed, so the events carry what the database now holds.
 */
export function applyBridgeMessages(
	ctx: { db: HostDb; eventBus: EventBus },
	messages: BridgeMessage[],
): { applied: number; missing: string[] } {
	let applied = 0;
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
		}
	}
	return { applied, missing };
}

/**
 * `POST /front-door/bridge`: the Rust host's way to the event bus and the git
 * status cache, which this process owns until the bus moves (wave 4). It goes
 * when host-service retires (phase 13).
 */
export function registerFrontDoorBridge({
	app,
	db,
	eventBus,
	hostAuth,
}: {
	app: Hono;
	db: HostDb;
	eventBus: EventBus;
	hostAuth: HostAuthProvider;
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
				applyBridgeMessages({ db, eventBus }, parsed.data.messages),
			);
		},
	);
}
