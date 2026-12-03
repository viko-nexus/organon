import {
	appendFeatureEvent,
	FEATURE_EVENT_NAMES,
} from "@organon/shared/feature-events";
import { ORGANON_HOME_DIR } from "main/lib/app-environment";
import { z } from "zod";
import { publicProcedure, router } from "..";

export const createFeatureEventsRouter = () => {
	return router({
		record: publicProcedure
			.input(
				z.object({
					event: z.enum(FEATURE_EVENT_NAMES),
					data: z
						.record(
							z.string().max(64),
							z.union([z.string().max(200), z.number(), z.boolean(), z.null()]),
						)
						.default({}),
				}),
			)
			.mutation(({ input }) => {
				appendFeatureEvent(ORGANON_HOME_DIR, input.event, input.data);
			}),
	});
};
