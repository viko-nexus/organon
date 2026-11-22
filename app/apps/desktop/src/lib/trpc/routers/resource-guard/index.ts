import { observable } from "@trpc/server/observable";
import { appState } from "main/lib/app-state";
import {
	type ResourceGuardView,
	resourceGuard,
	resourceGuardEvents,
} from "main/lib/resource-guard";
import { z } from "zod";
import { publicProcedure, router } from "../..";

const pidInput = z.object({ pid: z.number().int().positive() });

/** The resource guard: memory pressure, paused agent processes, on or off. */
export const createResourceGuardRouter = () =>
	router({
		state: publicProcedure.query(() => resourceGuard.view()),

		setEnabled: publicProcedure
			.input(z.object({ enabled: z.boolean() }))
			.mutation(async ({ input }) => {
				appState.data.resourceGuardState = { enabled: input.enabled };
				await appState.write();
				await resourceGuard.check();
				resourceGuardEvents.emit("state", resourceGuard.view());
				return resourceGuard.view();
			}),

		resume: publicProcedure
			.input(pidInput)
			.mutation(({ input }) => resourceGuard.resumeProcess(input.pid)),

		stop: publicProcedure
			.input(pidInput)
			.mutation(({ input }) => resourceGuard.stopProcess(input.pid)),

		events: publicProcedure.subscription(() =>
			observable<ResourceGuardView>((emit) => {
				const onState = (view: ResourceGuardView) => emit.next(view);
				resourceGuardEvents.on("state", onState);
				return () => {
					resourceGuardEvents.off("state", onState);
				};
			}),
		),
	});
