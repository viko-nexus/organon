import { TRPCError } from "@trpc/server";
import { z } from "zod";
import { projects } from "../db/schema";
import { protectedProcedure, router } from "../trpc/index";
import { createMemoryStore, type WriteResult } from "./store";

const scopeSchema = z.discriminatedUnion("kind", [
	z.object({ kind: z.literal("global") }),
	z.object({
		kind: z.literal("project"),
		projectId: z.string().regex(/^[A-Za-z0-9_-]{1,128}$/),
	}),
]);

/** One unreadable file or an id that is not a safe file name hides that list only. */
function entriesOrNone(read: () => string[]): string[] {
	try {
		return read();
	} catch (error) {
		console.warn("[memory] could not read a memory file", error);
		return [];
	}
}

function orThrow(write: () => WriteResult) {
	let result: WriteResult;
	try {
		result = write();
	} catch (error) {
		throw new TRPCError({
			code: "CONFLICT",
			message: error instanceof Error ? error.message : String(error),
		});
	}
	if (!result.ok)
		throw new TRPCError({ code: "BAD_REQUEST", message: result.error });
	return { success: true as const };
}

/** Legacy memory endpoints remain for older clients; the opt-in is owned by Rust. */
function rustRequired(): { enabled: boolean } {
	throw new TRPCError({
		code: "NOT_IMPLEMENTED",
		message: "Memory updates require the Rust host.",
	});
}

export const memoryRouter = router({
	autoUpdate: router({
		get: protectedProcedure.query(rustRequired),
		set: protectedProcedure
			.input(z.object({ enabled: z.boolean() }))
			.mutation(rustRequired),
	}),
	list: protectedProcedure.query(({ ctx }) => {
		const store = createMemoryStore();
		const names = new Map(
			ctx.db
				.select({ id: projects.id, name: projects.name })
				.from(projects)
				.all()
				.map((row) => [row.id, row.name]),
		);
		return {
			global: entriesOrNone(() => store.entries({ kind: "global" })),
			projects: [...names.entries()]
				.map(([projectId, name]) => ({
					projectId,
					name,
					entries: entriesOrNone(() =>
						store.entries({ kind: "project", projectId }),
					),
				}))
				.filter((project) => project.entries.length > 0),
			pending: store.pending().map((change) => ({
				...change,
				projectName:
					change.scope.kind === "project"
						? (names.get(change.scope.projectId) ?? null)
						: null,
			})),
		};
	}),
	remove: protectedProcedure
		.input(
			z.object({ scope: scopeSchema, entry: z.string().min(1).max(10_000) }),
		)
		.mutation(({ input }) =>
			orThrow(() => createMemoryStore().remove(input.scope, input.entry)),
		),
	approve: protectedProcedure
		.input(z.object({ id: z.string().min(1) }))
		.mutation(({ input }) =>
			orThrow(() => createMemoryStore().approve(input.id)),
		),
	reject: protectedProcedure
		.input(z.object({ id: z.string().min(1) }))
		.mutation(({ input }) =>
			orThrow(() => createMemoryStore().reject(input.id)),
		),
});
