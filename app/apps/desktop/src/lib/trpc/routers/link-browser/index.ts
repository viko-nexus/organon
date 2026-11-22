import { observable } from "@trpc/server/observable";
import { appState } from "main/lib/app-state";
import {
	type LinkBrowserEvent,
	linkBrowserEvents,
	openLinkFrom,
} from "main/lib/link-browser";
import { normalizeLinksSettings } from "shared/link-browser";
import { z } from "zod";
import { publicProcedure, router } from "../..";

/** Links from Mail and Messages: Organon's link panel or the default browser. */
export const createLinkBrowserRouter = () =>
	router({
		settings: publicProcedure.query(() => appState.data.linksState),

		setSettings: publicProcedure
			.input(
				z.object({ mailAndMessages: z.enum(["tab", "panel", "external"]) }),
			)
			.mutation(async ({ input }) => {
				appState.data.linksState = normalizeLinksSettings(input);
				await appState.write();
				return appState.data.linksState;
			}),

		open: publicProcedure
			.input(
				z.object({
					url: z.string().max(8192),
					source: z.enum(["mail", "messages"]),
				}),
			)
			.mutation(({ input }) => {
				openLinkFrom(input.source, input.url);
			}),

		events: publicProcedure.subscription(() =>
			observable<LinkBrowserEvent>((emit) => {
				const onEvent = (event: LinkBrowserEvent) => emit.next(event);
				linkBrowserEvents.on("event", onEvent);
				return () => {
					linkBrowserEvents.off("event", onEvent);
				};
			}),
		),
	});
